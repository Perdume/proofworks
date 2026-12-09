//! C ABI / WebAssembly exports for [`k8squantity`].
//!
//! The core crate is `#![forbid(unsafe_code)]`, and exporting a symbol needs
//! `#[unsafe(no_mangle)]`, so the exports live here. Unsafe code is limited to
//! turning caller-provided (pointer, length) pairs into slices.
//!
//! Every function takes UTF-8-or-not byte strings as (ptr, len) and writes its
//! result into (out, cap). The return value is the full result length; if it
//! is larger than `cap`, nothing usable was written and the caller retries
//! with a larger buffer. Negative values are errors:
//!
//! | code | meaning |
//! |---|---|
//! | -1 | `ErrFormatWrong` |
//! | -2 | `ErrNumeric` |
//! | -3 | `ErrSuffix` |
//! | -4 | apimachinery panics on this input |
//! | -5 | result too large |
//!
//! WebAssembly hosts allocate input/output buffers with [`k8sq_alloc`] and
//! release them with [`k8sq_free`]; `js/k8squantity.mjs` wraps all of this.
#![no_std]
#![deny(unsafe_code)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use k8squantity::lint::{self, Finding};
use k8squantity::{Fault, ParseError, Quantity};

#[cfg(all(target_arch = "wasm32", not(test)))]
mod wasm_rt {
    //! Bump-free allocator and panic handler for the freestanding wasm build.
    #![allow(unsafe_code)]
    use core::alloc::{GlobalAlloc, Layout};

    struct WasmAlloc;
    const PAGE: usize = 65536;

    // A simple size-class-free allocator on top of memory.grow with a free
    // list per power-of-two size. Single-threaded wasm only.
    static mut FREE: [usize; 48] = [0; 48];

    fn class(size: usize, align: usize) -> usize {
        let n = size.max(align).max(8).next_power_of_two();
        n.trailing_zeros() as usize
    }

    unsafe impl GlobalAlloc for WasmAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let c = class(layout.size(), layout.align());
            unsafe {
                let head = FREE[c];
                if head != 0 {
                    FREE[c] = *(head as *const usize);
                    return head as *mut u8;
                }
                let size = 1usize << c;
                if size >= PAGE {
                    let pages = size / PAGE;
                    let prev = core::arch::wasm32::memory_grow(0, pages);
                    if prev == usize::MAX {
                        return core::ptr::null_mut();
                    }
                    return (prev * PAGE) as *mut u8;
                }
                // carve a page into blocks of this class
                let prev = core::arch::wasm32::memory_grow(0, 1);
                if prev == usize::MAX {
                    return core::ptr::null_mut();
                }
                let base = prev * PAGE;
                let mut off = size;
                while off + size <= PAGE {
                    let p = base + off;
                    *(p as *mut usize) = FREE[c];
                    FREE[c] = p;
                    off += size;
                }
                base as *mut u8
            }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            let c = class(layout.size(), layout.align());
            unsafe {
                *(ptr as *mut usize) = FREE[c];
                FREE[c] = ptr as usize;
            }
        }
    }

    #[global_allocator]
    static A: WasmAlloc = WasmAlloc;

    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo) -> ! {
        core::arch::wasm32::unreachable()
    }
}

#[cfg(not(target_arch = "wasm32"))]
extern crate std;

const E_FORMAT: i64 = -1;
const E_NUMERIC: i64 = -2;
const E_SUFFIX: i64 = -3;
const E_PANIC: i64 = -4;
const E_TOO_LARGE: i64 = -5;

fn perr(e: ParseError) -> i64 {
    match e {
        ParseError::FormatWrong => E_FORMAT,
        ParseError::Numeric => E_NUMERIC,
        ParseError::Suffix => E_SUFFIX,
        ParseError::Panic(_) => E_PANIC,
    }
}

fn ferr(f: Fault) -> i64 {
    match f {
        Fault::Panic(_) => E_PANIC,
        Fault::TooLarge => E_TOO_LARGE,
    }
}

#[allow(unsafe_code)]
fn input<'a>(p: *const u8, len: usize) -> &'a [u8] {
    if p.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: the caller guarantees `p` points to `len` readable bytes.
    unsafe { core::slice::from_raw_parts(p, len) }
}

