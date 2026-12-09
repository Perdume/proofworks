//! 카톡 대화 정리 (chatlog): a KakaoTalk chat export, sorted out as evidence.
//!
//! A "대화 내보내기" file goes in (PC, Android or iPhone `.txt`, the PC/Mac
//! `.csv`, or the `.zip` a phone saves); out come the message table, searches
//! and filters by person, period, words and kind, participation counts, and an
//! evidence document (printable HTML and `.xlsx`) that keeps every message's
//! original line numbers and carries the original file's SHA-256 and the time
//! it was made, so the file kept alongside can be checked later.
//!
//! The export format has no escaping: a chat pasted inside a message reads
//! exactly like real messages. The engine marks such lines ([`Msg::doubt`]);
//! the evidence document highlights them and says to check the line in the
//! original file. Nothing is stored, and nothing here judges legal weight.
//!
//! Operations, shared by the command line and the WebAssembly module of the
//! offline web app ([`run`]):
//!
//! - `load`: an export → file facts, people, overall counts (and keeps it for
//!   the next operations when they get no input bytes);
//! - `query`: filter → matching messages (a page of them) and participation;
//! - `html`: filter → the printable evidence document;
//! - `xlsx`: filter → the evidence workbook (대화, 정보, 사람별, 날짜별).
//!
//! Engines: `kakaolog` (reading the export and marking doubtful lines),
//! `ooxml` and `zipkit` (the workbook, and the phone's `.zip`), `hanenc`
//! (CP949 files), `kpii` (personal numbers).
#![deny(unsafe_code)]

mod export;
pub mod json;
pub mod mask;
pub mod sha256;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

pub use export::{evidence_html, evidence_xlsx};
use json::{Json, push_str};
pub use kakaolog::{self as engine, Chat, Encoding, Format, Kind, Msg, Reason};
pub use mask::{MaskOptions, Masker};
use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;

/// An operation's result: metadata (a JSON object) and the bytes it produced.
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// The bytes produced (a document), possibly empty.
    pub data: Vec<u8>,
}

/// Why a file could not be read, with a message for the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Stable code: `empty`, `too_big`, `zip`, `not_chat`, `input`, `no_file`.
    pub code: &'static str,
    /// What to tell the user (Korean).
    pub message: String,
}

fn problem(code: &'static str, message: impl Into<String>) -> Problem {
    Problem { code, message: message.into() }
}

/// Largest input accepted.
pub const MAX_INPUT: usize = 200 << 20;

/// A participant: sender name and number of messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub count: usize,
}

/// The chat file read inside a `.zip`: name, size, SHA-256.
pub type Inner = (String, usize, [u8; 32]);

/// A read export and the facts the evidence document prints about it.
#[derive(Clone, Debug)]
pub struct Loaded {
    /// File name as given (may be empty).
    pub name: String,
    /// Size of the file given, in bytes.
    pub size: usize,
    /// SHA-256 of the file given.
    pub sha256: [u8; 32],
    /// For a `.zip`: the chat file read inside it, its size and SHA-256.
    pub inner: Option<Inner>,
    /// `cp949` when the text was decoded from the old Korean encoding first.
    pub legacy: Option<&'static str>,
    /// What the engine read.
    pub chat: Chat,
    /// Senders in order of first appearance.
    pub people: Vec<Person>,
}

impl Loaded {
    /// Messages that are not system lines.
    pub fn talk(&self) -> usize {
        self.chat.messages.iter().filter(|m| m.kind != Kind::System).count()
    }

    /// Encoding as shown in the details.
    pub fn encoding(&self) -> &'static str {
        self.legacy.unwrap_or(self.chat.encoding.id())
    }

    /// Sender names in order of first appearance.
    pub fn names(&self) -> Vec<String> {
        self.people.iter().map(|p| p.name.clone()).collect()
    }
}

