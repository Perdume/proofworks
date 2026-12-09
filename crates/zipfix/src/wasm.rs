//! WebAssembly exports for the offline app (the only module with unsafe
//! code: turning the host's pointer/length pairs into slices).
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the
//! result pointer, low 32 bits its length). A result is
//! `[u32 LE JSON length][JSON][binary]`; the caller frees it with `mem_free`.
//! Errors are `{"error": "..."}` with no binary part.
#![allow(unsafe_code)]

use crate::{fix, json, make, analyze, InFile};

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

fn opts(p: *const u8, len: usize) -> crate::Options {
    json::options(std::str::from_utf8(slice(p, len)).unwrap_or(""))
}

/// Analyze a ZIP: JSON report, no binary part.
#[unsafe(no_mangle)]
pub extern "C" fn op_analyze(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    match analyze(slice(ip, il), &opts(op, ol)) {
        Ok(r) => result(&json::report(&r), &[]),
        Err(e) => error(e),
    }
}

/// Fix a ZIP: JSON report, then the fixed archive.
#[unsafe(no_mangle)]
pub extern "C" fn op_fix(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    match fix(slice(ip, il), &opts(op, ol)) {
        Ok((r, z)) => result(&json::report(&r), &z),
        Err(e) => error(e),
    }
}

/// Make a ZIP from files packed as repeated
/// `[u32 path length][path UTF-8][f64 LE mtime seconds, NaN = none][u32 data length][data]`.
#[unsafe(no_mangle)]
pub extern "C" fn op_make(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let b = slice(ip, il);
    let mut files = Vec::new();
    let mut p = 0usize;
    let take = |p: &mut usize, n: usize| -> Option<&[u8]> {
        let s = b.get(*p..p.checked_add(n)?)?;
        *p += n;
        Some(s)
    };
    while p < b.len() {
        let Some(f) = (|| {
            let nl = u32::from_le_bytes(take(&mut p, 4)?.try_into().ok()?) as usize;
            let path = String::from_utf8(take(&mut p, nl)?.to_vec()).ok()?;
            let t = f64::from_le_bytes(take(&mut p, 8)?.try_into().ok()?);
            let dl = u32::from_le_bytes(take(&mut p, 4)?.try_into().ok()?) as usize;
            let data = take(&mut p, dl)?.to_vec();
            let mtime = if t.is_finite() && t >= 0.0 { Some(t as u64) } else { None };
            Some(InFile { path, data, mtime })
        })() else {
            return error("bad file list");
        };
        files.push(f);
    }
    match make(&files, &opts(op, ol)) {
        Ok((r, z)) => result(&json::report(&r), &z),
        Err(e) => error(e),
    }
}
