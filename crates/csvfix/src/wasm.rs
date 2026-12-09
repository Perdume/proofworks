//! WebAssembly exports for the offline page, and the option parsing they share with tests.
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the result pointer,
//! low 32 bits its length). A result is `[u32 LE JSON length][JSON][binary]`; the caller
//! frees it with `mem_free`. Errors are `{"error": "..."}` with no binary part.
//!
//! Options (JSON object, every member optional):
//! `name` (file name), `encoding` (`utf-8`, `cp949`, `utf-16le`, …), `delimiter` (`,` tab `;`
//! `|`), `header` (bool), `text_columns` (array of 0-based columns), `target` (`xlsx`,
//! `excel-csv`, `legacy-csv`, `web-csv`), `formula_guard`, `trim`, `nfc` (bools), `fallback`
//! (`similar`, `question`, `drop`, `ncr`), `preview_rows`; for `op_convert`, `files`: an array of
//! per-file objects with `encoding`, `delimiter`, `header`, `text_columns`.
#![allow(unsafe_code)]

use crate::json::{self, Json, Obj};
use crate::{Encoding, Fallback, FileOptions, Settings, Target, analyze, convert, load};

/// Per-file options from a JSON object.
pub fn file_options(j: &Json) -> FileOptions {
    FileOptions {
        encoding: j.get("encoding").and_then(Json::as_str).and_then(Encoding::from_name),
        delimiter: j.get("delimiter").and_then(Json::as_str).and_then(|d| match d {
            "," | "comma" => Some(b','),
            "\t" | "tab" => Some(b'\t'),
            ";" | "semicolon" => Some(b';'),
            "|" | "pipe" => Some(b'|'),
            _ => None,
        }),
        header: j.get("header").and_then(Json::as_bool),
        text_columns: j
            .get("text_columns")
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(Json::as_usize).collect()),
    }
}

/// Output settings from a JSON object.
pub fn settings(j: &Json) -> Settings {
    let d = Settings::default();
    let flag = |k: &str, v: bool| j.get(k).and_then(Json::as_bool).unwrap_or(v);
    Settings {
        target: j.get("target").and_then(Json::as_str).and_then(Target::from_code).unwrap_or(d.target),
        formula_guard: flag("formula_guard", d.formula_guard),
        trim: flag("trim", d.trim),
        nfc: flag("nfc", d.nfc),
        fallback: match j.get("fallback").and_then(Json::as_str) {
            Some("question") => Fallback::Question,
            Some("drop") => Fallback::Drop,
            Some("ncr") => Fallback::NumericRef,
            _ => Fallback::Similar,
        },
        preview_rows: j.get("preview_rows").and_then(Json::as_usize).unwrap_or(d.preview_rows).min(1000),
    }
}

/// Splits `[u32 LE name length][name][u32 LE data length][data]`… into files.
pub fn unpack(b: &[u8]) -> Option<Vec<(String, &[u8])>> {
    let mut files = Vec::new();
    let mut rest = b;
    let mut take = |n: usize| -> Option<&[u8]> {
        let (head, tail) = rest.split_at_checked(n)?;
        rest = tail;
        Some(head)
    };
    let u32le = |s: &[u8]| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
    let mut left = b.len();
    while left > 0 {
        let nl = u32le(take(4)?);
        let name = String::from_utf8(take(nl)?.to_vec()).ok()?;
        let dl = u32le(take(4)?);
        let data = take(dl)?;
        left -= 8 + nl + dl;
        files.push((name, data));
    }
    Some(files)
}

/// `op_analyze` without the memory plumbing: JSON report.
pub fn analyze_json(input: &[u8], opts: &str) -> String {
    let j = json::parse(opts).unwrap_or(Json::Null);
    let name = j.get("name").and_then(Json::as_str).unwrap_or("data.csv");
    let fo = file_options(&j);
    let st = settings(&j);
    let l = load(name, input, &fo);
    let mut a = analyze(&l, &st);
    if let Some(forced) = &fo.text_columns {
        for c in &mut a.columns {
            c.text = forced.contains(&c.index);
            c.reason = crate::ColReason::Chosen;
        }
    }
    a.to_json(&l)
}