fn pick_member(input: &[u8]) -> Result<(String, Vec<u8>), Problem> {
    let broken = || problem("zip", "압축 파일이 깨져 있어 읽을 수 없어요.");
    let ar = zipkit::read::Archive::open(input).map_err(|_| broken())?;
    let mut best: Option<(i32, u64, usize)> = None;
    for (i, e) in ar.entries.iter().enumerate() {
        if e.is_dir() {
            continue;
        }
        let name = String::from_utf8_lossy(&e.name).to_lowercase();
        if !(name.ends_with(".txt") || name.ends_with(".csv")) || name.starts_with("__macosx/") {
            continue;
        }
        let score = if name.contains("kakaotalk") || name.contains("카카오톡") { 1 } else { 0 };
        let key = (score, e.uncompressed_size, i);
        if best.is_none_or(|b| (key.0, key.1) > (b.0, b.1)) {
            best = Some(key);
        }
    }
    let Some((_, _, i)) = best else {
        return Err(problem("zip", "압축 파일 안에 대화 파일(.txt, .csv)이 없어요. 카카오톡에서 '텍스트만 보내기'로 다시 내보내 주세요."));
    };
    let e = &ar.entries[i];
    let data = ar.extract(input, e, MAX_INPUT).map_err(|err| match err {
        zipkit::Error::Limit(_) => problem("too_big", "압축 파일 안의 대화 파일이 너무 커요 (200MB까지)."),
        zipkit::Error::Unsupported(_) => problem("zip", "암호가 걸렸거나 읽을 수 없는 방식으로 압축된 파일이에요."),
        _ => broken(),
    })?;
    let name = String::from_utf8_lossy(&e.name).rsplit('/').next().unwrap_or("").to_string();
    Ok((name, data))
}

/// Read an export (`.txt`, `.csv`, or a `.zip` holding one).
pub fn load(input: &[u8], name: &str) -> Result<Loaded, Problem> {
    if input.is_empty() {
        return Err(problem("empty", "빈 파일이에요."));
    }
    if input.len() > MAX_INPUT {
        return Err(problem("too_big", "파일이 너무 커요 (200MB까지)."));
    }
    let sha = sha256::digest(input);
    let (inner, text_bytes): (Option<Inner>, std::borrow::Cow<'_, [u8]>) =
        if input.starts_with(b"PK\x03\x04") || input.starts_with(b"PK\x05\x06") {
            let (n, data) = pick_member(input)?;
            (Some((n, data.len(), sha256::digest(&data))), data.into())
        } else {
            (None, input.into())
        };
    let mut chat = engine::parse(&text_bytes);
    let mut legacy = None;
    if matches!(chat.encoding, Encoding::Utf8Lossy { .. }) {
        let d = hanenc::detect(&text_bytes);
        if matches!(d.encoding, hanenc::Encoding::Cp949 | hanenc::Encoding::Mixed) {
            let text = hanenc::decode_as(&text_bytes, d.encoding).text;
            chat = engine::parse_str(&text);
            legacy = Some(d.encoding.name());
        }
    }
    if chat.messages.is_empty() || chat.format == Format::Unknown {
        return Err(problem(
            "not_chat",
            "카카오톡 '대화 내보내기' 파일 모양이 아니에요. 카카오톡 대화방 메뉴의 '대화 내보내기'로 받은 .txt(또는 .csv) 파일을 넣어 주세요.",
        ));
    }
    let mut people: Vec<Person> = Vec::new();
    for m in chat.messages.iter().filter(|m| m.kind != Kind::System && !m.sender.is_empty()) {
        match people.iter_mut().find(|p| p.name == m.sender) {
            Some(p) => p.count += 1,
            None => people.push(Person { name: m.sender.clone(), count: 1 }),
        }
    }
    Ok(Loaded { name: name.to_string(), size: input.len(), sha256: sha, inner, legacy, chat, people })
}

/// A date as `(y, m, d)`.
pub type Date = (u16, u8, u8);

/// Which messages to show and export.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// Senders to keep (empty: everyone). System lines are kept only when no
    /// sender is chosen.
    pub people: Vec<String>,
    /// First day, inclusive.
    pub from: Option<Date>,
    /// Last day, inclusive.
    pub to: Option<Date>,
    /// Words or `"quoted phrases"` that must all appear (in the text or the
    /// sender name; ASCII letters ignore case).
    pub words: Vec<String>,
    /// Kinds to keep (empty: all).
    pub kinds: Vec<Kind>,
    /// Only messages the engine marked as possibly pasted.
    pub doubt_only: bool,
    /// Messages to add before and after each match, for context.
    pub context: usize,
}

impl Filter {
    /// Whether nothing is filtered.
    pub fn is_all(&self) -> bool {
        self.people.is_empty()
            && self.from.is_none()
            && self.to.is_none()
            && self.words.is_empty()
            && self.kinds.is_empty()
            && !self.doubt_only
    }
}

