//! C ABI and WebAssembly exports for [`hangulkit`].
//!
//! The core crate is `#![forbid(unsafe_code)]`, and exporting a symbol needs
//! `#[unsafe(no_mangle)]`, so the exports live here. Unsafe code is limited to turning
//! caller-provided (pointer, length) pairs into slices.
//!
//! Strings go in as UTF-8 (pointer, length) pairs and come back in the caller's (out, cap)
//! buffer. The return value is the full result length; if it is larger than `cap`, nothing
//! usable was written and the caller retries with a bigger buffer. A negative return value
//! is an error: `-(code << 32 | message_length)`, with es-hangul's error message written to
//! (out, cap) when it fits. `include/hangulkit.h` lists the codes; `js/hangulkit.mjs` wraps
//! all of this for JavaScript with es-hangul's function names.
#![no_std]
#![deny(unsafe_code)]

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use hangulkit::{BatchimKind, Error, ErrorKind, Josa};

#[cfg(all(target_arch = "wasm32", not(test)))]
mod wasm_rt {
    //! Allocator and panic handler for the freestanding wasm build.
    #![allow(unsafe_code)]
    use core::alloc::{GlobalAlloc, Layout};

    struct WasmAlloc;
    const PAGE: usize = 65536;

    // Free list per power-of-two size class on top of memory.grow. Single-threaded wasm only.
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
                    let prev = core::arch::wasm32::memory_grow(0, size / PAGE);
                    if prev == usize::MAX {
                        return core::ptr::null_mut();
                    }
                    return (prev * PAGE) as *mut u8;
                }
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

/// Error codes (the high half of a negative return value).
pub const E_INVALID_JAMO: i64 = 1;
/// The source of `binaryAssembleCharacters` is not one character.
pub const E_INVALID_SOURCE: i64 = 2;
/// The next character of `binaryAssembleCharacters` is not one jamo.
pub const E_INVALID_NEXT: i64 = 3;
/// `assemble` of nothing.
pub const E_EMPTY_INPUT: i64 = 4;
/// A number outside the function's range.
pub const E_OUT_OF_RANGE: i64 = 5;
/// Not a number, or not a positive integer where one is needed.
pub const E_INVALID_NUMBER: i64 = 6;
/// A number JavaScript writes with an exponent.
pub const E_UNSUPPORTED: i64 = 7;
/// Not one of es-hangul's fourteen josa pairs.
pub const E_UNKNOWN_JOSA: i64 = 8;
/// An input string is not UTF-8.
pub const E_UTF8: i64 = 9;
/// No answer (`hk_hangul_to_number` of text that is not number words, `hk_gongmun_*` above 10^20 - 1).
pub const E_NONE: i64 = 10;

#[allow(unsafe_code)]
fn input<'a>(p: *const u8, len: usize) -> &'a [u8] {
    if p.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: the caller guarantees `p` points to `len` readable bytes.
    unsafe { core::slice::from_raw_parts(p, len) }
}

#[allow(unsafe_code)]
fn write(out: *mut u8, cap: usize, bytes: &[u8]) {
    if bytes.len() <= cap && !out.is_null() {
        // SAFETY: the caller guarantees `out` points to `cap` writable bytes.
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()) };
    }
}

fn text<'a>(p: *const u8, len: usize) -> Result<&'a str, (i64, String)> {
    core::str::from_utf8(input(p, len)).map_err(|_| (E_UTF8, String::from("input is not UTF-8")))
}

fn code(e: &Error) -> i64 {
    match e.kind() {
        ErrorKind::InvalidJamo => E_INVALID_JAMO,
        ErrorKind::InvalidSource => E_INVALID_SOURCE,
        ErrorKind::InvalidNext => E_INVALID_NEXT,
        ErrorKind::EmptyInput => E_EMPTY_INPUT,
        ErrorKind::OutOfRange => E_OUT_OF_RANGE,
        ErrorKind::InvalidNumber => E_INVALID_NUMBER,
        ErrorKind::Unsupported => E_UNSUPPORTED,
        ErrorKind::UnknownJosa => E_UNKNOWN_JOSA,
        _ => E_NONE,
    }
}

