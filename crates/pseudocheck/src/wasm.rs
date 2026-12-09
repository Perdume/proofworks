//! WebAssembly exports (the only module with unsafe code).
//!
//! - `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`: byte buffers (align 1);
//! - `op_inspect`, `op_risk`, `op_search`, `op_preview`, `op_xlsx`, `op_report` `(in_ptr, in_len, opt_ptr, opt_len) -> u64`:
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

/// Sheets, header row and columns with suggested roles.
#[unsafe(no_mangle)]
pub extern "C" fn op_inspect(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("inspect", ip, il, op_, ol)
}

/// The risk now, the riskiest groups, unread values.
#[unsafe(no_mangle)]
pub extern "C" fn op_risk(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("risk", ip, il, op_, ol)
}

/// Every minimal generalization that reaches k (and l).
#[unsafe(no_mangle)]
pub extern "C" fn op_search(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("search", ip, il, op_, ol)
}

/// The chosen generalization: figures, rows before and after, class sizes.
#[unsafe(no_mangle)]
pub extern "C" fn op_preview(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("preview", ip, il, op_, ol)
}

/// The processed workbook (자료 + 처리 내역).
#[unsafe(no_mangle)]
pub extern "C" fn op_xlsx(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("xlsx", ip, il, op_, ol)
}

/// The review report (.hwpx, or .docx with `"format":"docx"`).
#[unsafe(no_mangle)]
pub extern "C" fn op_report(ip: *const u8, il: usize, op_: *const u8, ol: usize) -> u64 {
    op("report", ip, il, op_, ol)
}
