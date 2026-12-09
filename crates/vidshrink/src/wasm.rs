//! WebAssembly exports and the host file (the only module with unsafe code).
//!
//! - `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`: byte buffers (align 1);
//! - `op_inspect`, `op_plan`, `op_mux` `(in_ptr, in_len, opt_ptr, opt_len) -> u64`:
//!   the result buffer's pointer in the high 32 bits and its length in the low
//!   32 bits; the buffer is `[u32 LE: JSON length][JSON][bytes]` and the caller
//!   frees it with `mem_free`.
//!
//! The file being worked on is not copied in: the module imports
//! `vidshrink.src_size() -> f64` and `vidshrink.src_read(offset: f64, ptr,
//! len) -> u32` (1 = the bytes were written at `ptr`, 0 = not available),
//! which the page answers from a `File` (`FileReaderSync` in a worker, a cache
//! filled between calls otherwise). The reader only asks for box headers, the
//! `moov` and each `moof`, never the picture or sound bytes.
//!
//! Only built for wasm32: the result packs a 32-bit pointer. Native tests call
//! [`crate::run`] and [`crate::frame`] with a slice or file as the source,
//! which is all these exports do.
#![allow(unsafe_code)]

use std::alloc::{Layout, alloc, dealloc};

#[link(wasm_import_module = "vidshrink")]
unsafe extern "C" {
    fn src_size() -> f64;
    fn src_read(offset: f64, ptr: *mut u8, len: usize) -> u32;
}

struct Host;

impl crate::Source for Host {
    fn size(&self) -> u64 {
        // SAFETY: a host function without arguments.
        let s = unsafe { src_size() };
        if s.is_finite() && s >= 0.0 { s as u64 } else { 0 }
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
        if buf.is_empty() {
            return true;
        }
        // SAFETY: the host writes at most `buf.len()` bytes at `buf`.
        unsafe { src_read(offset as f64, buf.as_mut_ptr(), buf.len()) == 1 }
    }
}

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
    give(crate::frame(&crate::run(name, slice(ip, il), slice(op, ol), &Host)))
}

/// Describe the host file (see [`crate::inspect`]).
#[unsafe(no_mangle)]
pub extern "C" fn op_inspect(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("inspect", ip, il, op_, ol)
}

/// Encoder settings (see [`crate::plan::plan`]).
#[unsafe(no_mangle)]
pub extern "C" fn op_plan(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("plan", ip, il, op_, ol)
}

/// Lay out the result file (see [`crate::mux::mux`]).
#[unsafe(no_mangle)]
pub extern "C" fn op_mux(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("mux", ip, il, op_, ol)
}
