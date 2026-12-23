//! WebAssembly exports: `mem_alloc`, `mem_free`, `op_scan`, `op_lock`,
//! `op_report`, `op_version`.
//!
//! Every `op_*` takes `(in_ptr, in_len, opt_ptr, opt_len)` (the input bytes
//! and a query string of options, see [`crate::opts`]) and returns
//! `(ptr << 32) | len` of a buffer `[u32 LE JSON length][JSON][binary]` that
//! the caller releases with `mem_free(ptr, len)`. Inputs stay the caller's.
#![allow(unsafe_code)]

use std::boxed::Box;
use std::string::String;
use std::vec::Vec;

use crate::json::push_str;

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

fn error(code: &str, message: &str) -> String {
    let mut m = String::from("{\"ok\":false,\"error\":");
    push_str(&mut m, code);
    m.push_str(",\"message\":");
    push_str(&mut m, message);
    m.push('}');
    m
}

fn query(ptr: *const u8, len: usize) -> Result<crate::opts::Query, String> {
    let q = String::from_utf8_lossy(input(ptr, len));
    crate::opts::parse(&q)
}

/// Read one file. Options: `name`, `kinds`, `year`, `password`, and
/// `size`: with `size` and no bytes, a file that is not read by its name and
/// size gets its report, and any other `{"ok":true,"need":true}` (send it).
#[unsafe(no_mangle)]
pub extern "C" fn op_scan(in_ptr: *const u8, in_len: usize, opt_ptr: *const u8, opt_len: usize) -> u64 {
    let q = match query(opt_ptr, opt_len) {
        Ok(q) => q,
        Err(e) => return result(&error("usage", &e), &[]),
    };
    let bytes = input(in_ptr, in_len);
    let size = q.size.unwrap_or(bytes.len() as u64);
    if let Some(r) = crate::skip_by_name(&q.name, size) {
        return result(&crate::out::page_meta(&r), &[]);
    }
    if q.size.is_some_and(|n| n > 0) && bytes.is_empty() {
        return result("{\"ok\":true,\"need\":true}", &[]);
    }
    let r = crate::scan_file(&q.name, bytes, &q.settings);
    result(&crate::out::page_meta(&r), &[])
}

/// The locked ZIP of the files in the input (see [`crate::lock::members`]).
/// Options: `password`, `seed` (hex, at least 32 random bytes).
#[unsafe(no_mangle)]
pub extern "C" fn op_lock(in_ptr: *const u8, in_len: usize, opt_ptr: *const u8, opt_len: usize) -> u64 {
    let q = match query(opt_ptr, opt_len) {
        Ok(q) => q,
        Err(e) => return result(&error("usage", &e), &[]),
    };
    let Some(files) = crate::lock::members(input(in_ptr, in_len)) else {
        return result(&error("usage", "bad file records"), &[]);
    };
    let pw = q.settings.password.unwrap_or_default();
    match crate::lock::lock(&files, &pw, &q.seed) {
        Ok(z) => result(&std::format!("{{\"ok\":true,\"files\":{},\"bytes\":{}}}", files.len(), z.len()), &z),
        Err(e) => result(&error(e.id(), &e.ko()), &[]),
    }
}

/// The result workbook from records (JSON lines of `{"path":…,…}`).
#[unsafe(no_mangle)]
pub extern "C" fn op_report(in_ptr: *const u8, in_len: usize, _: *const u8, _: usize) -> u64 {
    let text = String::from_utf8_lossy(input(in_ptr, in_len));
    match crate::xlsx::workbook(&text) {
        Ok(x) => result(&std::format!("{{\"ok\":true,\"bytes\":{}}}", x.len()), &x),
        Err(e) => result(&error("usage", &e), &[]),
    }
}

/// Version.
#[unsafe(no_mangle)]
pub extern "C" fn op_version(_: *const u8, _: usize, _: *const u8, _: usize) -> u64 {
    let meta = std::format!("{{\"ok\":true,\"version\":\"{}\"}}", env!("CARGO_PKG_VERSION"));
    result(&meta, &[])
}