#[allow(unsafe_code)]
fn output(out: *mut u8, cap: usize, bytes: &[u8]) -> i64 {
    if bytes.len() <= cap && !out.is_null() {
        // SAFETY: the caller guarantees `out` points to `cap` writable bytes.
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()) };
    }
    bytes.len() as i64
}

fn parse(p: *const u8, len: usize) -> Result<Quantity, i64> {
    Quantity::parse_bytes(input(p, len)).map_err(perr)
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// `ParseQuantity(in).String()` into `out`.
///
/// # Safety
/// See the crate documentation: valid (pointer, length) pairs only.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn k8sq_string(p: *const u8, len: usize, out: *mut u8, cap: usize) -> i64 {
    match parse(p, len) {
        Ok(q) => match q.try_string() {
            Ok(s) => output(out, cap, s.as_bytes()),
            Err(f) => ferr(f),
        },
        Err(e) => e,
    }
}

/// `CanonicalizeBytes` (never the echoed input) into `out`.
///
/// # Safety
/// See the crate documentation: valid (pointer, length) pairs only.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn k8sq_canonical(p: *const u8, len: usize, out: *mut u8, cap: usize) -> i64 {
    match parse(p, len) {
        Ok(q) => match q.try_canonical() {
            Ok(s) => output(out, cap, s.as_bytes()),
            Err(f) => ferr(f),
        },
        Err(e) => e,
    }
}

/// JSON description: string, canonical, format, value, milliValue, exact value parts.
///
/// # Safety
/// See the crate documentation: valid (pointer, length) pairs only.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn k8sq_describe(p: *const u8, len: usize, out: *mut u8, cap: usize) -> i64 {
    let q = match parse(p, len) {
        Ok(q) => q,
        Err(e) => return e,
    };
    let (Ok(s), Ok(c)) = (q.try_string(), q.try_canonical()) else { return E_PANIC };
    let (neg, digits, exp) = q.decimal_parts();
    let j = format!(
        "{{\"string\":{},\"canonical\":{},\"format\":{},\"value\":\"{}\",\"milliValue\":\"{}\",\"negative\":{},\"digits\":\"{}\",\"exp10\":{},\"approxFloat64\":{}}}",
        json_str(&s),
        json_str(&c),
        json_str(q.format().as_str()),
        q.value(),
        q.milli_value(),
        neg,
        digits,
        exp,
        {
            let f = q.as_approximate_f64();
            if f.is_finite() { format!("{f:?}") } else { String::from("null") }
        }
    );
    output(out, cap, j.as_bytes())
}

/// Exact comparison: -1, 0, 1; errors as negative codes below -1... are
/// reported through `err` (0 on success).
///
/// # Safety
/// See the crate documentation: valid (pointer, length) pairs only.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn k8sq_cmp(a: *const u8, alen: usize, b: *const u8, blen: usize, err: *mut i32) -> i32 {
    let r = parse(a, alen).and_then(|qa| parse(b, blen).map(|qb| qa.cmp_value(&qb)));
    let (v, e) = match r {
        Ok(Ordering::Less) => (-1, 0),
        Ok(Ordering::Equal) => (0, 0),
        Ok(Ordering::Greater) => (1, 0),
        Err(e) => (0, e as i32),
    };
    if !err.is_null() {
        // SAFETY: the caller passes a valid pointer or null.
        unsafe { *err = e };
    }
    v
}

fn arith(a: *const u8, alen: usize, b: *const u8, blen: usize, out: *mut u8, cap: usize, sub: bool) -> i64 {
    let (qa, qb) = match (parse(a, alen), parse(b, blen)) {
        (Ok(x), Ok(y)) => (x, y),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    let r = if sub { qa.try_sub(&qb) } else { qa.try_add(&qb) };
    match r.and_then(|q| q.try_string()) {
        Ok(s) => output(out, cap, s.as_bytes()),
        Err(f) => ferr(f),
    }
}

/// `a.Add(b)`; result `String()` into `out`.
///
/// # Safety
/// See the crate documentation: valid (pointer, length) pairs only.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn k8sq_add(
    a: *const u8,
    alen: usize,
    b: *const u8,
    blen: usize,
    out: *mut u8,
    cap: usize,
) -> i64 {
    arith(a, alen, b, blen, out, cap, false)
}