/// Split a search box text into words and `"quoted phrases"`.
pub fn words(q: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = q.trim();
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('"') {
            let (w, after) = r.split_once('"').unwrap_or((r, ""));
            if !w.trim().is_empty() {
                out.push(w.trim().to_lowercase());
            }
            rest = after.trim_start();
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            out.push(rest[..end].to_lowercase());
            rest = rest[end..].trim_start();
        }
    }
    out
}

/// Parse `2024-01-31` (also `2024.1.31`, `2024/1/31`).
pub fn parse_date(s: &str) -> Option<Date> {
    let p: Vec<&str> = s.trim().split(['-', '.', '/']).map(str::trim).filter(|x| !x.is_empty()).collect();
    if p.len() != 3 {
        return None;
    }
    let y: u16 = p[0].parse().ok()?;
    let m: u8 = p[1].parse().ok()?;
    let d: u8 = p[2].parse().ok()?;
    (y >= 1900 && (1..=12).contains(&m) && (1..=31).contains(&d)).then_some((y, m, d))
}

/// The day of a message, `None` when the export gave none.
pub fn day(m: &Msg) -> Option<Date> {
    (m.at.0 != 0).then_some((m.at.0, m.at.1, m.at.2))
}

fn matches(m: &Msg, f: &Filter) -> bool {
    if !f.people.is_empty() && !f.people.contains(&m.sender) {
        return false;
    }
    if f.from.is_some() || f.to.is_some() {
        let Some(d) = day(m) else { return false };
        if f.from.is_some_and(|x| d < x) || f.to.is_some_and(|x| d > x) {
            return false;
        }
    }
    if !f.kinds.is_empty() && !f.kinds.contains(&m.kind) {
        return false;
    }
    if f.doubt_only && m.doubt.is_none() {
        return false;
    }
    if !f.words.is_empty() {
        let hay = if m.text.is_ascii() && m.sender.is_ascii() {
            format!("{}\n{}", m.sender, m.text).to_ascii_lowercase()
        } else {
            format!("{}\n{}", m.sender, m.text).to_lowercase()
        };
        if !f.words.iter().all(|w| hay.contains(w.as_str())) {
            return false;
        }
    }
    true
}

/// The messages a filter keeps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// Indices of the matching messages.
    pub hits: Vec<usize>,
    /// Indices to show or export, in file order, with `true` for a message
    /// added only as context.
    pub rows: Vec<(usize, bool)>,
}

impl Selection {
    /// Number of context-only rows.
    pub fn context(&self) -> usize {
        self.rows.iter().filter(|r| r.1).count()
    }
}

/// Apply a filter.
pub fn select(l: &Loaded, f: &Filter) -> Selection {
    let ms = &l.chat.messages;
    let hits: Vec<usize> = (0..ms.len()).filter(|&i| matches(&ms[i], f)).collect();
    let rows = if f.context == 0 {
        hits.iter().map(|&i| (i, false)).collect()
    } else {
        let mut keep = vec![0u8; ms.len()]; // 1 context, 2 hit
        for &i in &hits {
            let a = i.saturating_sub(f.context);
            let b = (i + f.context).min(ms.len() - 1);
            for k in keep.iter_mut().take(b + 1).skip(a) {
                *k = (*k).max(1);
            }
            keep[i] = 2;
        }
        keep.iter().enumerate().filter(|(_, k)| **k > 0).map(|(i, k)| (i, *k == 1)).collect()
    };
    Selection { hits, rows }
}

/// Participation counts over a set of messages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Per sender: name, messages, characters of text messages; most first.
    pub people: Vec<(String, usize, usize)>,
    /// Per day: date and messages (system lines not counted), in date order.
    pub days: Vec<(Date, usize)>,
    /// Messages per hour of the day.
    pub hours: [usize; 24],
    /// Messages per kind, in [`Kind::ALL`] order.
    pub kinds: Vec<(Kind, usize)>,
    /// Earliest and latest message time.
    pub span: Option<(engine::At, engine::At)>,
}

