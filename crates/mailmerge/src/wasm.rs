//! WebAssembly exports for the offline page, and the operations they share with the command
//! line and the tests.
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the result pointer,
//! low 32 bits its length). A result is `[u32 LE JSON length][JSON][binary]`; the caller
//! frees it with `mem_free`. Errors are `{"error": "..."}` with no binary part.
//!
//! - `op_load(file, opts)`: reads the list (`name` in `opts` gives the file name; `pasted:
//!   true` reads the bytes as text pasted from a spreadsheet) and keeps it for the calls
//!   that follow; JSON `{list, preview, phone_column, email_column}`.
//! - `op_merge(file, opts)`: the report for [`Options`](crate::Options) in `opts` (the
//!   command line's `check --json` line without `input`); with `target` in `opts`, also the
//!   output file after the JSON, described by an `output` member.
//!
//! `op_merge` reads `file` when it is not empty, else uses the list of the last `op_load`
//! (so the page sends the bytes once).
#![allow(unsafe_code)]

use std::sync::Mutex;

use crate::json::{self, Json, Obj};
use crate::{Book, Options, findings, is_ok, list_json, merge, read, recipient, report_object, report_rest, write};

/// Reads the input of an operation: a file named by `name`, or pasted text (`pasted`).
pub fn read_input(bytes: &[u8], j: &Json) -> Result<Book, String> {
    if j.get("pasted").and_then(Json::as_bool).unwrap_or(false) {
        let text = String::from_utf8_lossy(bytes);
        let b = read::read_pasted(&text);
        if b.sheets.iter().all(|s| s.grid.is_empty()) {
            return Err(String::from("붙여 넣은 표가 비어 있어요."));
        }
        return Ok(b);
    }
    let name = j.get("name").and_then(Json::as_str).unwrap_or("명단");
    read::read(name, bytes).map_err(|p| p.message)
}

/// `op_load` without the memory plumbing.
pub fn load_json(book: &Book, opts: &str) -> String {
    let j = json::parse(opts).unwrap_or(Json::Null);
    let o = Options::from_json(&j);
    let list = read::list(book, o.sheet, o.header_row);
    let cells: Vec<Vec<String>> = list.rows.iter().map(|r| r.1.clone()).collect();
    let phone = recipient::guess_column(&list.columns, &cells, false);
    let email = recipient::guess_column(&list.columns, &cells, true);
    let preview = json::array(list.rows.iter().take(20).map(|(line, cells)| {
        Obj::new().num("line", *line).raw("cells", &json::array(cells.iter().map(|c| json::string(c)))).end()
    }));
    let name = |c: Option<usize>| c.and_then(|c| list.columns.get(c)).map(String::as_str);
    Obj::new()
        .raw("list", &list_json(book, &list))
        .raw("preview", &preview)
        .opt_str("phone_column", name(phone))
        .opt_str("email_column", name(email))
        .end()
}

/// `op_merge` without the memory plumbing: the report, and the output file when `opts` has
/// a `target`.
pub fn merge_json(book: &Book, opts: &str) -> (String, Vec<u8>) {
    let j = json::parse(opts).unwrap_or(Json::Null);
    let o = Options::from_json(&j);
    let list = read::list(book, o.sheet, o.header_row);
    let m = merge(&list, &o);
    let found = findings(&m);
    let ok = is_ok(&found, o.fail_on);
    let mut rest = report_rest(book, &list, &m, o.preview);
    let mut data = Vec::new();
    if j.get("target").and_then(Json::as_str).is_some() {
        let out = write(book, &list, &m, o.target);
        let desc = Obj::new()
            .str("filename", &out.filename)
            .str("mime", out.mime)
            .num("bytes", out.bytes.len())
            .num("guarded", out.guarded)
            .end();
        rest.pop();
        rest.push_str(",\"output\":");
        rest.push_str(&desc);
        rest.push('}');
        data = out.bytes;
    }
    (report_object(ok, &found, &rest), data)
}

static BOOK: Mutex<Option<Book>> = Mutex::new(None);

fn with_book<T>(input: &[u8], j: &Json, f: impl FnOnce(&Book) -> T) -> Result<T, String> {
    if input.is_empty() {
        let g = BOOK.lock().map_err(|_| String::from("내부 오류"))?;
        match g.as_ref() {
            Some(b) => Ok(f(b)),
            None => Err(String::from("먼저 명단 파일을 넣어 주세요.")),
        }
    } else {
        Ok(f(&read_input(input, j)?))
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

/// Reads the list and keeps it: JSON `{list, preview, phone_column, email_column}`. With
/// no input, describes the kept list again (another sheet or header row).
#[unsafe(no_mangle)]
pub extern "C" fn op_load(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let o = opts(op, ol);
    let j = json::parse(o).unwrap_or(Json::Null);
    let input = slice(ip, il);
    if input.is_empty() {
        return match with_book(input, &j, |b| load_json(b, o)) {
            Ok(meta) => result(&meta, &[]),
            Err(e) => error(&e),
        };
    }
    match read_input(input, &j) {
        Ok(book) => {
            let meta = load_json(&book, o);
            if let Ok(mut g) = BOOK.lock() {
                *g = Some(book);
            }
            result(&meta, &[])
        }
        Err(e) => error(&e),
    }
}

/// The report, and the output file when asked: JSON, then the file.
#[unsafe(no_mangle)]
pub extern "C" fn op_merge(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let o = opts(op, ol);
    let j = json::parse(o).unwrap_or(Json::Null);
    match with_book(slice(ip, il), &j, |b| merge_json(b, o)) {
        Ok((meta, bytes)) => result(&meta, &bytes),
        Err(e) => error(&e),
    }
}