/// `a.Sub(b)`; result `String()` into `out`.
///
/// # Safety
/// See the crate documentation: valid (pointer, length) pairs only.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn k8sq_sub(
    a: *const u8,
    alen: usize,
    b: *const u8,
    blen: usize,
    out: *mut u8,
    cap: usize,
) -> i64 {
    arith(a, alen, b, blen, out, cap, true)
}

/// Lint findings as a JSON array of {code, severity, message}.
///
/// # Safety
/// See the crate documentation: valid (pointer, length) pairs only.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn k8sq_lint(p: *const u8, len: usize, out: *mut u8, cap: usize) -> i64 {
    let s = String::from_utf8_lossy(input(p, len)).into_owned();
    let items: Vec<String> = lint::check(&s)
        .iter()
        .map(|f: &Finding| {
            format!(
                "{{\"code\":{},\"severity\":{},\"message\":{}}}",
                json_str(f.code()),
                json_str(&format!("{}", f.severity())),
                json_str(&format!("{f}"))
            )
        })
        .collect();
    let j = format!("[{}]", items.join(","));
    output(out, cap, j.as_bytes())
}

/// Allocate `n` bytes for a host (wasm) buffer. Free with [`k8sq_free`].
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn k8sq_alloc(n: usize) -> *mut u8 {
    let mut v: Vec<u8> = Vec::with_capacity(n.max(1));
    let p = v.as_mut_ptr();
    core::mem::forget(v);
    p
}

/// Free a buffer from [`k8sq_alloc`] with the same `n`.
///
/// # Safety
/// See the crate documentation: valid (pointer, length) pairs only.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn k8sq_free(p: *mut u8, n: usize) {
    if !p.is_null() {
        // SAFETY: `p` came from `k8sq_alloc(n)`.
        drop(unsafe { Vec::from_raw_parts(p, 0, n.max(1)) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(unsafe_code)]
    fn call(f: unsafe extern "C" fn(*const u8, usize, *mut u8, usize) -> i64, s: &str) -> Result<String, i64> {
        let mut buf = [0u8; 512];
        // SAFETY: valid buffers.
        let n = unsafe { f(s.as_ptr(), s.len(), buf.as_mut_ptr(), buf.len()) };
        if n < 0 { Err(n) } else { Ok(String::from_utf8(buf[..n as usize].to_vec()).unwrap()) }
    }

    #[test]
    #[allow(unsafe_code)]
    fn c_abi() {
        assert_eq!(call(k8sq_string, "1.5Gi").unwrap(), "1536Mi");
        assert_eq!(call(k8sq_string, "+1").unwrap(), "+1");
        assert_eq!(call(k8sq_canonical, "+1").unwrap(), "1");
        assert_eq!(call(k8sq_string, "1.5.5"), Err(E_FORMAT));
        assert_eq!(call(k8sq_string, "1KB"), Err(E_FORMAT));
        assert_eq!(call(k8sq_string, "1KK"), Err(E_SUFFIX));
        assert_eq!(call(k8sq_string, ".e-10"), Err(E_NUMERIC));
        assert!(call(k8sq_describe, "100m").unwrap().contains("\"milliValue\":\"100\""));
        let mut e = 7;
        // SAFETY: valid buffers throughout.
        assert_eq!(unsafe { k8sq_cmp(b"1Gi".as_ptr(), 3, b"1G".as_ptr(), 2, &mut e) }, 1);
        assert_eq!(e, 0);
        let mut out = [0u8; 32];
        let n = unsafe { k8sq_add(b"250m".as_ptr(), 4, b"1.25".as_ptr(), 4, out.as_mut_ptr(), 32) };
        assert_eq!(&out[..n as usize], b"1500m");
        // a too-small buffer reports the needed length and writes nothing
        let n = unsafe { k8sq_string(b"1.5Gi".as_ptr(), 5, out.as_mut_ptr(), 2) };
        assert_eq!(n, 6);
        assert!(call(k8sq_lint, "1000E").unwrap().contains("round-trip-changes-value"));
    }
}
