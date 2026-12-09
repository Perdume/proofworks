//! 비밀 가리개 (secretmask): hide API keys, tokens and passwords in logs,
//! configs and stack traces before they are pasted into a chat assistant, an
//! issue or a messenger, and put them back afterwards.
//!
//! The engine finds each secret and tells a real-form value (checksum or
//! structure right) from a documentation example or an edited value, which a
//! prefix regex cannot. By default examples are shown, not masked. With the
//! `pii` option the [`kpii`] engine masks Korean personal data in the same pass.
//!
//! Operations shared by the command line and the WebAssembly module take bytes
//! and a JSON options object and return a JSON metadata object and bytes
//! (`[u32 LE: JSON length][JSON][bytes]` across the WebAssembly boundary, see
//! [`wasm`]):
//!
//! - `scan`: find secrets (and personal data);
//! - `mask`: mask the chosen findings in one of three modes;
//! - `restore`: put the originals back into a reply;
//! - `expand`: turn a `{{kind:n}}` template into look-alike values ([`samples`]).
#![deny(unsafe_code)]

pub mod engine;
pub mod json;
pub mod samples;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use std::ops::Range;

use engine::{Mode, Verdict};
use json::{Json, push_str};

// ------------------------------------------------------------------ items

/// What an item is: a secret (engine) or personal data (kpii).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    /// A secret.
    Secret(engine::Kind),
    /// Personal data.
    Pii(kpii::Kind),
}

impl ItemKind {
    /// `github`, `aws_key_id`, …; personal data `pii:phone`, `pii:email`, ….
    pub fn id(self) -> String {
        match self {
            ItemKind::Secret(k) => k.id().to_string(),
            ItemKind::Pii(k) => format!("pii:{}", k.id()),
        }
    }
    /// Parse [`ItemKind::id`].
    pub fn from_id(s: &str) -> Option<ItemKind> {
        match s.strip_prefix("pii:") {
            Some(p) => kpii::Kind::from_id(p).map(ItemKind::Pii),
            None => engine::kind_from_id(s).map(ItemKind::Secret),
        }
    }
    /// Name shown to people.
    pub fn label(self) -> &'static str {
        match self {
            ItemKind::Secret(k) => k.label(),
            ItemKind::Pii(k) => k.label(),
        }
    }
}

/// `valid`, `invalid`, `unverifiable`, or `pii` for personal data.
pub fn verdict_id(v: Option<Verdict>) -> &'static str {
    v.map_or("pii", Verdict::id)
}

/// Korean name of a verdict, as the page and the CLI show it.
pub fn verdict_ko(v: Option<Verdict>) -> &'static str {
    match v {
        Some(Verdict::Valid) => "진짜형",
        Some(Verdict::Unverifiable) => "검증 불가",
        Some(Verdict::Invalid) => "예시·변조",
        None => "개인정보",
    }
}

/// One finding of either engine, in the scanned text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Byte range.
    pub span: Range<usize>,
    /// What it is.
    pub kind: ItemKind,
    /// Secrets: the engine's verdict. Personal data: `None`.
    pub verdict: Option<Verdict>,
    /// Why, in a sentence.
    pub why: String,
    /// kpii's display-limit detail (addresses); 0 otherwise.
    pub detail: usize,
}

impl Item {
    /// Masked unless asked otherwise: everything but examples and edited values.
    pub fn masked_by_default(&self) -> bool {
        self.verdict != Some(Verdict::Invalid)
    }
}

/// A scanned input.
pub struct Scanned {
    /// The text (invalid UTF-8 replaced by U+FFFD, a leading BOM removed).
    pub text: String,
    /// The input started with a UTF-8 byte order mark.
    pub bom: bool,
    /// Invalid UTF-8 sequences replaced.
    pub lossy: usize,
    /// Findings, sorted, not overlapping.
    pub items: Vec<Item>,
}

/// Decode bytes as UTF-8, replacing what is not, and drop a BOM.
pub fn decode(input: &[u8]) -> (String, bool, usize) {
    let (b, bom) = match input.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(r) => (r, true),
        None => (input, false),
    };
    match std::str::from_utf8(b) {
        Ok(s) => (s.to_owned(), bom, 0),
        Err(_) => {
            let mut lossy = 0;
            let mut out = String::with_capacity(b.len());
            for chunk in b.utf8_chunks() {
                out.push_str(chunk.valid());
                if !chunk.invalid().is_empty() {
                    out.push('\u{FFFD}');
                    lossy += 1;
                }
            }
            (out, bom, lossy)
        }
    }
}

