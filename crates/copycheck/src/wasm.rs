//! WebAssembly exports for the offline page (the only module with unsafe code: turning the
//! host's pointer/length pairs into slices).
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the result pointer,
//! low 32 bits its length). A result is `[u32 LE JSON length][JSON][binary]`; the caller
//! frees it with `mem_free`. A malformed input gives `{"error": "..."}` with no binary.
//!
//! Input of every operation: `[u32 LE count]`, then per file
//! `[u8 role: 0 assignment, 1 excluded text, 2 more when the page could not open it]`
//! `[u32 LE name length][name UTF-8][u32 LE data length][data]`.
//! Options: the JSON of [`crate::json::parse_options`].
#![allow(unsafe_code)]

use crate::{Input, LoadError, check, json, xlsx};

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

/// The files of an input: (assignments, excluded texts).
fn inputs(b: &[u8]) -> Option<(Vec<Input<'_>>, Vec<Input<'_>>)> {
    let mut p = 0usize;
    let mut take = |n: usize| -> Option<&[u8]> {
        let s = b.get(p..p.checked_add(n)?)?;
        p += n;
        Some(s)
    };
    let count = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
    let (mut docs, mut handouts) = (Vec::new(), Vec::new());
    for _ in 0..count {
        let role = take(1)?[0];
        let nl = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        let name = String::from_utf8_lossy(take(nl)?).into_owned();
        let dl = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        let bytes = take(dl)?;
        let opened = role & 2 == 0;
        let input = if opened { Input::new(&name, bytes) } else { Input::failed(&name, LoadError::Unopened) };
        if role & 1 == 1 { &mut handouts } else { &mut docs }.push(input);
    }
    Some((docs, handouts))
}

fn run(ip: *const u8, il: usize, op: *const u8, ol: usize, xlsx_out: bool) -> u64 {
    let Some((docs, handouts)) = inputs(slice(ip, il)) else {
        return result("{\"error\":\"bad input\"}", &[]);
    };
    let (opts, texts) = json::parse_options(std::str::from_utf8(slice(op, ol)).unwrap_or(""));
    let c = check(&docs, &handouts, &opts);
    if xlsx_out {
        return result(&format!("{{\"pairs\":{}}}", c.pairs.len()), &xlsx::workbook(&c));
    }
    let names: Vec<String> = docs.iter().map(|d| d.name.clone()).collect();
    result(&json::line(&c, &names, texts), &[])
}

/// The check: the JSON line of `copycheck --json` (with `"texts"` when asked), no binary.
#[unsafe(no_mangle)]
pub extern "C" fn op_check(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    run(ip, il, op, ol, false)
}

/// The Excel list: `{"pairs": n}`, then the .xlsx file.
#[unsafe(no_mangle)]
pub extern "C" fn op_xlsx(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    run(ip, il, op, ol, true)
}
