//! WebAssembly exports for the offline page (the only module with unsafe code: turning the
//! host's pointer/length pairs into slices).
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the result pointer,
//! low 32 bits its length). A result is `[u32 LE JSON length][JSON][binary]`; the caller
//! frees it with `mem_free`. Errors are `{"error": "...", "side": "a"|"b"}` with no binary.
//!
//! Input of every operation: the old and then the new version, each
//! `[u32 LE name length][name UTF-8][u8 1 = pasted text][u32 LE data length][data]`.
//! Options: the JSON of [`crate::json::parse_options`], plus `"date"` for the report.
#![allow(unsafe_code)]

use crate::{Input, compare, csv, json, report};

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

fn error(msg: &str, side: Option<char>) -> u64 {
    let side = side.map_or(String::from("null"), |c| format!("\"{c}\""));
    result(&format!("{{\"error\":{},\"side\":{side}}}", json::string(msg)), &[])
}

fn inputs(b: &[u8]) -> Option<(Input<'_>, Input<'_>)> {
    let mut p = 0usize;
    let mut take = |n: usize| -> Option<&[u8]> {
        let s = b.get(p..p.checked_add(n)?)?;
        p += n;
        Some(s)
    };
    let mut one = || -> Option<Input<'_>> {
        let nl = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        let name = String::from_utf8_lossy(take(nl)?).into_owned();
        let pasted = take(1)?[0] == 1;
        let dl = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        let bytes = take(dl)?;
        Some(Input { name, bytes, pasted })
    };
    let a = one()?;
    let b = one()?;
    Some((a, b))
}

fn run(
    ip: *const u8,
    il: usize,
    op: *const u8,
    ol: usize,
    out: fn(&crate::Comparison, &str) -> (String, Vec<u8>),
) -> u64 {
    let Some((a, b)) = inputs(slice(ip, il)) else { return error("bad input", None) };
    let o = std::str::from_utf8(slice(op, ol)).unwrap_or("");
    match compare(&a, &b, &json::parse_options(o)) {
        Ok(c) => {
            let (meta, data) = out(&c, o);
            result(&meta, &data)
        }
        Err(e) => error(&e.error.message_ko(), Some(e.side)),
    }
}

/// Compare: the JSON of [`json::meta`] with both views, no binary part.
#[unsafe(no_mangle)]
pub extern "C" fn op_compare(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    run(ip, il, op, ol, |c, _| (json::meta(c, true), Vec::new()))
}

/// The report: `{"changes": n}`, then the HTML file.
#[unsafe(no_mangle)]
pub extern "C" fn op_report(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    run(ip, il, op, ol, |c, o| {
        let date = json::string_field(o, "date");
        (format!("{{\"changes\":{}}}", c.changes.len()), report::html(c, date.as_deref()).into_bytes())
    })
}

/// The change list: `{"changes": n}`, then the CSV file.
#[unsafe(no_mangle)]
pub extern "C" fn op_csv(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    run(ip, il, op, ol, |c, _| (format!("{{\"changes\":{}}}", c.changes.len()), csv::changes(c)))
}