/// Find secrets in `input`, and personal data when `pii` gives the current
/// year (resident numbers born after it are impossible).
pub fn scan_bytes(input: &[u8], pii: Option<u16>) -> Scanned {
    let (text, bom, lossy) = decode(input);
    let items = scan_text(&text, pii);
    Scanned {
        text,
        bom,
        lossy,
        items,
    }
}

/// [`scan_bytes`] on text.
pub fn scan_text(text: &str, pii: Option<u16>) -> Vec<Item> {
    let mut items: Vec<Item> = engine::scan(text)
        .into_iter()
        .map(|f| Item {
            span: f.span,
            kind: ItemKind::Secret(f.kind),
            verdict: Some(f.verdict),
            why: f.why,
            detail: 0,
        })
        .collect();
    if let Some(year) = pii {
        let o = kpii::Options {
            latest_birth_year: year,
            ..kpii::Options::default()
        };
        let secrets = items.clone();
        let mut k = 0;
        for f in kpii::scan(text, &o) {
            // a secret wins over personal data in the same bytes (an e-mail
            // address as the user part of a URL keeps its password masked)
            while k < secrets.len() && secrets[k].span.end <= f.start {
                k += 1;
            }
            if k < secrets.len() && secrets[k].span.start < f.end {
                continue;
            }
            items.push(Item {
                span: f.start..f.end,
                kind: ItemKind::Pii(f.kind),
                verdict: None,
                why: f.reason.ko().to_string(),
                detail: f.detail,
            });
        }
        items.sort_by_key(|i| i.span.start);
    }
    items
}

// ------------------------------------------------------------------ the map

/// Everything needed to restore: secret tokens and, with `pii`, the kpii table.
/// Keep it private: it holds the secrets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Map {
    /// Secret tokens.
    pub secrets: engine::Map,
    /// Personal data tokens.
    pub pii: kpii::Table,
}

const MAP_MAGIC: &str = "secretmask-map";

impl Map {
    /// Entries in both tables.
    pub fn len(&self) -> usize {
        self.secrets.entries.len() + self.pii.entries.len()
    }
    /// No entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `{"secretmask-map":1,"secrets":[["github",1,"ghp_…"],…],"pii":"kpii-table 1\n…"}`
    pub fn to_json(&self) -> String {
        let mut s = format!("{{\"{MAP_MAGIC}\":1,\"secrets\":[");
        for (i, e) in self.secrets.entries.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str("\n [");
            push_str(&mut s, e.kind.id());
            s.push_str(&format!(",{},", e.n));
            push_str(&mut s, &e.value);
            s.push(']');
        }
        s.push_str("],\n\"pii\":");
        if self.pii.entries.is_empty() {
            s.push_str("null");
        } else {
            push_str(&mut s, &self.pii.to_text());
        }
        s.push_str("}\n");
        s
    }

    /// Parse [`Map::to_json`]. An empty text is an empty map.
    pub fn from_json(t: &str) -> Result<Map, String> {
        if t.trim().is_empty() {
            return Ok(Map::default());
        }
        let j = json::parse(t.trim_start_matches('\u{feff}'))?;
        if j.get(MAP_MAGIC).and_then(Json::as_usize) != Some(1) {
            return Err("not a secretmask map (no \"secretmask-map\": 1)".into());
        }
        let mut m = Map::default();
        for e in j.get("secrets").and_then(Json::as_arr).unwrap_or(&[]) {
            let a = e.as_arr().ok_or("bad entry")?;
            let kind = a
                .first()
                .and_then(Json::as_str)
                .and_then(engine::kind_from_id)
                .ok_or("bad kind")?;
            let n = a
                .get(1)
                .and_then(Json::as_usize)
                .filter(|&n| n > 0 && n < u32::MAX as usize)
                .ok_or("bad number")? as u32;
            let value = a
                .get(2)
                .and_then(Json::as_str)
                .ok_or("bad value")?
                .to_string();
            m.secrets.entries.push(engine::Entry { kind, n, value });
        }
        if let Some(p) = j.get("pii").and_then(Json::as_str) {
            m.pii = kpii::Table::from_text(p).map_err(|e| e.to_string())?;
        }
        Ok(m)
    }
}

// ------------------------------------------------------------------ mask, restore

/// The result of [`mask_items`].
pub struct Masked {
    /// The masked text.
    pub text: String,
    /// Byte ranges of the replacements in `text`, one per item, in item order.
    pub spans: Vec<Range<usize>>,
    /// `base` followed by the new tokens (token mode; `base` otherwise).
    pub map: Map,
}