/// Count `idx` messages of `l`.
pub fn stats(l: &Loaded, idx: impl Iterator<Item = usize>) -> Stats {
    let ms = &l.chat.messages;
    let mut people: Vec<(String, usize, usize)> = Vec::new();
    let mut days: std::collections::BTreeMap<Date, usize> = Default::default();
    let mut hours = [0usize; 24];
    let mut kinds = [0usize; 8];
    let mut span: Option<(engine::At, engine::At)> = None;
    for i in idx {
        let m = &ms[i];
        if let Some(k) = Kind::ALL.iter().position(|k| *k == m.kind) {
            kinds[k] += 1;
        }
        if m.at.0 != 0 {
            span = Some(match span {
                None => (m.at, m.at),
                Some((a, b)) => (a.min(m.at), b.max(m.at)),
            });
        }
        if m.kind == Kind::System {
            continue;
        }
        let chars = if m.kind == Kind::Text { m.text.chars().count() } else { 0 };
        if !m.sender.is_empty() {
            // a `.csv` row without sender (a deleted message) still counts per day
            match people.iter_mut().find(|p| p.0 == m.sender) {
                Some(p) => {
                    p.1 += 1;
                    p.2 += chars;
                }
                None => people.push((m.sender.clone(), 1, chars)),
            }
        }
        if let Some(d) = day(m) {
            *days.entry(d).or_default() += 1;
        }
        if m.timed {
            hours[m.at.3 as usize % 24] += 1;
        }
    }
    people.sort_by_key(|p| std::cmp::Reverse(p.1)); // stable: ties keep first-appearance order
    Stats {
        people,
        days: days.into_iter().collect(),
        hours,
        kinds: Kind::ALL.iter().copied().zip(kinds).filter(|(_, n)| *n > 0).collect(),
        span,
    }
}

/// `2024-01-31`.
pub fn date_text(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.0, d.1, d.2)
}

/// `15:04`, or `15:04:05` when the export gives seconds (the `.csv`).
pub fn time_text(m: &Msg) -> String {
    match m.sec {
        Some(s) => format!("{:02}:{:02}:{:02}", m.at.3, m.at.4, s),
        None => format!("{:02}:{:02}", m.at.3, m.at.4),
    }
}

/// Korean weekday of a date (`월`).
pub fn weekday((y, m, d): Date) -> &'static str {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y as i32 - 1 } else { y as i32 };
    let w = (y + y / 4 - y / 100 + y / 400 + T[(m as usize + 11) % 12] + d as i32).rem_euclid(7);
    ["일", "월", "화", "수", "목", "금", "토"][w as usize]
}

/// `2024-01-31 15:04`.
pub fn at_text(a: engine::At) -> String {
    if a.0 == 0 {
        return format!("{:02}:{:02}", a.3, a.4);
    }
    format!("{} {:02}:{:02}", date_text((a.0, a.1, a.2)), a.3, a.4)
}

/// Reasons of a doubt mark as ids.
pub fn reasons(r: Option<Reason>) -> Vec<&'static str> {
    r.map(|r| r.iter().map(|x| x.id()).collect()).unwrap_or_default()
}

/// Reasons of a doubt mark in plain Korean.
pub fn reasons_ko(r: Reason) -> String {
    r.iter().map(|x| x.label_ko()).collect::<Vec<_>>().join("; ")
}

/// `12` or `12–15`.
pub fn lines_text(m: &Msg) -> String {
    if m.last_line > m.line_no { format!("{}–{}", m.line_no, m.last_line) } else { m.line_no.to_string() }
}

fn tsv_cell(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\r', "\\r").replace('\n', "\\n")
}

/// The selected messages as a TSV table (what `chatlog --list` prints): original
/// line, last line, date, time (`~` when borrowed from the message before),
/// sender, kind, doubt reasons, text (`\n`, `\t`, `\\` escaped).
pub fn table_tsv(l: &Loaded, sel: &Selection, mk: &Masker) -> String {
    let mut s = String::from("line\tlast\tdate\ttime\tsender\tkind\tdoubt\ttext\n");
    for (i, _) in &sel.rows {
        let m = &l.chat.messages[*i];
        let when = if m.timed { time_text(m) } else { format!("~{}", time_text(m)) };
        let _ = writeln!(
            s,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            m.line_no,
            m.last_line,
            day(m).map(date_text).unwrap_or_default(),
            when,
            tsv_cell(&mk.sender(&m.sender)),
            m.kind.id(),
            reasons(m.doubt).join(","),
            tsv_cell(&mk.text(&m.text))
        );
    }
    s
}

