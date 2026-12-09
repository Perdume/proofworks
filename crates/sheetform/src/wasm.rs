//! WebAssembly exports for the offline app (the only module with unsafe code: turning the
//! host's pointer/length pairs into slices).
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the result pointer,
//! low 32 bits its length). A result is `[u32 LE JSON length][JSON][binary]`; the caller
//! frees it with `mem_free`. Errors are `{"error": "..."}` with no binary part. Options are
//! one JSON object.
#![allow(unsafe_code)]

use crate::json::{self, Json};
use crate::{OpenOptions, Plan, sheetmap};

#[unsafe(no_mangle)]
pub extern "C" fn mem_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` and `len` must come from `mem_alloc` or an `op_*` result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mem_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: allocated with capacity `len` (mem_alloc or a boxed slice of `len`).
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len) });
    }
}

fn slice<'a>(p: *const u8, len: usize) -> &'a [u8] {
    if p.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: the host wrote `len` bytes at `p` (from mem_alloc).
    unsafe { std::slice::from_raw_parts(p, len) }
}

fn result(meta: &str, data: &[u8]) -> u64 {
    let mut v = Vec::with_capacity(4 + meta.len() + data.len());
    v.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    v.extend_from_slice(meta.as_bytes());
    v.extend_from_slice(data);
    let b = v.into_boxed_slice();
    let len = b.len();
    let p = Box::into_raw(b) as *mut u8;
    ((p as usize as u64) << 32) | len as u64
}

fn error(e: impl std::fmt::Display) -> u64 {
    result(&format!("{{\"error\":{}}}", json::string(&e.to_string())), &[])
}

fn opts(p: *const u8, len: usize) -> Json {
    std::str::from_utf8(slice(p, len)).ok().and_then(|s| json::parse(s).ok()).unwrap_or(Json::Obj(Vec::new()))
}

fn open_opts(o: &Json) -> OpenOptions {
    OpenOptions {
        sheet: o.get("sheet").and_then(Json::as_str).map(String::from),
        header_row: o.get("header_row").and_then(Json::as_i64).filter(|n| *n >= 1).map(|n| n as usize),
    }
}

fn plan(o: &Json) -> Result<Plan, crate::Error> {
    match o.get("plan") {
        Some(p) => Plan::from_value(p),
        None => Err(crate::Error::Recipe(String::from("레시피가 없어요."))),
    }
}

/// Read a source file: sheets, header row, columns, first rows.
#[unsafe(no_mangle)]
pub extern "C" fn op_open(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    match crate::open(slice(ip, il), &open_opts(&opts(op, ol))) {
        Ok(l) => result(&crate::loaded_meta(&l).to_string(), &[]),
        Err(e) => error(e),
    }
}

/// Read a form file: sheet name and columns.
#[unsafe(no_mangle)]
pub extern "C" fn op_form(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    match crate::template(slice(ip, il), &open_opts(&opts(op, ol))) {
        Ok(t) => result(&crate::template_meta(&t).to_string(), &[]),
        Err(e) => error(e),
    }
}

/// A first recipe: options `{"source":[...], "target":[...], "sheet":"..."}`.
#[unsafe(no_mangle)]
pub extern "C" fn op_suggest(_ip: *const u8, _il: usize, op: *const u8, ol: usize) -> u64 {
    let o = opts(op, ol);
    let list = |k: &str| -> Vec<String> {
        o.get(k)
            .and_then(Json::as_arr)
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default()
    };
    let mut p = Plan::new(crate::suggest(&list("source"), &list("target")));
    if let Some(s) = o.get("sheet").and_then(Json::as_str) {
        p.sheet = String::from(s);
    }
    let meta = json::obj(vec![("plan", p.to_value()), ("explain", json::s(&sheetmap::explain(&p.map)))]);
    result(&meta.to_string(), &[])
}

/// Check a recipe (`{"plan": ...}` or `{"text": "<recipe file>"}`): its canonical form
/// and the explanation, or an error.
#[unsafe(no_mangle)]
pub extern "C" fn op_check(_ip: *const u8, _il: usize, op: *const u8, ol: usize) -> u64 {
    let o = opts(op, ol);
    let p = match o.get("text").and_then(Json::as_str) {
        Some(t) => Plan::from_json(t),
        None => plan(&o),
    };
    match p {
        Ok(p) => result(&checked(&p), &[]),
        Err(e) => error(e),
    }
}

fn checked(p: &Plan) -> String {
    json::obj(vec![
        ("plan", p.to_value()),
        ("text", json::s(&p.to_json())),
        ("explain", json::s(&sheetmap::explain(&p.map))),
    ])
    .to_string()
}

/// The example recipe shipped with the app, as `op_check` gives it.
#[unsafe(no_mangle)]
pub extern "C" fn op_example(_ip: *const u8, _il: usize, _op: *const u8, _ol: usize) -> u64 {
    result(&checked(&crate::example_plan()), &[])
}

/// Convert a source file with `{"plan": ..., "write": true|false}`: the report, then the
/// output file when `write` is true.
#[unsafe(no_mangle)]
pub extern "C" fn op_convert(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let o = opts(op, ol);
    let p = match plan(&o) {
        Ok(p) => p,
        Err(e) => return error(e),
    };
    let l = match crate::open(slice(ip, il), &p.open_options()) {
        Ok(l) => l,
        Err(e) => return error(e),
    };
    let c = match crate::convert(&l, &p) {
        Ok(c) => c,
        Err(e) => return error(e),
    };
    if o.get("write").and_then(Json::as_bool) == Some(true) {
        match crate::write(&c, &p) {
            Ok(w) => result(&crate::converted_meta(&l, &p, &c, Some(&w)).to_string(), &w.bytes),
            Err(e) => error(e),
        }
    } else {
        result(&crate::converted_meta(&l, &p, &c, None).to_string(), &[])
    }
}