fn style(mode: Mode) -> kpii::Style {
    match mode {
        Mode::Partial => kpii::Style::Partial,
        Mode::Full => kpii::Style::Full,
        Mode::Token => kpii::Style::Token,
    }
}

/// Shift every range in `rs` (sorted, outside the replaced ranges) by the
/// growth of the replacements `from[i] -> to[i]` before it.
fn shift(rs: &mut [Range<usize>], from: &[Range<usize>], to: &[Range<usize>]) {
    let mut k = 0;
    let mut delta: isize = 0;
    for r in rs.iter_mut() {
        while k < from.len() && from[k].end <= r.start {
            delta += to[k].len() as isize - from[k].len() as isize;
            k += 1;
        }
        r.start = (r.start as isize + delta) as usize;
        r.end = (r.end as isize + delta) as usize;
    }
}

/// Mask `items` (sorted, not overlapping) in `text`. Personal data is masked
/// first by kpii, then secrets by the engine, so each sees its own findings.
pub fn mask_items(text: &str, items: &[Item], mode: Mode, base: &Map) -> Result<Masked, String> {
    let mut prev = 0;
    for it in items {
        let r = &it.span;
        if r.start < prev
            || r.start >= r.end
            || r.end > text.len()
            || !text.is_char_boundary(r.start)
            || !text.is_char_boundary(r.end)
        {
            return Err(format!("bad range {}..{}", r.start, r.end));
        }
        prev = r.end;
    }
    let (pii_idx, sec_idx): (Vec<usize>, Vec<usize>) =
        (0..items.len()).partition(|&i| matches!(items[i].kind, ItemKind::Pii(_)));
    // 1. personal data
    let pf: Vec<kpii::Finding> = pii_idx
        .iter()
        .map(|&i| {
            let it = &items[i];
            let ItemKind::Pii(kind) = it.kind else {
                unreachable!()
            };
            kpii::Finding {
                start: it.span.start,
                end: it.span.end,
                kind,
                confidence: kpii::Confidence::High,
                reason: kpii::Reason::FormatOnly,
                detail: it.detail,
            }
        })
        .collect();
    let (t1, pii_spans, pii_table) = if pf.is_empty() {
        (text.to_string(), Vec::new(), base.pii.clone())
    } else {
        let r = kpii::mask_with(text, &pf, style(mode), &base.pii);
        let spans: Vec<Range<usize>> = r.spans.iter().map(|&(s, e)| s..e).collect();
        let table = if mode == Mode::Token {
            r.table
        } else {
            base.pii.clone()
        };
        (r.text, spans, table)
    };
    // 2. secrets, at their places in the text after step 1
    let pii_from: Vec<Range<usize>> = pii_idx.iter().map(|&i| items[i].span.clone()).collect();
    let mut sec_spans: Vec<Range<usize>> = sec_idx.iter().map(|&i| items[i].span.clone()).collect();
    shift(&mut sec_spans, &pii_from, &pii_spans);
    let sf: Vec<engine::Finding> = sec_idx
        .iter()
        .zip(&sec_spans)
        .map(|(&i, r)| {
            let ItemKind::Secret(kind) = items[i].kind else {
                unreachable!()
            };
            engine::Finding {
                span: r.clone(),
                kind,
                verdict: items[i].verdict.unwrap_or(Verdict::Unverifiable),
                code: "",
                why: String::new(),
            }
        })
        .collect();
    let m = engine::mask_with(&t1, &sf, mode, &base.secrets);
    // personal data spans move with the secret replacements after them
    let mut pii_out = pii_spans;
    shift(&mut pii_out, &sec_spans, &m.spans);
    let mut spans = vec![0..0; items.len()];
    for (k, &i) in pii_idx.iter().enumerate() {
        spans[i] = pii_out[k].clone();
    }
    for (k, &i) in sec_idx.iter().enumerate() {
        spans[i] = m.spans[k].clone();
    }
    Ok(Masked {
        text: m.text,
        spans,
        map: Map {
            secrets: m.map,
            pii: pii_table,
        },
    })
}

/// The result of [`restore_text`].
pub struct Restored {
    /// The text with known tokens replaced by the originals.
    pub text: String,
    /// Tokens replaced.
    pub replaced: usize,
    /// Token-like texts not in the map.
    pub unknown: usize,
}

/// Put the originals back (personal data tokens first, then secret tokens).
pub fn restore_text(text: &str, map: &Map) -> Restored {
    let (t1, r1, u1) = if map.pii.entries.is_empty() {
        (text.to_string(), 0, 0)
    } else {
        let r = kpii::restore(text, &map.pii);
        (r.text, r.replaced, r.unknown.len())
    };
    let r = engine::restore(&t1, &map.secrets);
    Restored {
        text: r.text,
        replaced: r1 + r.replaced,
        unknown: u1 + r.unknown.len(),
    }
}

