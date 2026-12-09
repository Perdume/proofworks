//! WebAssembly exports (the only module with unsafe code).
//!
//! - `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`: byte buffers (align 1);
//! - `op_<name>` `(in_ptr, in_len, opt_ptr, opt_len) -> u64` for every operation of [`crate::run`]:
//!   the result buffer's pointer in the high 32 bits and its length in the low
//!   32 bits; the buffer is `[u32 LE: JSON length][JSON][bytes]` and the caller
//!   frees it with `mem_free`.
//!
//! Only built for wasm32: the result packs a 32-bit pointer. Native tests call
//! [`crate::run`] and [`crate::frame`], which is all these exports do.
#![allow(unsafe_code)]

use std::alloc::{Layout, alloc, dealloc};

/// Allocate `len` bytes for the host to fill.
#[unsafe(no_mangle)]
pub extern "C" fn mem_alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::NonNull::<u8>::dangling().as_ptr();
    }
    // SAFETY: size is non-zero, align 1 is valid.
    unsafe { alloc(Layout::from_size_align_unchecked(len, 1)) }
}

/// Free a buffer from `mem_alloc` or an operation result.
///
/// # Safety
/// `ptr` and `len` must come from `mem_alloc(len)` or from an `op_*` result,
/// and the buffer must not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mem_free(ptr: *mut u8, len: usize) {
    if len == 0 || ptr.is_null() {
        return;
    }
    // SAFETY: the caller passes a live allocation of `len` bytes, align 1.
    unsafe { dealloc(ptr, Layout::from_size_align_unchecked(len, 1)) }
}

fn slice<'a>(p: *const u8, len: usize) -> &'a [u8] {
    if p.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: the host wrote `len` bytes at `p` (from mem_alloc).
    unsafe { std::slice::from_raw_parts(p, len) }
}

fn give(v: Vec<u8>) -> u64 {
    let len = v.len();
    let p = mem_alloc(len);
    if len > 0 {
        // SAFETY: `p` is a fresh allocation of `len` bytes.
        unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), p, len) };
    }
    ((p as usize as u64) << 32) | len as u64
}

fn op(name: &str, ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    give(crate::frame(&crate::run(name, slice(ip, il), slice(op, ol))))
}

/// `inspect` (see [`crate::run`]).
#[unsafe(no_mangle)]
pub extern "C" fn op_inspect(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("inspect", ip, il, op_, ol)
}

/// `judge` (see [`crate::run`]).
#[unsafe(no_mangle)]
pub extern "C" fn op_judge(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("judge", ip, il, op_, ol)
}

/// `thumbleak` (see [`crate::run`]).
#[unsafe(no_mangle)]
pub extern "C" fn op_thumbleak(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("thumbleak", ip, il, op_, ol)
}

/// `pdf` (see [`crate::run`]).
#[unsafe(no_mangle)]
pub extern "C" fn op_pdf(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("pdf", ip, il, op_, ol)
}

/// `embedded` (see [`crate::run`]).
#[unsafe(no_mangle)]
pub extern "C" fn op_embedded(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("embedded", ip, il, op_, ol)
}

/// `check` (see [`crate::run`]).
#[unsafe(no_mangle)]
pub extern "C" fn op_check(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("check", ip, il, op_, ol)
}

/// `pdfneeds` (see [`crate::run`]).
#[unsafe(no_mangle)]
pub extern "C" fn op_pdfneeds(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("pdfneeds", ip, il, op_, ol)
}

/// `pdfcheck` (see [`crate::run`]).
#[unsafe(no_mangle)]
pub extern "C" fn op_pdfcheck(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("pdfcheck", ip, il, op_, ol)
}