fn err(e: Error) -> (i64, String) {
    (code(&e), e.message().to_string())
}

/// Write the result (or the error message) and encode the return value.
fn finish(r: Result<String, (i64, String)>, out: *mut u8, cap: usize) -> i64 {
    match r {
        Ok(s) => {
            write(out, cap, s.as_bytes());
            s.len() as i64
        }
        Err((c, m)) => {
            write(out, cap, m.as_bytes());
            -((c << 32) | (m.len() as i64 & 0xFFFF_FFFF))
        }
    }
}

fn boolean(r: Result<bool, (i64, String)>) -> i32 {
    match r {
        Ok(b) => b as i32,
        Err((c, _)) => -(c as i32),
    }
}

fn josa_pair(p: *const u8, len: usize) -> Result<Josa, (i64, String)> {
    text(p, len)?.parse::<Josa>().map_err(err)
}

macro_rules! str_fn {
    ($(#[$m:meta])* $name:ident, |$s:ident| $body:expr) => {
        $(#[$m])*
        ///
        /// # Safety
        /// `p` points to `len` readable bytes and `out` to `cap` writable bytes (either may be
        /// null when its length is 0).
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(p: *const u8, len: usize, out: *mut u8, cap: usize) -> i64 {
            let r = text(p, len).and_then(|$s| $body);
            finish(r, out, cap)
        }
    };
}

str_fn!(
    /// `disassemble`: `값` → `ㄱㅏㅂㅅ`.
    hk_disassemble, |s| Ok(hangulkit::disassemble(s)));
str_fn!(
    /// `assemble` of one string: `ㄱㅏㅂㅅ` → `값`.
    hk_assemble, |s| hangulkit::assemble_str(s).map_err(err));
str_fn!(
    /// `getJungseong`: `사과` → `ㅏㅘ`.
    hk_get_jungseong, |s| Ok(hangulkit::get_jungseong(s)));
str_fn!(
    /// `getJongseong`: `값싼 옷` → `ㅄㄴ ㅅ`.
    hk_get_jongseong, |s| Ok(hangulkit::get_jongseong(s)));
str_fn!(
    /// `removeLastCharacter`: `값` → `갑`.
    hk_remove_last_character, |s| Ok(hangulkit::remove_last_character(s)));
str_fn!(
    /// `amountToHangul`: `113560` → `일십일만삼천오백육십`.
    hk_amount_to_hangul, |s| hangulkit::amount_to_hangul(s).map_err(err));
str_fn!(
    /// `romanize`: `백마` → `baengma`.
    hk_romanize, |s| hangulkit::romanize(s).map_err(err));
str_fn!(
    /// `convertQwertyToHangul`: `dkssud` → `안녕`.
    hk_convert_qwerty_to_hangul, |s| Ok(hangulkit::convert_qwerty_to_hangul(s)));
str_fn!(
    /// `convertQwertyToAlphabet`: `abc` → `ㅁㅠㅊ`.
    hk_convert_qwerty_to_alphabet, |s| Ok(hangulkit::convert_qwerty_to_alphabet(s)));
str_fn!(
    /// `convertHangulToQwerty`: `안녕` → `dkssud`.
    hk_convert_hangul_to_qwerty, |s| Ok(hangulkit::convert_hangul_to_qwerty(s)));
str_fn!(
    /// Korean number words back to a decimal integer: `일억이천만` → `120000000`.
    hk_hangul_to_number, |s| hangulkit::hangul_to_number(s)
        .map(|n| n.to_string())
        .ok_or_else(|| (E_NONE, String::from("not Korean number words"))));
str_fn!(
    /// Official-document amount words for a decimal integer: `1100` → `일천일백`.
    hk_gongmun_words, |s| gongmun(s, hangulkit::gongmun_words));
str_fn!(
    /// Official-document amount: `113560` → `금113,560원(금일십일만삼천오백육십원)`.
    hk_gongmun_amount, |s| gongmun(s, hangulkit::gongmun_amount));

fn gongmun(s: &str, f: fn(u128) -> Option<String>) -> Result<String, (i64, String)> {
    let digits: String = s.chars().filter(|c| *c != ',').collect();
    let n: u128 = digits.trim().parse().map_err(|_| (E_INVALID_NUMBER, String::from("not a whole amount")))?;
    f(n).ok_or_else(|| (E_NONE, String::from("amount above 10^20 - 1")))
}

/// `getChoseong`: `띄어 쓰기` → `ㄸㅇ ㅆㄱ`; `keep_non_hangul` != 0 keeps other text (in NFD).
///
/// # Safety
/// As for [`hk_disassemble`].
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hk_get_choseong(
    p: *const u8,
    len: usize,
    keep_non_hangul: i32,
    out: *mut u8,
    cap: usize,
) -> i64 {
    finish(text(p, len).map(|s| hangulkit::get_choseong(s, keep_non_hangul != 0)), out, cap)
}

/// `standardizePronunciation`: `굳이` → `구지`; `hard_conversion` != 0 applies 된소리되기.
///
/// # Safety
/// As for [`hk_disassemble`].
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hk_standardize_pronunciation(
    p: *const u8,
    len: usize,
    hard_conversion: i32,
    out: *mut u8,
    cap: usize,
) -> i64 {
    finish(
        text(p, len).and_then(|s| hangulkit::standardize_pronunciation(s, hard_conversion != 0).map_err(err)),
        out,
        cap,
    )
}

/// `josa`: `word` with the right form of `pair` (`이/가`, `을/를`, ...): `사과` + `이/가` → `사과가`.
///
/// # Safety
/// As for [`hk_disassemble`], for both inputs.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hk_josa(
    word: *const u8,
    word_len: usize,
    pair: *const u8,
    pair_len: usize,
    out: *mut u8,
    cap: usize,
) -> i64 {
    let r = text(word, word_len).and_then(|w| Ok(hangulkit::josa(w, josa_pair(pair, pair_len)?)));
    finish(r, out, cap)
}

/// `josa.pick`: only the form of `pair` that follows `word`.
///
/// # Safety
/// As for [`hk_disassemble`], for both inputs.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hk_josa_pick(
    word: *const u8,
    word_len: usize,
    pair: *const u8,
    pair_len: usize,
    out: *mut u8,
    cap: usize,
) -> i64 {
    let r = text(word, word_len).and_then(|w| Ok(String::from(hangulkit::josa_pick(w, josa_pair(pair, pair_len)?))));
    finish(r, out, cap)
}

