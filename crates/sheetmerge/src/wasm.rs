//! WebAssembly exports for the offline page, and the option parsing they share with the
//! command line and the tests.
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the result pointer,
//! low 32 bits its length). A result is `[u32 LE JSON length][JSON][binary]`; the caller
//! frees it with `mem_free`. Errors are `{"error": "..."}` with no binary part.
//!
//! - `op_load(files, opts)`: reads the packed files ([`unpack`]) and keeps them for the
//!   calls that follow; JSON `{books, plan}`.
//! - `op_plan(files, opts)`: JSON plan for the plan options in `opts`.
//! - `op_merge(files, opts)`: JSON summary, then the output file.
//!
//! `op_plan` and `op_merge` read `files` when it is not empty, else use the files of the last
//! `op_load` (so the page sends the bytes once).
//!
//! Options (JSON object, every member optional):
//! `sheets` (`first`, `all`, `same`), `same_name`, `include_hidden`, `header_rows`
//! (`[[book, sheet, row], …]`), `exclude` (`[[book, sheet], …]`); `joins` (`[[keep, other], …]`),
//! `drops` (`[u, …]`), `renames` (`[[u, "name"], …]`) by the plan's column numbers or names;
//! `source_col` (a name, or `false` for none), `dedupe`, `skip_blank`, `skip_total` (bools),
//! `target` (`xlsx`, `excel-csv`, `legacy-csv`), `preview_rows`, `dry` (summary and preview
//! only, no file).
#![allow(unsafe_code)]

use std::sync::Mutex;

use crate::json::{self, Json, Obj};
use crate::{Book, Edits, MergeSettings, PlanOptions, SheetMode, Target, merge, plan, read_all, report, write};

/// Plan options from a JSON object.
pub fn plan_options(j: &Json) -> PlanOptions {
    let pairs = |k: &str| -> Vec<Vec<usize>> {
        j.get(k)
            .and_then(Json::as_array)
            .map(|a| {
                a.iter().filter_map(Json::as_array).map(|x| x.iter().filter_map(Json::as_usize).collect()).collect()
            })
            .unwrap_or_default()
    };
    PlanOptions {
        sheets: j.get("sheets").and_then(Json::as_str).and_then(SheetMode::from_code).unwrap_or_default(),
        same_name: j.get("same_name").and_then(Json::as_str).map(String::from),
        include_hidden: j.get("include_hidden").and_then(Json::as_bool).unwrap_or(false),
        header_rows: pairs("header_rows").iter().filter(|v| v.len() == 3).map(|v| ((v[0], v[1]), v[2])).collect(),
        exclude: pairs("exclude").iter().filter(|v| v.len() == 2).map(|v| (v[0], v[1])).collect(),
    }
}

/// Column edits from a JSON object. A column is a number of the plan's line-up, or a name
/// (`[["연락처", "전화번호"]]`) looked up in `union`: exact text first, then by
/// [`header_key`](tablediff::header_key).
pub fn edits(j: &Json, union: &[String]) -> Edits {
    let arr = |k: &str| j.get(k).and_then(Json::as_array).unwrap_or(&[]);
    let col = |v: &Json| -> Option<usize> {
        match v {
            Json::String(name) => union.iter().position(|u| u == name).or_else(|| {
                let k = tablediff::header_key(name);
                union.iter().position(|u| tablediff::header_key(u) == k)
            }),
            v => v.as_usize(),
        }
    };
    Edits {
        joins: arr("joins")
            .iter()
            .filter_map(Json::as_array)
            .filter_map(|p| Some((col(p.first()?)?, col(p.get(1)?)?)))
            .collect(),
        drops: arr("drops").iter().filter_map(col).collect(),
        renames: arr("renames")
            .iter()
            .filter_map(Json::as_array)
            .filter_map(|p| Some((col(p.first()?)?, String::from(p.get(1)?.as_str()?.trim()))))
            .filter(|(_, n)| !n.is_empty())
            .collect(),
    }
}

