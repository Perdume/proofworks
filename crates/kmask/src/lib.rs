//! 개인정보 가리개 (kmask): the product around [`kpii`].
//!
//! Three operations, shared by the command line and the WebAssembly module of
//! the offline web app:
//!
//! - [`scan`]: find personal data in a text or a table (CSV, TSV, or a range
//!   pasted from a spreadsheet, which arrives tab-separated);
//! - [`apply`]: mask the findings the user kept, in one of three styles;
//! - [`restore`]: put the original values back into a reply.
//!
//! Every operation takes bytes and a JSON options object and returns a JSON
//! metadata object and bytes, which is exactly what crosses the WebAssembly
//! boundary (`[u32 LE: JSON length][JSON][bytes]`, see [`wasm`]).
#![deny(unsafe_code)]

pub mod json;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use json::{push_str, Json};
use kpii::{Confidence, Finding, Kind, KindSet, Options, Reason, Style, Table};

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
    Output { meta: m, data: Vec::new() }
}

/// A file read with [`hanenc`]: UTF-8, CP949 (옛 한글 형식) or UTF-16, detected.
pub struct Input {
    /// The text.
    pub text: String,
    /// The file started with a byte order mark.
    pub bom: bool,
    /// `ascii`, `utf-8`, `cp949`, `utf-16le`, `utf-16be` or `mixed`.
    pub encoding: &'static str,
    /// Characters that could not be decoded (became U+FFFD).
    pub errors: usize,
}

/// Read a file of any Korean encoding into text.
pub fn read_text(input: &[u8]) -> Input {
    // fast path: valid UTF-8 without NUL bytes (BOM-less UTF-16 has them) is
    // UTF-8 whatever else it might be; hanenc decides everything else
    if let Ok(s) = std::str::from_utf8(input) {
        if !input.contains(&0) {
            let (text, bom) = match s.strip_prefix('\u{feff}') {
                Some(t) => (t, true),
                None => (s, false),
            };
            let encoding = if text.is_ascii() { "ascii" } else { "utf-8" };
            return Input { text: text.to_owned(), bom, encoding, errors: 0 };
        }
    }
    let d = hanenc::detect(input);
    let bom = d.bom_len > 0;
    let r = hanenc::decode_as(input, d.encoding);
    Input { text: r.text, bom, encoding: d.encoding.name(), errors: r.errors }
}

/// Decode UTF-8 input with or without a byte order mark.
pub fn decode(input: &[u8]) -> Result<(&str, bool), ()> {
    let (b, bom) = match input.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(r) => (r, true),
        None => (input, false),
    };
    std::str::from_utf8(b).map(|s| (s, bom)).map_err(|_| ())
}

/// Does a pasted text look like a table (rows of the same number of tabs or
/// commas, and a header row that names at least one personal-data column)?
pub fn looks_like_table(text: &str) -> Option<u8> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).take(6).collect();
    if lines.len() < 2 {
        return None;
    }
    for d in [b'\t', b','] {
        let n = |l: &str| l.bytes().filter(|&c| c == d).count();
        let first = n(lines[0]);
        if first == 0 || !lines.iter().all(|l| n(l) == first) {
            continue;
        }
        if lines[0].split(d as char).any(|h| kpii::header_kind(h).is_some()) {
            return Some(d);
        }
    }
    None
}

fn kinds_from(j: Option<&Json>) -> KindSet {
    match j.and_then(Json::as_arr) {
        Some(a) => a.iter().filter_map(Json::as_str).filter_map(Kind::from_id).fold(KindSet::EMPTY, KindSet::with),
        None => KindSet::all(),
    }
}

/// Scan options from JSON: `kinds` (ids; default all, business numbers
/// included so the user can switch them on), `min` (`low` default: the app
/// shows low findings as unchecked suggestions), `year` (latest birth year),
/// `table` (`true`, `false` or absent for automatic).
pub fn scan_options(o: &Json) -> Options {
    Options {
        kinds: kinds_from(o.get("kinds")),
        min_confidence: o.get("min").and_then(Json::as_str).and_then(Confidence::from_id).unwrap_or(Confidence::Low),
        latest_birth_year: o.get("year").and_then(Json::as_usize).map_or(2099, |y| y.clamp(1900, 2999) as u16),
    }
}

/// Find personal data in a file of any Korean encoding. Metadata:
/// `{"encoding":"utf-8|cp949|..","bom":bool,"errors":n,"table":bool,"delimiter":",","header":[..],"columns":[kind|null],
///   "findings":[[start,end,"kind","confidence","reason",detail],..],
///   "reasons":{"code":"설명",..},"labels":{"kind":"이름",..}}`; the bytes are
/// the decoded UTF-8 text the offsets refer to (pass it to [`apply`]).
/// Appends a decimal number without the formatting machinery (the scan
/// metadata holds one per finding boundary).
fn push_num(out: &mut String, mut n: usize) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