// ------------------------------------------------------------------ JSON operations

/// An operation's result: metadata (a JSON object) and the bytes it produced.
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// The text produced (UTF-8).
    pub data: Vec<u8>,
}

fn error(code: &str, message: &str) -> Output {
    let mut m = String::from("{\"error\":");
    push_str(&mut m, code);
    m.push_str(",\"message\":");
    push_str(&mut m, message);
    m.push('}');
    Output {
        meta: m,
        data: Vec::new(),
    }
}

fn push_num(out: &mut String, n: usize) {
    use std::fmt::Write;
    let _ = write!(out, "{n}");
}

/// `scan`. Options: `pii` (bool), `year` (for personal data). Metadata:
/// `{"bom":bool,"lossy":n,"findings":[[start,end,"kind","verdict","why",detail],..],
///   "labels":{"kind":"이름",..},"verdicts":{"valid":"진짜형",..}}`;
/// bytes: the text the offsets refer to.
pub fn op_scan(input: &[u8], o: &Json) -> Output {
    let year = o
        .get("year")
        .and_then(Json::as_usize)
        .map_or(2099, |y| y.clamp(1900, 2999) as u16);
    let pii = o
        .get("pii")
        .and_then(Json::as_bool)
        .unwrap_or(false)
        .then_some(year);
    let s = scan_bytes(input, pii);
    let mut m = String::with_capacity(96 + s.items.len() * 64);
    m.push_str(&format!(
        "{{\"bom\":{},\"lossy\":{},\"findings\":[",
        s.bom, s.lossy
    ));
    for (i, it) in s.items.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push('[');
        push_num(&mut m, it.span.start);
        m.push(',');
        push_num(&mut m, it.span.end);
        m.push(',');
        push_str(&mut m, &it.kind.id());
        m.push(',');
        push_str(&mut m, verdict_id(it.verdict));
        m.push(',');
        push_str(&mut m, &it.why);
        m.push(',');
        push_num(&mut m, it.detail);
        m.push(']');
    }
    m.push_str("],\"labels\":{");
    let mut first = true;
    let kinds = engine::Kind::ALL
        .iter()
        .map(|&k| ItemKind::Secret(k))
        .chain(kpii::Kind::ALL.iter().map(|&k| ItemKind::Pii(k)));
    for k in kinds {
        if !first {
            m.push(',');
        }
        first = false;
        push_str(&mut m, &k.id());
        m.push(':');
        push_str(&mut m, k.label());
    }
    m.push_str("},\"verdicts\":{");
    for (i, v) in [
        Some(Verdict::Valid),
        Some(Verdict::Unverifiable),
        Some(Verdict::Invalid),
        None,
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            m.push(',');
        }
        push_str(&mut m, verdict_id(v));
        m.push(':');
        push_str(&mut m, verdict_ko(v));
    }
    m.push_str("}}");
    Output {
        meta: m,
        data: s.text.into_bytes(),
    }
}

/// Items from `[[start,end,"kind",detail?],..]` (a scan's findings work as they are).
fn items_from(j: Option<&Json>) -> Result<Vec<Item>, String> {
    let mut v = Vec::new();
    for x in j.and_then(Json::as_arr).unwrap_or(&[]) {
        let a = x.as_arr().ok_or("finding is not an array")?;
        let start = a.first().and_then(Json::as_usize).ok_or("bad start")?;
        let end = a.get(1).and_then(Json::as_usize).ok_or("bad end")?;
        let kind = a
            .get(2)
            .and_then(Json::as_str)
            .and_then(ItemKind::from_id)
            .ok_or("bad kind")?;
        let detail = a.get(5).or(a.get(3)).and_then(Json::as_usize).unwrap_or(0);
        v.push(Item {
            span: start..end,
            kind,
            verdict: None,
            why: String::new(),
            detail,
        });
    }
    Ok(v)
}

