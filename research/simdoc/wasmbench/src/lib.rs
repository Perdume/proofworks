//! Exports for bench.mjs: `alloc`, `run`, `result_ptr`, `result_len`.
#![allow(unsafe_code)]

use simdoc::{Corpus, Options};

static mut RESULT: Vec<u8> = Vec::new();

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut v = vec![0u8; len];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

#[unsafe(no_mangle)]
pub extern "C" fn result_ptr() -> *const u8 {
    unsafe { (*std::ptr::addr_of!(RESULT)).as_ptr() }
}

#[unsafe(no_mangle)]
pub extern "C" fn result_len() -> usize {
    unsafe { (*std::ptr::addr_of!(RESULT)).len() }
}

/// Input: UTF-8, fields separated by NUL: the excluded text, then every document. Builds the
/// corpus, finds the pairs, renders the JSON report (kept for `result_ptr`). Returns the
/// number of pairs, or -1 when the input is not UTF-8.
#[unsafe(no_mangle)]
pub extern "C" fn run(ptr: *mut u8, len: usize, min_shared: usize) -> i32 {
    let bytes = unsafe { Vec::from_raw_parts(ptr, len, len) };
    let Ok(text) = std::str::from_utf8(&bytes) else { return -1 };
    let mut parts = text.split('\0');
    let mut c = Corpus::new(Options::default());
    if let Some(ex) = parts.next() {
        if !ex.is_empty() {
            c.exclude(ex);
        }
    }
    for (i, d) in parts.enumerate() {
        c.add(&i.to_string(), d);
    }
    let pairs = c.pairs(min_shared);
    let json = simdoc::json::report(&c, &pairs, min_shared);
    unsafe { RESULT = json.into_bytes() };
    pairs.len() as i32
}