/// `op_convert` without the memory plumbing: JSON summary and the output bytes.
pub fn convert_json(input: &[u8], opts: &str) -> Result<(String, Vec<u8>), String> {
    let j = json::parse(opts).unwrap_or(Json::Null);
    let files = unpack(input).ok_or("파일 목록을 읽을 수 없어요")?;
    if files.is_empty() {
        return Err(String::from("변환할 파일이 없어요"));
    }
    let per: Vec<Json> = j.get("files").and_then(Json::as_array).map(<[Json]>::to_vec).unwrap_or_default();
    let list: Vec<(&str, &[u8], FileOptions)> = files
        .iter()
        .enumerate()
        .map(|(i, (n, b))| (n.as_str(), *b, per.get(i).map(file_options).unwrap_or_default()))
        .collect();
    let st = settings(&j);
    let o = convert(&list, &st);
    let replaced = json::array(o.replaced.iter().take(500).map(|r| {
        Obj::new()
            .num("file", r.file)
            .num("row", r.row)
            .num("col", r.col)
            .str("text", &r.text)
            .str("replacement", &r.replacement)
            .end()
    }));
    let xlsx = o.xlsx_report.as_ref().map_or_else(
        || String::from("null"),
        |r| {
            Obj::new()
                .num("truncated_cells", r.truncated_cells.len())
                .num("dropped_cells", r.dropped_cells.iter().map(|d| d.1).sum())
                .raw(
                    "split_sheets",
                    &json::array(r.split_sheets.iter().map(|s| json::array(s.iter().map(|n| json::string(n))))),
                )
                .raw(
                    "renamed_sheets",
                    &json::array(r.renamed_sheets.iter().map(|(a, b)| json::array([json::string(a), json::string(b)]))),
                )
                .end()
        },
    );
    let meta = Obj::new()
        .str("filename", &o.filename)
        .str("mime", o.mime)
        .num("size", o.bytes.len())
        .str("target", st.target.code())
        .raw("text_columns", &json::array(o.text_columns.iter().map(|c| json::array(c.iter().map(|i| i.to_string())))))
        .num("numbers", o.numbers)
        .num("guarded", o.guarded)
        .num("trimmed", o.trimmed)
        .num("composed", o.composed)
        .num("replaced_count", o.replaced.len())
        .raw("replaced", &replaced)
        .raw("xlsx", &xlsx)
        .end();
    Ok((meta, o.bytes))
}

#[unsafe(no_mangle)]
pub extern "C" fn mem_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` and `len` must come from `mem_alloc(len)` or be an `op_*` result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mem_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: allocated as a Vec<u8> with capacity `len.max(1)` (mem_alloc) or a boxed
        // slice of exactly `len` bytes (result), both with alignment 1.
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
    }
}

fn slice<'a>(p: *const u8, len: usize) -> &'a [u8] {
    if p.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: the host wrote `len` bytes at `p`, a buffer from mem_alloc.
    unsafe { std::slice::from_raw_parts(p, len) }
}

fn result(meta: &str, data: &[u8]) -> u64 {
    let mut v = Vec::with_capacity(4 + meta.len() + data.len());
    v.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    v.extend_from_slice(meta.as_bytes());
    v.extend_from_slice(data);
    // keep capacity == len so mem_free(ptr, len) frees it exactly
    let b = v.into_boxed_slice();
    let len = b.len();
    let p = Box::into_raw(b) as *mut u8;
    ((p as usize as u64) << 32) | len as u64
}

fn opts<'a>(p: *const u8, len: usize) -> &'a str {
    std::str::from_utf8(slice(p, len)).unwrap_or("{}")
}

/// Diagnose one file: JSON report, no binary part.
#[unsafe(no_mangle)]
pub extern "C" fn op_analyze(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    result(&analyze_json(slice(ip, il), opts(op, ol)), &[])
}

/// Convert packed files (see [`unpack`]): JSON summary, then the output file.
#[unsafe(no_mangle)]
pub extern "C" fn op_convert(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    match convert_json(slice(ip, il), opts(op, ol)) {
        Ok((meta, bytes)) => result(&meta, &bytes),
        Err(e) => result(&Obj::new().str("error", &e).end(), &[]),
    }
}