/// `combineCharacter`: one syllable from an initial, a medial and a final (`""` for none).
///
/// # Safety
/// As for [`hk_disassemble`], for all three inputs.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hk_combine_character(
    cho: *const u8,
    cho_len: usize,
    jung: *const u8,
    jung_len: usize,
    jong: *const u8,
    jong_len: usize,
    out: *mut u8,
    cap: usize,
) -> i64 {
    let r = (|| {
        let (c, v, t) = (text(cho, cho_len)?, text(jung, jung_len)?, text(jong, jong_len)?);
        hangulkit::combine_character(c, v, t).map(String::from).map_err(err)
    })();
    finish(r, out, cap)
}

macro_rules! num_fn {
    ($(#[$m:meta])* $name:ident, |$x:ident, $flag:ident| $body:expr) => {
        $(#[$m])*
        ///
        /// # Safety
        /// `out` points to `cap` writable bytes (or is null when `cap` is 0).
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name($x: f64, $flag: i32, out: *mut u8, cap: usize) -> i64 {
            let r: Result<String, Error> = $body;
            finish(r.map_err(err), out, cap)
        }
    };
}

num_fn!(
    /// `numberToHangul`: `12345` → `일만이천삼백사십오`; `spacing` != 0 → `일만 이천삼백사십오`.
    hk_number_to_hangul, |x, spacing| hangulkit::number_to_hangul(x, spacing != 0));
num_fn!(
    /// `numberToHangulMixed`: `12345678` → `1,234만5,678`.
    hk_number_to_hangul_mixed, |x, spacing| hangulkit::number_to_hangul_mixed(x, spacing != 0));
num_fn!(
    /// `susa`: `21` → `스물하나`; `classifier` != 0 → `스물한`.
    hk_susa, |x, classifier| hangulkit::susa(x, classifier != 0));
num_fn!(
    /// `days`: `10` → `열흘` (the flag is ignored).
    hk_days, |x, _unused| hangulkit::days(x));
num_fn!(
    /// `seosusa`: `2` → `둘째` (the flag is ignored).
    hk_seosusa, |x, _unused| hangulkit::seosusa(x));

macro_rules! pred_fn {
    ($(#[$m:meta])* $name:ident, $f:path) => {
        $(#[$m])*
        ///
        /// # Safety
        /// `p` points to `len` readable bytes (or is null when `len` is 0).
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(p: *const u8, len: usize) -> i32 {
            boolean(text(p, len).map(|s| $f(s)))
        }
    };
}

pred_fn!(
    /// `isHangulCharacter`: 1 if the text is one complete syllable (`가`), else 0.
    hk_is_hangul_character, hangulkit::is_hangul_character);
pred_fn!(
    /// `isHangulAlphabet`: 1 if the text is one compatibility jamo (`ㄱ`, `ㅏ`), else 0.
    hk_is_hangul_alphabet, hangulkit::is_hangul_alphabet);
pred_fn!(
    /// `isHangul`: 1 if the text is all syllables and jamo, else 0.
    hk_is_hangul, hangulkit::is_hangul);
pred_fn!(
    /// `canBeChoseong`: 1 if the text can be an initial (`ㄱ`), else 0.
    hk_can_be_choseong, hangulkit::can_be_choseong);
pred_fn!(
    /// `canBeJungseong`: 1 if the text can be a medial (`ㅘ` or `ㅗㅏ`), else 0.
    hk_can_be_jungseong, hangulkit::can_be_jungseong);
pred_fn!(
    /// `canBeJongseong`: 1 if the text can be a final (`ㄳ` or `ㄱㅅ`), else 0.
    hk_can_be_jongseong, hangulkit::can_be_jongseong);

/// `combineVowels`: `ㅗ` + `ㅏ` → `ㅘ`; vowels that do not combine are concatenated.
///
/// # Safety
/// As for [`hk_disassemble`], for both inputs.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hk_combine_vowels(
    a: *const u8,
    a_len: usize,
    b: *const u8,
    b_len: usize,
    out: *mut u8,
    cap: usize,
) -> i64 {
    finish(text(a, a_len).and_then(|x| Ok(hangulkit::combine_vowels(x, text(b, b_len)?))), out, cap)
}

/// `binaryAssemble`: one jamo appended to text, combining with its last syllable: `합닏` + `ㅏ` → `합니다`.
///
/// # Safety
/// As for [`hk_disassemble`], for both inputs.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hk_binary_assemble(
    source: *const u8,
    source_len: usize,
    next: *const u8,
    next_len: usize,
    out: *mut u8,
    cap: usize,
) -> i64 {
    let r = text(source, source_len).and_then(|s| hangulkit::binary_assemble(s, text(next, next_len)?).map_err(err));
    finish(r, out, cap)
}

/// `hasBatchim`: 1 if the last character has a final (`only`: 0 any, 1 one jamo, 2 two jamo),
/// else 0; negative on bad input.
///
/// # Safety
/// `p` points to `len` readable bytes (or is null when `len` is 0).
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hk_has_batchim(p: *const u8, len: usize, only: i32) -> i32 {
    let kind = match only {
        1 => BatchimKind::Single,
        2 => BatchimKind::Double,
        _ => BatchimKind::Any,
    };
    boolean(text(p, len).map(|s| hangulkit::has_batchim(s, kind)))
}

/// `chosungIncludes`: 1 if the initials of `text` contain `query` (`ㄱㅅ` in `검색`), else 0.
///
/// # Safety
/// As for [`hk_has_batchim`], for both inputs.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hk_choseong_includes(t: *const u8, t_len: usize, q: *const u8, q_len: usize) -> i32 {
    boolean(text(t, t_len).and_then(|a| Ok(hangulkit::choseong_includes(a, text(q, q_len)?))))
}

/// `hangulIncludes`: 1 if `text` contains `query` jamo by jamo (`사ㄱ` in `사과`), else 0.
///
/// # Safety
/// As for [`hk_has_batchim`], for both inputs.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hk_hangul_includes(t: *const u8, t_len: usize, q: *const u8, q_len: usize) -> i32 {
    boolean(text(t, t_len).and_then(|a| Ok(hangulkit::hangul_includes(a, text(q, q_len)?))))
}

