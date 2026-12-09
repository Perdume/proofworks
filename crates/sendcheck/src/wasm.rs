//! WebAssembly exports: `mem_alloc`, `mem_free`, `op_check`, `op_copy`, `op_version`.
//!
//! Every `op_*` takes `(in_ptr, in_len, opt_ptr, opt_len)` (the file and a
//! query string of options, see [`crate::opts`]) and returns
//! `(ptr << 32) | len` of a buffer `[u32 LE JSON length][JSON][binary]` that
//! the caller releases with `mem_free(ptr, len)`. Inputs stay the caller's.
#![allow(unsafe_code)]

use std::boxed::Box;
use std::vec::Vec;

use crate::{Settings, json, opts};

/// Allocate `len` bytes for the caller to fill.
#[unsafe(no_mangle)]
pub extern "C" fn mem_alloc(len: usize) -> *mut u8 {
    let b: Box<[u8]> = std::vec![0u8; len].into_boxed_slice();
    Box::into_raw(b) as *mut u8
}

/// Release a buffer from [`mem_alloc`] or an `op_*` result.
///
/// # Safety
/// `ptr` and `len` must come from one of those calls, and be released once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mem_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(ptr, len)) });
    }
}

fn input<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: the caller passes a buffer it owns, from mem_alloc, for the
    // duration of the call.
    unsafe { core::slice::from_raw_parts(ptr, len) }
}

fn result(meta: &str, data: &[u8]) -> u64 {
    let mut v = Vec::with_capacity(4 + meta.len() + data.len());
    v.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    v.extend_from_slice(meta.as_bytes());
    v.extend_from_slice(data);
    let len = v.len();
    let ptr = Box::into_raw(v.into_boxed_slice()) as *mut u8;
    ((ptr as usize as u64) << 32) | len as u64
}

/// Check a file. Options: `year`, `min`, `kinds`.
#[unsafe(no_mangle)]
pub extern "C" fn op_check(in_ptr: *const u8, in_len: usize, opt_ptr: *const u8, opt_len: usize) -> u64 {
    let bytes = input(in_ptr, in_len);
    let q = std::string::String::from_utf8_lossy(input(opt_ptr, opt_len));
    let o = match opts::parse(&q) {
        Ok(o) => o,
        Err(e) => return result(&json::usage(&e), &[]),
    };
    let s = Settings { pii: o.settings.pii, ..Settings::default() };
    match crate::check(bytes, &s) {
        Ok(c) => result(&json::check(&c), &[]),
        Err(r) => result(&json::refusal(&r), &[]),
    }
}

/// Make a copy. Options: see [`crate::opts`]. The binary result is the new `.xlsx`.
#[unsafe(no_mangle)]
pub extern "C" fn op_copy(in_ptr: *const u8, in_len: usize, opt_ptr: *const u8, opt_len: usize) -> u64 {
    let bytes = input(in_ptr, in_len);
    let q = std::string::String::from_utf8_lossy(input(opt_ptr, opt_len));
    let o = match opts::parse(&q) {
        Ok(o) => o,
        Err(e) => return result(&json::usage(&e), &[]),
    };
    match crate::copy(bytes, &o) {
        Ok(c) => result(&json::copy(&c), &c.bytes),
        Err(r) => result(&json::refusal(&r), &[]),
    }
}

/// Version and the places the checker knows.
#[unsafe(no_mangle)]
pub extern "C" fn op_version(_: *const u8, _: usize, _: *const u8, _: usize) -> u64 {
    let meta = std::format!("{{\"ok\":true,\"version\":\"{}\"}}", env!("CARGO_PKG_VERSION"));
    result(&meta, &[])
}