/// Merge settings from a JSON object.
pub fn merge_settings(j: &Json) -> MergeSettings {
    let d = MergeSettings::default();
    let flag = |k: &str, v: bool| j.get(k).and_then(Json::as_bool).unwrap_or(v);
    MergeSettings {
        source_col: match j.get("source_col") {
            Some(Json::Bool(false)) | Some(Json::Null) => None,
            Some(Json::String(s)) if !s.trim().is_empty() => Some(String::from(s.trim())),
            _ => d.source_col,
        },
        dedupe: flag("dedupe", d.dedupe),
        skip_blank_rows: flag("skip_blank", d.skip_blank_rows),
        skip_total_rows: flag("skip_total", d.skip_total_rows),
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

/// Reads packed files.
pub fn load_books(input: &[u8]) -> Result<Vec<Book>, String> {
    let files = unpack(input).ok_or("파일 목록을 읽을 수 없어요")?;
    if files.is_empty() {
        return Err(String::from("합칠 파일이 없어요"));
    }
    let list: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), *b)).collect();
    Ok(read_all(&list))
}

/// `op_load` without the memory plumbing.
pub fn load_json(books: &[Book], opts: &str) -> String {
    let j = json::parse(opts).unwrap_or(Json::Null);
    let p = plan(books, &plan_options(&j));
    Obj::new().raw("books", &report::books_json(books)).raw("plan", &report::plan_json(books, &p)).end()
}

/// `op_plan` without the memory plumbing.
pub fn plan_json(books: &[Book], opts: &str) -> String {
    let j = json::parse(opts).unwrap_or(Json::Null);
    report::plan_json(books, &plan(books, &plan_options(&j)))
}

/// `op_merge` without the memory plumbing: JSON summary and the output bytes.
pub fn merge_json(books: &[Book], opts: &str) -> Result<(String, Vec<u8>), String> {
    let j = json::parse(opts).unwrap_or(Json::Null);
    let p = plan(books, &plan_options(&j));
    if p.picks.is_empty() {
        return Err(String::from("합칠 표가 없어요"));
    }
    let e = edits(&j, &p.alignment.union);
    let m = merge(p, &e, &merge_settings(&j))?;
    let target = j.get("target").and_then(Json::as_str).and_then(Target::from_code).unwrap_or_default();
    let o = if j.get("dry").and_then(Json::as_bool).unwrap_or(false) {
        // a preview: everything but the file
        let text_columns = if target == Target::Xlsx { m.text_columns() } else { Vec::new() };
        crate::Output {
            filename: crate::output_name(&m, target),
            mime: target.mime(),
            text_columns,
            ..Default::default()
        }
    } else {
        write(&m, target)
    };
    let preview = j.get("preview_rows").and_then(Json::as_usize).unwrap_or(50).min(1000);
    Ok((report::merge_json(&m, &o, preview), o.bytes))
}

static BOOKS: Mutex<Vec<Book>> = Mutex::new(Vec::new());

fn with_books<T>(input: &[u8], f: impl FnOnce(&[Book]) -> T) -> Result<T, String> {
    if input.is_empty() {
        let g = BOOKS.lock().map_err(|_| String::from("내부 오류"))?;
        if g.is_empty() {
            return Err(String::from("먼저 파일을 넣어 주세요"));
        }
        Ok(f(&g))
    } else {
        Ok(f(&load_books(input)?))
    }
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

fn error(e: &str) -> u64 {
    result(&Obj::new().str("error", e).end(), &[])
}

fn opts<'a>(p: *const u8, len: usize) -> &'a str {
    std::str::from_utf8(slice(p, len)).unwrap_or("{}")
}

/// Read packed files and keep them: JSON `{books, plan}`.
#[unsafe(no_mangle)]
pub extern "C" fn op_load(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    match load_books(slice(ip, il)) {
        Ok(books) => {
            let meta = load_json(&books, opts(op, ol));
            if let Ok(mut g) = BOOKS.lock() {
                *g = books;
            }
            result(&meta, &[])
        }
        Err(e) => error(&e),
    }
}

/// The plan for the options: JSON.
#[unsafe(no_mangle)]
pub extern "C" fn op_plan(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let o = opts(op, ol);
    match with_books(slice(ip, il), |b| plan_json(b, o)) {
        Ok(meta) => result(&meta, &[]),
        Err(e) => error(&e),
    }
}

/// Merge and write: JSON summary, then the output file.
#[unsafe(no_mangle)]
pub extern "C" fn op_merge(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let o = opts(op, ol);
    match with_books(slice(ip, il), |b| merge_json(b, o)) {
        Ok(Ok((meta, bytes))) => result(&meta, &bytes),
        Ok(Err(e)) | Err(e) => error(&e),
    }
}
