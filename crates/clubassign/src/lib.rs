//! 동아리·방과후·선택과목 희망 배정 (clubassign), in the browser, without sending the lists
//! anywhere.
//!
//! - [`table`]: read a table (Excel, CSV in any Korean encoding, a pasted range).
//! - [`survey`]: the survey's columns (Google Forms grid questions too), spelling variants of
//!   a club, the capacity table, fixed places, last year's clubs, priority by grade, the draw.
//! - [`assign`]: the two optimal policies (choicealloc) and the two school methods, side by side.
//! - [`export`]: the Excel workbook with its certificate sheet, the Hangul roster, a CSV.
//! - [`verify`]: the result workbook handed back, checked against its certificate.
//!
//! [`run`] is the one entry point of the command line and the WebAssembly module: an
//! operation name, input bytes and JSON options in, JSON metadata and bytes out.
#![deny(unsafe_code)]

pub mod assign;
pub mod export;
pub mod json;
pub mod names;
pub mod survey;
pub mod table;
pub mod verify;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use json::{Json, push_str};

/// An operation's result: metadata (a JSON object) and the bytes it produced.
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// Bytes produced (a file to save), often empty.
    pub data: Vec<u8>,
}

fn error(message: &str) -> Output {
    let mut m = String::from("{\"error\":");
    push_str(&mut m, message);
    m.push('}');
    Output { meta: m, data: Vec::new() }
}

/// `[u32 LE: JSON length][JSON][bytes]`, what the WebAssembly operations return.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const HWPX: &str = "application/hwp+zip";
const CSV: &str = "text/csv";

/// Run operation `op` on `input`:
///
/// | op | input | result |
/// |---|---|---|
/// | `read` | a table file (or pasted text) | its rows |
/// | `inspect` | problem JSON (only `survey`, `columns`, `separate`, `merges` used) | columns, students, clubs, spelling groups, notes |
/// | `solve` | problem JSON | the four methods, clubs, every student, the unassigned and the seats open to them |
/// | `xlsx` / `hwpx` / `csv` | problem JSON | the file |
/// | `verify` | a result `.xlsx` | best or changed, and who differs |
///
/// Problem JSON: `{survey: rows, columns?, caps: rows, separate: [name], merges: [[from, to]],
/// fixed: rows, forbid: rows, priority: [3,2,1] or "3,2,1", policy: "min-unassigned" |
/// "rank-maximal", seed, title}`.
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let _ = opts;
    match op {
        "read" => match table::read(input) {
            Ok(t) => meta(table_json(&t)),
            Err(e) => error(&e),
        },
        "inspect" => with_json(input, |j| {
            let s = survey::survey(&survey::input_from_json(j)?)?;
            Ok(meta(survey::inspect_json(&s)))
        }),
        "solve" => with_json(input, |j| {
            let p = survey::problem(&survey::input_from_json(j)?)?;
            let a = assign::solve(&p)?;
            Ok(meta(assign::answer_json(&p, &a)))
        }),
        "xlsx" | "hwpx" | "csv" => with_json(input, |j| {
            let p = survey::problem(&survey::input_from_json(j)?)?;
            let a = assign::solve(&p)?;
            let (data, mime) = match op {
                "xlsx" => (export::xlsx(&p, &a), XLSX),
                "hwpx" => (export::hwpx(&p, &a), HWPX),
                _ => (export::csv(&p, &a), CSV),
            };
            let name = if op == "hwpx" { format!("{} - 동아리별 명단", p.title) } else { p.title.clone() };
            Ok(file(&name, op, mime, data))
        }),
        "verify" => match verify::verify_xlsx(input) {
            Ok(v) => meta(verify::verdict_json(&v)),
            Err(e) => error(&e),
        },
        "version" => meta(format!("{{\"clubassign\":\"{}\"}}", env!("CARGO_PKG_VERSION"))),
        _ => error(&format!("모르는 작업: {op}")),
    }
}

fn meta(m: String) -> Output {
    Output { meta: m, data: Vec::new() }
}

fn with_json(input: &[u8], f: impl FnOnce(&Json) -> Result<Output, String>) -> Output {
    let text = match std::str::from_utf8(input) {
        Ok(t) => t,
        Err(_) => return error("입력이 UTF-8 JSON이 아니에요"),
    };
    match json::parse(text).and_then(|j| f(&j)) {
        Ok(o) => o,
        Err(e) => error(&e),
    }
}

/// A file name from a title: characters Windows refuses become `_`.
pub fn file_stem(title: &str) -> String {
    let s: String = title.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
    let s = s.trim().trim_end_matches('.').to_string();
    if s.is_empty() { "동아리 배정 결과".into() } else { s }
}

fn file(title: &str, ext: &str, mime: &str, data: Vec<u8>) -> Output {
    let mut m = String::from("{\"filename\":");
    push_str(&mut m, &format!("{}.{ext}", file_stem(title)));
    m.push_str(",\"mime\":");
    push_str(&mut m, mime);
    m.push('}');
    Output { meta: m, data }
}

/// A table read by [`table::read`] as JSON.
pub fn table_json(t: &table::Table) -> String {
    let mut m = String::from("{\"rows\":[");
    for (k, r) in t.rows.iter().enumerate() {
        if k > 0 {
            m.push(',');
        }
        m.push('[');
        for (c, s) in r.iter().enumerate() {
            if c > 0 {
                m.push(',');
            }
            push_str(&mut m, s);
        }
        m.push(']');
    }
    m.push_str("],\"format\":");
    push_str(&mut m, t.format);
    m.push_str(",\"sheet\":");
    push_str(&mut m, &t.sheet);
    m.push_str(",\"encoding\":");
    push_str(&mut m, t.encoding);
    m.push_str(",\"warnings\":[");
    for (k, w) in t.warnings.iter().enumerate() {
        if k > 0 {
            m.push(',');
        }
        push_str(&mut m, w);
    }
    m.push_str("]}");
    m
}
