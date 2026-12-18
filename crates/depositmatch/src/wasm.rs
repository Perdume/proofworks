//! WebAssembly exports for the offline app (the only module with unsafe code: turning the
//! host's pointer/length pairs into slices).
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the result pointer,
//! low 32 bits its length). The input is `[u32 LE statement length][statement][roster]`
//! (see [`crate::pack`]); the options are one JSON object (see [`crate::Options`]). A result
//! is `[u32 LE JSON length][JSON][binary]`; the caller frees it with `mem_free`. Errors are
//! `{"error": code, "message": ...}` with no binary part.
#![allow(unsafe_code)]

use crate::json::{self, Json};
use crate::{Error, Options, report};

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

fn error(e: &Error) -> u64 {
    result(&report::error(e).to_string(), &[])
}

fn options(p: *const u8, len: usize) -> Result<Options, Error> {
    match std::str::from_utf8(slice(p, len)) {
        Ok(s) => Options::from_json(s),
        Err(_) => Err(Error::new("input", "선택 JSON이 UTF-8이 아니에요.")),
    }
}

fn run(ip: *const u8, il: usize, op: *const u8, ol: usize) -> Result<crate::Run, Error> {
    let o = options(op, ol)?;
    let (st, ro) = crate::unpack(slice(ip, il))?;
    crate::run(st, ro, &o)
}

/// Read the files that were given: `{"statement": FILE|ERROR|null, "roster": ...}`.
#[unsafe(no_mangle)]
pub extern "C" fn op_inspect(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let o = match options(op, ol) {
        Ok(o) => o,
        Err(e) => return error(&e),
    };
    let (st, ro) = match crate::unpack(slice(ip, il)) {
        Ok(p) => p,
        Err(e) => return error(&e),
    };
    let st = (!st.is_empty()).then(|| crate::statement(st, &o));
    let ro = (!ro.is_empty()).then(|| crate::roster(ro, &o));
    result(&report::inspect(st, ro).to_string(), &[])
}

/// Pair the deposits: the whole result as JSON.
#[unsafe(no_mangle)]
pub extern "C" fn op_match(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    match run(ip, il, op, ol) {
        Ok(r) => result(&report::matched(&r).to_string(), &[]),
        Err(e) => error(&e),
    }
}

/// The result workbook (요약, 명단별, 입금별).
#[unsafe(no_mangle)]
pub extern "C" fn op_xlsx(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    match run(ip, il, op, ol).and_then(|r| report::xlsx(&r)) {
        Ok(b) => {
            let meta = json::obj(vec![("bytes", json::n(b.len())), ("name", json::s("입금 대조 결과.xlsx"))]);
            result(&meta.to_string(), &b)
        }
        Err(e) => error(&e),
    }
}

/// The roster with the depositor names learned from decisions.
#[unsafe(no_mangle)]
pub extern "C" fn op_roster(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    match run(ip, il, op, ol).and_then(|r| report::roster_xlsx(&r)) {
        Ok((b, added)) => {
            let meta = json::obj(vec![
                ("bytes", json::n(b.len())),
                ("name", json::s("명단(입금자명 추가).xlsx")),
                ("added", json::n(added)),
            ]);
            result(&meta.to_string(), &b)
        }
        Err(e) => error(&e),
    }
}