/// Everything an evidence document needs besides the chat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportOptions {
    pub filter: Filter,
    pub mask: MaskOptions,
    /// When the document is made, as the page's local clock says
    /// (`2026-12-09 22:41:05 (UTC+09:00)`).
    pub now: String,
}

/// The filter in plain words for the document header.
pub fn filter_text(f: &Filter, mk: &Masker) -> String {
    let mut parts = Vec::new();
    if !f.people.is_empty() {
        parts.push(format!("보낸 사람: {}", f.people.iter().map(|p| mk.sender(p)).collect::<Vec<_>>().join(", ")));
    }
    if f.from.is_some() || f.to.is_some() {
        let a = f.from.map(date_text).unwrap_or_else(|| "처음".into());
        let b = f.to.map(date_text).unwrap_or_else(|| "끝".into());
        parts.push(format!("기간: {a} ~ {b}"));
    }
    if !f.words.is_empty() {
        parts.push(format!("낱말: {}", f.words.iter().map(|w| format!("\"{}\"", mk.text(w))).collect::<Vec<_>>().join(" ")));
    }
    if !f.kinds.is_empty() {
        parts.push(format!("종류: {}", f.kinds.iter().map(|k| k.label_ko()).collect::<Vec<_>>().join(", ")));
    }
    if f.doubt_only {
        parts.push("확인이 필요한 메시지만".into());
    }
    if parts.is_empty() {
        parts.push("없음 (대화 전체)".into());
    }
    if f.context > 0 {
        parts.push(format!("찾은 메시지 앞뒤 {}건씩 함께", f.context));
    }
    parts.join(" · ")
}

// ------------------------------------------------------------------ options

fn date_opt(o: &Json, k: &str) -> Result<Option<Date>, Problem> {
    match o.get(k).and_then(Json::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => parse_date(s).map(Some).ok_or_else(|| problem("input", format!("{k}: 날짜는 2024-01-31 모양으로 주세요"))),
    }
}

fn strings(o: &Json, k: &str) -> Vec<String> {
    o.get(k).and_then(Json::as_arr).map(|v| v.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// Filter from the options JSON: `people`, `from`, `to`, `q`, `kinds`,
/// `doubt`, `context`.
pub fn filter_from(o: &Json) -> Result<Filter, Problem> {
    let mut kinds = Vec::new();
    for k in strings(o, "kinds") {
        kinds.push(Kind::from_id(&k).ok_or_else(|| problem("input", format!("kinds: unknown kind {k}")))?);
    }
    Ok(Filter {
        people: strings(o, "people"),
        from: date_opt(o, "from")?,
        to: date_opt(o, "to")?,
        words: words(o.get("q").and_then(Json::as_str).unwrap_or("")),
        kinds,
        doubt_only: o.get("doubt").and_then(Json::as_bool).unwrap_or(false),
        context: o.get("context").and_then(Json::as_usize).unwrap_or(0).min(50),
    })
}

/// Masking from the options JSON: `mask: {people, given, pii}`.
pub fn mask_from(o: &Json) -> MaskOptions {
    match o.get("mask") {
        Some(m) => MaskOptions {
            people: strings(m, "people"),
            given: m.get("given").and_then(Json::as_bool).unwrap_or(true),
            pii: m.get("pii").and_then(Json::as_bool).unwrap_or(false),
        },
        None => MaskOptions::default(),
    }
}

/// Export options from the options JSON (filter, `mask`, `now`).
pub fn export_from(o: &Json) -> Result<ExportOptions, Problem> {
    Ok(ExportOptions { filter: filter_from(o)?, mask: mask_from(o), now: o.get("now").and_then(Json::as_str).unwrap_or("").to_string() })
}

// ------------------------------------------------------------------ JSON out

fn push_kv_str(out: &mut String, k: &str, v: &str) {
    push_str(out, k);
    out.push(':');
    push_str(out, v);
}

/// File facts as JSON.
pub fn file_json(l: &Loaded) -> String {
    let c = &l.chat;
    let mut s = String::from("{");
    push_kv_str(&mut s, "name", &l.name);
    let _ = write!(s, ",\"size\":{},\"sha256\":\"{}\"", l.size, sha256::hex(&l.sha256));
    if let Some((n, size, h)) = &l.inner {
        s.push_str(",\"inner\":{");
        push_kv_str(&mut s, "name", n);
        let _ = write!(s, ",\"size\":{size},\"sha256\":\"{}\"}}", sha256::hex(h));
    }
    let _ = write!(s, ",\"format\":\"{}\",", c.format.id());
    push_kv_str(&mut s, "format_label", c.format.label_ko());
    let _ = write!(s, ",\"encoding\":\"{}\",\"room\":", l.encoding());
    match &c.room {
        Some(r) => push_str(&mut s, r),
        None => s.push_str("null"),
    }
    s.push_str(",\"saved\":");
    match &c.saved {
        Some(r) => push_str(&mut s, r),
        None => s.push_str("null"),
    }
    let _ = write!(
        s,
        ",\"lines\":{},\"messages\":{},\"talk\":{},\"doubtful\":{},\"unparsed\":{},\"unparsed_lines\":[{}]",
        c.lines,
        c.messages.len(),
        l.talk(),
        c.doubtful(),
        c.unparsed.len(),
        c.unparsed.iter().take(50).map(|n| n.to_string()).collect::<Vec<_>>().join(",")
    );
    s.push('}');
    s
}

fn stats_json(st: &Stats) -> String {
    let mut s = String::from("{\"people\":[");
    for (i, (n, c, ch)) in st.people.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push('[');
        push_str(&mut s, n);
        let _ = write!(s, ",{c},{ch}]");
    }
    s.push_str("],\"days\":[");
    for (i, (d, n)) in st.days.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "[\"{}\",{n}]", date_text(*d));
    }
    let _ = write!(s, "],\"hours\":[{}],\"kinds\":{{", st.hours.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","));
    for (i, (k, n)) in st.kinds.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "\"{}\":{n}", k.id());
    }
    s.push_str("},\"span\":");
    match st.span {
        Some((a, b)) => {
            let _ = write!(s, "[\"{}\",\"{}\"]", at_text(a), at_text(b));
        }
        None => s.push_str("null"),
    }
    s.push('}');
    s
}

