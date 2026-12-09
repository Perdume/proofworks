//! WebAssembly exports for the offline page (the only module with unsafe
//! code: turning the host's pointer/length pairs into slices).
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the
//! result pointer, low 32 bits its length). A result is
//! `[u32 LE JSON length][JSON][binary]`; the caller frees it with `mem_free`.
//! The input is the answer as UTF-8; the options are [`crate::json::options`].
//!
//! - `op_show`: the description ([`crate::describe`]), no binary part;
//! - `op_hwpx`, `op_docx`: `{"file": "<name>.hwpx", "bytes": n}` and the file.
#![allow(unsafe_code)]

use crate::json;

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

fn args(ip: *const u8, il: usize, op: *const u8, ol: usize) -> (String, crate::Options) {
    let src = String::from_utf8_lossy(slice(ip, il)).into_owned();
    let opts = json::options(std::str::from_utf8(slice(op, ol)).unwrap_or(""));
    (src, opts)
}

/// Describe an answer: preview, clean text, summary.
#[unsafe(no_mangle)]
pub extern "C" fn op_show(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let (src, opts) = args(ip, il, op, ol);
    result(&crate::describe(&src, &opts), &[])
}

fn file(ip: *const u8, il: usize, op: *const u8, ol: usize, ext: &str) -> u64 {
    let (src, opts) = args(ip, il, op, ol);
    let (doc, _) = crate::convert(&src, &opts);
    let bytes = if ext == "hwpx" {
        crate::hwpx(&doc, &opts)
    } else {
        crate::docx(&doc, &opts)
    };
    let name = format!("{}.{ext}", crate::file_stem(&doc.title));
    result(
        &format!(
            "{{\"file\":{},\"bytes\":{}}}",
            json::string(&name),
            bytes.len()
        ),
        &bytes,
    )
}

/// The `.hwpx` file.
#[unsafe(no_mangle)]
pub extern "C" fn op_hwpx(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    file(ip, il, op, ol, "hwpx")
}

/// The `.docx` file.
#[unsafe(no_mangle)]
pub extern "C" fn op_docx(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    file(ip, il, op, ol, "docx")
}