pub fn scan(input: &[u8], opts: &Json) -> Output {
    let inp = read_text(input);
    let text = inp.text.as_str();
    let o = scan_options(opts);
    let table = match opts.get("table").and_then(Json::as_bool) {
        Some(true) => Some(kpii::cells(text).0),
        Some(false) => None,
        None => looks_like_table(text),
    };
    let (layout, findings) = match table {
        Some(_) => {
            let (l, f) = kpii::scan_csv(text, &o);
            (Some(l), f)
        }
        None => (None, kpii::scan(text, &o)),
    };
    let mut m = String::with_capacity(64 + findings.len() * 48);
    m.push_str(&format!("{{\"encoding\":\"{}\",\"bom\":{},\"errors\":{},\"table\":", inp.encoding, inp.bom, inp.errors));
    m.push_str(if layout.is_some() { "true" } else { "false" });
    if let Some(l) = &layout {
        m.push_str(",\"delimiter\":");
        push_str(&mut m, &(l.delimiter as char).to_string());
        m.push_str(",\"header\":[");
        for (i, h) in l.header.iter().enumerate() {
            if i > 0 {
                m.push(',');
            }
            push_str(&mut m, h);
        }
        m.push_str("],\"columns\":[");
        for (i, k) in l.kinds.iter().enumerate() {
            if i > 0 {
                m.push(',');
            }
            match k {
                Some(k) => push_str(&mut m, k.id()),
                None => m.push_str("null"),
            }
        }
        m.push_str("],\"rows\":");
        m.push_str(&l.rows.to_string());
    }
    m.push_str(",\"findings\":[");
    let mut reasons: Vec<Reason> = Vec::new();
    for (i, f) in findings.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push('[');
        push_num(&mut m, f.start);
        m.push(',');
        push_num(&mut m, f.end);
        for s in [f.kind.id(), f.confidence.id(), f.reason.code()] {
            m.push_str(",\"");
            m.push_str(s);
            m.push('"');
        }
        m.push(',');
        push_num(&mut m, f.detail);
        m.push(']');
        if !reasons.contains(&f.reason) {
            reasons.push(f.reason);
        }
    }
    m.push_str("],\"reasons\":{");
    for (i, r) in reasons.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        push_str(&mut m, r.code());
        m.push(':');
        push_str(&mut m, r.ko());
    }
    m.push_str("},\"labels\":{");
    for (i, k) in Kind::ALL.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        push_str(&mut m, k.id());
        m.push(':');
        push_str(&mut m, k.label());
    }
    m.push_str("}}");
    Output { meta: m, data: text.as_bytes().to_vec() }
}

/// Findings from `[[start,end,"kind",detail],..]` (extra elements ignored),
/// checked against the text: on char boundaries, sorted, not overlapping.
fn findings_from(text: &str, j: Option<&Json>) -> Result<Vec<Finding>, String> {
    let mut v = Vec::new();
    let mut prev = 0;
    for x in j.and_then(Json::as_arr).unwrap_or(&[]) {
        let a = x.as_arr().ok_or("finding is not an array")?;
        let start = a.first().and_then(Json::as_usize).ok_or("bad start")?;
        let end = a.get(1).and_then(Json::as_usize).ok_or("bad end")?;
        let kind = a.get(2).and_then(Json::as_str).and_then(Kind::from_id).ok_or("bad kind")?;
        let detail = a.get(5).or(a.get(3)).and_then(Json::as_usize).unwrap_or(0);
        if start < prev || start >= end || end > text.len() || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            return Err(format!("bad range {start}..{end}"));
        }
        prev = end;
        v.push(Finding { start, end, kind, confidence: Confidence::High, reason: Reason::FormatOnly, detail });
    }
    Ok(v)
}

/// Mask the findings in `opts.findings` with `opts.style` (`partial`, `full`,
/// `token`). Metadata: `{"count":n,"spans":[[s,e],..],"entries":n,"table":"…"}`
/// (`table` is the pseudonym table text, token style only); bytes: the masked text.
pub fn apply(input: &[u8], opts: &Json) -> Output {
    let Ok((text, bom)) = decode(input) else {
        return error("encoding", "UTF-8 텍스트가 아니에요");
    };
    let style = opts.get("style").and_then(Json::as_str).and_then(Style::from_id).unwrap_or(Style::Token);
    let f = match findings_from(text, opts.get("findings")) {
        Ok(f) => f,
        Err(e) => return error("findings", &e),
    };
    // "base": the table so far in this tab (or a loaded table file); its
    // values keep their pseudonyms and new ones continue the numbering
    let base = match opts.get("base").and_then(Json::as_str) {
        Some(t) if !t.is_empty() => match Table::from_text(t) {
            Ok(t) => t,
            Err(e) => return error("base", e),
        },
        _ => Table::default(),
    };
    let r = kpii::mask_with(text, &f, style, &base);
    let mut m = format!("{{\"count\":{},\"spans\":[", f.len());
    for (i, (s, e)) in r.spans.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str(&format!("[{s},{e}]"));
    }
    m.push_str(&format!("],\"entries\":{},\"bom\":{},\"table\":", r.table.entries.len(), bom));
    if style == Style::Token {
        push_str(&mut m, &r.table.to_text());
    } else {
        m.push_str("null");
    }
    m.push('}');
    Output { meta: m, data: r.text.into_bytes() }
}

/// Put originals back. `opts.table` is the table text from [`apply`].
/// Metadata: `{"replaced":n,"unknown":[[s,e],..]}`; bytes: the restored text.
pub fn restore(input: &[u8], opts: &Json) -> Output {
    let Ok((text, _)) = decode(input) else {
        return error("encoding", "UTF-8 텍스트가 아니에요");
    };
    let table = match Table::from_text(opts.get("table").and_then(Json::as_str).unwrap_or("")) {
        Ok(t) => t,
        Err(e) => return error("table", e),
    };
    let r = kpii::restore(text, &table);
    let mut m = format!("{{\"replaced\":{},\"entries\":{},\"unknown\":[", r.replaced, table.entries.len());
    for (i, (s, e)) in r.unknown.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str(&format!("[{s},{e}]"));
    }
    m.push_str("]}");
    Output { meta: m, data: r.text.into_bytes() }
}

/// Run an operation by name with JSON options text.
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts).map_err(|e| e.to_string()).and_then(|s| json::parse(s)) {
        Ok(o) => o,
        Err(e) => return error("options", &e),
    };
    match op {
        "scan" => scan(input, &o),
        "mask" => apply(input, &o),
        "restore" => restore(input, &o),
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