/// Allocate `n` bytes for a host (wasm) buffer. Free with [`hk_free`].
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hk_alloc(n: usize) -> *mut u8 {
    let mut v: Vec<u8> = Vec::with_capacity(n.max(1));
    let p = v.as_mut_ptr();
    core::mem::forget(v);
    p
}

/// Free a buffer from [`hk_alloc`] with the same `n`.
///
/// # Safety
/// `p` came from `hk_alloc(n)` and is freed once.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hk_free(p: *mut u8, n: usize) {
    if !p.is_null() {
        // SAFETY: `p` came from `hk_alloc(n)`.
        drop(unsafe { Vec::from_raw_parts(p, 0, n.max(1)) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(unsafe_code)]
    fn call(
        f: unsafe extern "C" fn(*const u8, usize, *mut u8, usize) -> i64,
        s: &str,
    ) -> Result<String, (i64, String)> {
        let mut buf = [0u8; 256];
        // SAFETY: valid buffers.
        let r = unsafe { f(s.as_ptr(), s.len(), buf.as_mut_ptr(), buf.len()) };
        if r >= 0 {
            Ok(String::from_utf8(buf[..r as usize].to_vec()).unwrap())
        } else {
            let v = -r;
            let (c, n) = (v >> 32, (v & 0xFFFF_FFFF) as usize);
            Err((c, String::from_utf8(buf[..n].to_vec()).unwrap()))
        }
    }

    #[test]
    #[allow(unsafe_code)]
    fn c_abi() {
        assert_eq!(call(hk_disassemble, "값").unwrap(), "ㄱㅏㅂㅅ");
        assert_eq!(call(hk_assemble, "ㄱㅏㅂㅅ").unwrap(), "값");
        assert_eq!(
            call(hk_assemble, "").unwrap_err(),
            (E_EMPTY_INPUT, String::from("Reduce of empty array with no initial value"))
        );
        assert_eq!(call(hk_gongmun_amount, "113,560").unwrap(), "금113,560원(금일십일만삼천오백육십원)");
        assert_eq!(call(hk_hangul_to_number, "일억이천만").unwrap(), "120000000");
        assert_eq!(call(hk_romanize, "신라").unwrap(), "silla");
        let mut buf = [0u8; 64];
        let (w, j) = ("사과", "이/가");
        // SAFETY: valid buffers.
        let n = unsafe { hk_josa(w.as_ptr(), w.len(), j.as_ptr(), j.len(), buf.as_mut_ptr(), buf.len()) };
        assert_eq!(core::str::from_utf8(&buf[..n as usize]).unwrap(), "사과가");
        // SAFETY: valid buffers.
        let n = unsafe { hk_number_to_hangul(12345.0, 1, buf.as_mut_ptr(), buf.len()) };
        assert_eq!(core::str::from_utf8(&buf[..n as usize]).unwrap(), "일만 이천삼백사십오");
        // SAFETY: valid buffers; too small a buffer reports the length needed.
        let n = unsafe { hk_number_to_hangul(12345.0, 1, buf.as_mut_ptr(), 3) };
        assert_eq!(n, "일만 이천삼백사십오".len() as i64);
        // SAFETY: valid buffers.
        let r = unsafe { hk_days(31.0, 0, buf.as_mut_ptr(), buf.len()) };
        assert_eq!(-r >> 32, E_OUT_OF_RANGE);
        let (t, q) = ("프론트엔드", "ㅍㄹㅌ");
        // SAFETY: valid buffers.
        assert_eq!(unsafe { hk_choseong_includes(t.as_ptr(), t.len(), q.as_ptr(), q.len()) }, 1);
        let bad = [0xFFu8, 0xFE];
        // SAFETY: valid buffers.
        let r = unsafe { hk_disassemble(bad.as_ptr(), bad.len(), buf.as_mut_ptr(), buf.len()) };
        assert_eq!(-r >> 32, E_UTF8);
    }
}