fn message_json(s: &mut String, i: usize, m: &Msg, context: bool, mk: &Masker) {
    let _ = write!(s, "{{\"i\":{i},\"l\":{},\"e\":{},\"d\":", m.line_no, m.last_line);
    match day(m) {
        Some(d) => {
            let _ = write!(s, "\"{}\"", date_text(d));
        }
        None => s.push_str("\"\""),
    }
    let _ = write!(s, ",\"t\":\"{}\",\"u\":{},\"k\":\"{}\",\"s\":", time_text(m), m.timed, m.kind.id());
    push_str(s, &mk.sender(&m.sender));
    s.push_str(",\"x\":");
    push_str(s, &mk.text(&m.text));
    let w = reasons(m.doubt);
    if !w.is_empty() {
        let _ = write!(s, ",\"w\":[{}]", w.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(","));
    }
    if context {
        s.push_str(",\"c\":1");
    }
    s.push('}');
}

/// The `load` metadata: file facts, people, overall counts and labels.
pub fn load_json(l: &Loaded) -> String {
    let mut s = String::from("{\"file\":");
    s.push_str(&file_json(l));
    s.push_str(",\"people\":[");
    for (i, p) in l.people.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push('[');
        push_str(&mut s, &p.name);
        let _ = write!(s, ",{}]", p.count);
    }
    s.push_str("],\"stats\":");
    s.push_str(&stats_json(&stats(l, 0..l.chat.messages.len())));
    s.push_str(",\"labels\":{\"kinds\":{");
    for (i, k) in Kind::ALL.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "\"{}\":", k.id());
        push_str(&mut s, k.label_ko());
    }
    s.push_str("},\"reasons\":{");
    for (i, r) in Reason::ALL.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "\"{}\":", r.id());
        push_str(&mut s, r.label_ko());
    }
    s.push_str("}}}");
    s
}

