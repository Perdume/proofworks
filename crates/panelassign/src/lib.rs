//! 면접·심사 위원 배정, 면접·상담 시간 배정 (panelassign), in the browser, without sending
//! the lists anywhere.
//!
//! - [`table`]: read a table (Excel, CSV in any Korean encoding, a pasted range).
//! - [`panel`]: reviewers for every applicant: exclusions (same organisation, the conflict
//!   table), quotas (blank = shared out evenly), field fit 0..3; fewest empty seats → fewest
//!   unfitting assignments → largest score total → even loads.
//! - [`slots`]: interview or conference times from 1st..kth choices or "every time that
//!   suits" checkbox answers, with capacities; fewest without a time → most 1st choices.
//! - [`flow`]: `choicealloc::flow`, the minimum-cost flow both use, its optimality
//!   certificate (potentials) and the independent checker (`choicealloc::check`).
//! - [`export`]: Excel workbooks and a Hangul document.
//!
//! [`run`] is the one entry point of the command line and the WebAssembly module: an
//! operation name, input bytes and JSON options in, JSON metadata and bytes out.
#![deny(unsafe_code)]

pub use choicealloc::flow;
pub mod export;
pub mod json;
pub mod panel;
pub mod slots;
pub mod table;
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

/// Run operation `op` on `input`:
///
/// | op | input | result |
/// |---|---|---|
/// | `read` | a table file (or pasted text) | its rows |
/// | `panel_inspect` | panel problem JSON | counts, columns found, notes |
/// | `panel` | panel problem JSON | the assignment, reasons, stats, certificate |
/// | `panel_xlsx` / `panel_hwpx` | panel problem JSON (+ `title`) | the file |
/// | `panel_verify` | `{problem, assign, missing, potentials}` | the certificate checked |
/// | `slots_inspect` / `slots` | time problem JSON (+ `notice`) | as above |
/// | `slots_xlsx` | time problem JSON (+ `title`, `notice`) | the file |
/// | `slots_verify` | `{problem, assign, missing, potentials}` | the certificate checked |
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let _ = opts;
    match op {
        "read" => match table::read(input) {
            Ok(t) => Output { meta: table_json(&t), data: Vec::new() },
            Err(e) => error(&e),
        },
        "panel_inspect" => with_json(input, |j| {
            let p = panel::read(&panel::input_from_json(j)?)?;
            Ok(meta(panel::inspect_json(&p)))
        }),
        "panel" => with_json(input, |j| {
            let p = panel::read(&panel::input_from_json(j)?)?;
            let a = panel::solve(&p)?;
            Ok(meta(panel::answer_json(&p, &a)))
        }),
        "panel_xlsx" | "panel_hwpx" => with_json(input, |j| {
            let p = panel::read(&panel::input_from_json(j)?)?;
            let a = panel::solve(&p)?;
            let title = title_of(j, "위원 배정 결과");
            let (data, ext, mime) = if op == "panel_xlsx" {
                (export::panel_xlsx(&p, &a, &title), "xlsx", XLSX)
            } else {
                (export::panel_hwpx(&p, &a, &format!("{title} - 위원별 심사 명단")), "hwpx", HWPX)
            };
            Ok(file(&title, ext, mime, data))
        }),
        "panel_verify" => with_json(input, |j| {
            let p = panel::read(&panel::input_from_json(j.get("problem").ok_or("problem이 없어요")?)?)?;
            let inst = panel::instance(&p)?;
            Ok(meta(verify_json(&inst, j)?))
        }),
        "slots_inspect" => with_json(input, |j| {
            let p = slots::read(&slots::input_from_json(j)?)?;
            Ok(meta(slots::inspect_json(&p)))
        }),
        "slots" => with_json(input, |j| {
            let p = slots::read(&slots::input_from_json(j)?)?;
            let a = slots::solve(&p)?;
            Ok(meta(slots::answer_json(&p, &a, &notice_of(j))))
        }),
        "slots_xlsx" => with_json(input, |j| {
            let p = slots::read(&slots::input_from_json(j)?)?;
            let a = slots::solve(&p)?;
            let title = title_of(j, "시간 배정 결과");
            Ok(file(&title, "xlsx", XLSX, export::slots_xlsx(&p, &a, &title, &notice_of(j))))
        }),
        "slots_verify" => with_json(input, |j| {
            let p = slots::read(&slots::input_from_json(j.get("problem").ok_or("problem이 없어요")?)?)?;
            let inst = slots::instance(&p)?;
            Ok(meta(verify_json(&inst, j)?))
        }),
        "version" => meta(format!("{{\"panelassign\":\"{}\"}}", env!("CARGO_PKG_VERSION"))),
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

fn title_of(j: &Json, default: &str) -> String {
    match j.get("title").and_then(Json::as_str).map(str::trim) {
        Some(t) if !t.is_empty() => t.chars().take(80).collect(),
        _ => default.to_string(),
    }
}

fn notice_of(j: &Json) -> String {
    match j.get("notice").and_then(Json::as_str) {
        Some(t) if !t.trim().is_empty() => t.chars().take(500).collect(),
        _ => slots::DEFAULT_NOTICE.to_string(),
    }
}

/// A file name from a title: characters Windows refuses become `_`.
pub fn file_stem(title: &str) -> String {
    let s: String = title.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
    let s = s.trim().trim_end_matches('.').to_string();
    if s.is_empty() { "배정 결과".into() } else { s }
}

fn file(title: &str, ext: &str, mime: &str, data: Vec<u8>) -> Output {
    let mut m = String::from("{\"filename\":");
    push_str(&mut m, &format!("{}.{ext}", file_stem(title)));
    m.push_str(",\"mime\":");
    push_str(&mut m, mime);
    m.push('}');
    Output { meta: m, data }
}

fn verify_json(inst: &flow::Instance, j: &Json) -> Result<String, String> {
    let (assign, missing, pot) = panel::claim_from_json(j)?;
    let r = flow::verify(inst, &assign, &missing, &pot);
    let mut o = String::from("{\"ok\":");
    o.push_str(if r.is_ok() { "true" } else { "false" });
    o.push_str(",\"message\":");
    match &r {
        Ok(()) => push_str(&mut o, "이 배정이 같은 규칙에서 가장 좋은 배정임을 확인했어요"),
        Err(flow::Why(w)) => push_str(&mut o, &format!("증명서가 맞지 않아요: {w}")),
    }
    if r.is_ok() || assign.len() == inst.demand.len() {
        o.push_str(",\"cost\":");
        push_str(&mut o, &flow::cost_of(inst, &assign, &missing).to_string());
    }
    o.push('}');
    Ok(o)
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