/// `mask`. Options: `mode` (`partial` default, `full`, `token`), `findings`
/// (`[[start,end,"kind",..],..]`), `base` (map JSON to continue). Metadata:
/// `{"count":n,"spans":[[s,e],..],"entries":n,"map":"…"|null}` (`map` in
/// token mode); bytes: the masked text.
pub fn op_mask(input: &[u8], o: &Json) -> Output {
    let Ok(text) = std::str::from_utf8(input) else {
        return error("encoding", "UTF-8 텍스트가 아니에요");
    };
    let mode = o
        .get("mode")
        .and_then(Json::as_str)
        .and_then(Mode::from_id)
        .unwrap_or(Mode::Partial);
    let items = match items_from(o.get("findings")) {
        Ok(v) => v,
        Err(e) => return error("findings", &e),
    };
    let base = match Map::from_json(o.get("base").and_then(Json::as_str).unwrap_or("")) {
        Ok(m) => m,
        Err(e) => return error("base", &e),
    };
    let r = match mask_items(text, &items, mode, &base) {
        Ok(r) => r,
        Err(e) => return error("findings", &e),
    };
    let mut m = format!("{{\"count\":{},\"spans\":[", items.len());
    for (i, s) in r.spans.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str(&format!("[{},{}]", s.start, s.end));
    }
    m.push_str(&format!("],\"entries\":{},\"map\":", r.map.len()));
    if mode == Mode::Token {
        push_str(&mut m, &r.map.to_json());
    } else {
        m.push_str("null");
    }
    m.push('}');
    Output {
        meta: m,
        data: r.text.into_bytes(),
    }
}

/// `restore`. Options: `map` (map JSON). Metadata:
/// `{"replaced":n,"unknown":n,"entries":n}`; bytes: the restored text.
pub fn op_restore(input: &[u8], o: &Json) -> Output {
    let (text, _, _) = decode(input);
    let map = match Map::from_json(o.get("map").and_then(Json::as_str).unwrap_or("")) {
        Ok(m) => m,
        Err(e) => return error("map", &e),
    };
    let r = restore_text(&text, &map);
    let meta = format!(
        "{{\"replaced\":{},\"unknown\":{},\"entries\":{}}}",
        r.replaced,
        r.unknown,
        map.len()
    );
    Output {
        meta,
        data: r.text.into_bytes(),
    }
}

/// `expand`: the template in `input` with `{{kind:n}}` replaced (see [`samples`]).
pub fn op_expand(input: &[u8], _o: &Json) -> Output {
    let (t, _, _) = decode(input);
    Output {
        meta: "{}".into(),
        data: samples::expand(&t).into_bytes(),
    }
}

/// Run an operation by name with JSON options text.
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts)
        .map_err(|e| e.to_string())
        .and_then(json::parse)
    {
        Ok(o) => o,
        Err(e) => return error("options", &e),
    };
    match op {
        "scan" => op_scan(input, &o),
        "mask" => op_mask(input, &o),
        "restore" => op_restore(input, &o),
        "expand" => op_expand(input, &o),
        _ => error("op", "unknown operation"),
    }
}

/// `[u32 LE: JSON length][JSON][bytes]`.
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
    fn secrets_and_personal_data_in_one_pass() {
        let text = samples::expand(
            "담당 홍길동 과장 010-2345-6789\nGITHUB_TOKEN={{github:3}}\n메일 gildong.hong@example.com\n",
        );
        let items = scan_text(&text, Some(2026));
        let kinds: Vec<String> = items.iter().map(|i| i.kind.id()).collect();
        assert!(
            kinds.contains(&"github".to_string())
                && kinds.contains(&"pii:phone".to_string())
                && kinds.contains(&"pii:email".to_string()),
            "{kinds:?}"
        );
        for mode in [Mode::Token, Mode::Partial, Mode::Full] {
            let m = mask_items(&text, &items, mode, &Map::default()).unwrap();
            assert!(
                !m.text.contains("ghp_") || mode == Mode::Partial,
                "{}",
                m.text
            );
            assert!(!m.text.contains("010-2345-6789"), "{}", m.text);
            for (it, sp) in items.iter().zip(&m.spans) {
                assert!(
                    sp.end <= m.text.len() && m.text.is_char_boundary(sp.start),
                    "{it:?}"
                );
            }
            if mode == Mode::Token {
                let map = Map::from_json(&m.map.to_json()).unwrap();
                assert_eq!(map, m.map);
                assert_eq!(restore_text(&m.text, &map).text, text);
            }
        }
    }

    #[test]
    fn spans_point_at_the_replacements() {
        let text = samples::expand("a {{github:1}} b 010-2345-6789 c {{aws-id:2}} d\n");
        let items = scan_text(&text, Some(2026));
        let m = mask_items(&text, &items, Mode::Token, &Map::default()).unwrap();
        let got: Vec<&str> = m.spans.iter().map(|s| &m.text[s.clone()]).collect();
        assert_eq!(got, ["[GITHUB_TOKEN_1]", "[전화번호_1]", "[AWS_KEY_ID_1]"]);
    }
}