/// The `query` metadata: counts, participation of the matches, and rows
/// `offset..offset + limit` of the selection.
pub fn query_json(l: &Loaded, f: &Filter, mo: &MaskOptions, offset: usize, limit: usize) -> String {
    let sel = select(l, f);
    let mk = Masker::new(mo, &l.names());
    let ms = &l.chat.messages;
    let doubtful = sel.rows.iter().filter(|(i, _)| ms[*i].doubt.is_some()).count();
    let mut s = format!(
        "{{\"matched\":{},\"rows\":{},\"context\":{},\"doubtful\":{doubtful},\"offset\":{offset},\"masked\":{},\"filter\":",
        sel.hits.len(),
        sel.rows.len(),
        sel.context(),
        !mk.is_noop()
    );
    push_str(&mut s, &filter_text(f, &mk));
    s.push_str(",\"stats\":");
    s.push_str(&stats_json(&stats(l, sel.hits.iter().copied())));
    s.push_str(",\"shown\":[");
    for (k, (i, c)) in sel.rows.iter().skip(offset).take(limit).enumerate() {
        if k > 0 {
            s.push(',');
        }
        message_json(&mut s, *i, &ms[*i], *c, &mk);
    }
    s.push_str("]}");
    s
}

fn error(p: &Problem) -> Output {
    let mut s = String::from("{\"error\":");
    push_str(&mut s, p.code);
    s.push_str(",\"message\":");
    push_str(&mut s, &p.message);
    s.push('}');
    Output { meta: s, data: Vec::new() }
}

thread_local! {
    static LAST: RefCell<Option<Rc<Loaded>>> = const { RefCell::new(None) };
}

fn loaded(input: &[u8], o: &Json) -> Result<Rc<Loaded>, Problem> {
    if input.is_empty() {
        return LAST.with(|c| c.borrow().clone()).ok_or_else(|| problem("no_file", "먼저 대화 파일을 넣어 주세요."));
    }
    let l = Rc::new(load(input, o.get("name").and_then(Json::as_str).unwrap_or(""))?);
    LAST.with(|c| *c.borrow_mut() = Some(l.clone()));
    Ok(l)
}

/// Run an operation (`load`, `query`, `html`, `xlsx`) on an export and JSON
/// options. Empty input bytes reuse the file of the last call that had some.
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts).map_err(|_| "options are not UTF-8".to_string()).and_then(json::parse) {
        Ok(o) => o,
        Err(e) => return error(&problem("input", format!("options: {e}"))),
    };
    let go = || -> Result<Output, Problem> {
        match op {
            "load" => {
                let l = loaded(input, &o)?;
                Ok(Output { meta: load_json(&l), data: Vec::new() })
            }
            "query" => {
                let l = loaded(input, &o)?;
                let f = filter_from(&o)?;
                let offset = o.get("offset").and_then(Json::as_usize).unwrap_or(0);
                let limit = o.get("limit").and_then(Json::as_usize).unwrap_or(500);
                Ok(Output { meta: query_json(&l, &f, &mask_from(&o), offset, limit), data: Vec::new() })
            }
            "html" | "xlsx" => {
                let l = loaded(input, &o)?;
                let e = export_from(&o)?;
                let sel = select(&l, &e.filter);
                let data = if op == "html" { evidence_html(&l, &sel, &e) } else { evidence_xlsx(&l, &sel, &e) };
                let doubtful = sel.rows.iter().filter(|(i, _)| l.chat.messages[*i].doubt.is_some()).count();
                Ok(Output {
                    meta: format!(
                        "{{\"bytes\":{},\"rows\":{},\"doubtful\":{doubtful},\"sha256\":\"{}\"}}",
                        data.len(),
                        sel.rows.len(),
                        sha256::hex(&l.sha256)
                    ),
                    data,
                })
            }
            _ => Err(problem("input", format!("unknown operation {op}"))),
        }
    };
    go().unwrap_or_else(|p| error(&p))
}

/// `[u32 LE: JSON length][JSON][bytes]`, what crosses the WebAssembly boundary.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_words() {
        assert_eq!(words(r#" 회비  "입금 완료" ABC "#), vec!["회비", "입금 완료", "abc"]);
        assert_eq!(words(r#""열린 따옴표"#), vec!["열린 따옴표"]);
        assert!(words("   ").is_empty());
    }

    #[test]
    fn dates() {
        assert_eq!(parse_date("2024-01-31"), Some((2024, 1, 31)));
        assert_eq!(parse_date("2024. 1. 5."), Some((2024, 1, 5)));
        assert_eq!(parse_date("2024-13-01"), None);
        assert_eq!(weekday((2024, 1, 1)), "월");
        assert_eq!(weekday((2024, 2, 29)), "목");
        assert_eq!(weekday((2023, 12, 31)), "일");
    }
}
