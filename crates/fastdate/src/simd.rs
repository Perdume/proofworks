//! SIMD kernels: the only module allowed to use `unsafe` (pointer loads/stores and
//! calls into `#[target_feature]` functions).
//!
//! The AVX2 RFC 3339 kernel formats 4 timestamps per step in 64-bit lanes with
//! `vpmuludq` (32x32->64) multiply-shift divisions. [`model`] is the same arithmetic in
//! scalar code. Correctness (run by `fastdate simd-proof` in `make verify`):
//! * the day/second split `days = ((u >> 7) * M1) >> 41` equals `u / 86400` for every
//!   `u >> 7` of the range (2,465,386,875 values, exhaustive);
//! * every other constant is exhaustive over its reachable inputs (`check_constants`);
//! * the vector kernel equals the scalar formatter for every day of 0000..=9999 at
//!   00:00:00 and 23:59:59, and for every second of the day on several dates.
#![allow(unsafe_code)]

use crate::rfc3339::{MAX_SECS, MIN_SECS};

/// floor(u / 86400) = floor(floor(u / 128) / 675) = ((u >> 7) * M1) >> 41.
pub const M1: u64 = 3_257_812_231;
/// days since 0000-01-01 + Z_SHIFT = days since -0400-03-01 (keeps Jan/Feb of year 0 positive).
pub const Z_SHIFT: u64 = 146_037;

/// The kernel's arithmetic, one value at a time. Returns (year, month, day, h, m, s).
#[inline(always)]
pub const fn model(secs: i64) -> (u64, u64, u64, u64, u64, u64) {
    let u = secs.wrapping_sub(MIN_SECS) as u64;
    let days = ((u >> 7) * M1) >> 41;
    let sod = u - days * 86_400;
    let h = (sod * 37_283) >> 27;
    let r = sod - h * 3600;
    let mi = (r * 2185) >> 17;
    let s = r - mi * 60;
    let n1 = 4 * (days + Z_SHIFT) + 3;
    let c = (n1 * 15_051_803) >> 41;
    let nc = (n1 - c * 146_097) >> 2;
    let n2 = (nc << 2) | 3;
    let p2 = n2 * 2_939_745;
    let zy = p2 >> 32;
    let ny = ((p2 & 0xFFFF_FFFF) * 1461) >> 34;
    let y = c * 100 + zy;
    let n3 = ny * 2141 + 197_913;
    let m = n3 >> 16;
    let d = (((n3 & 0xFFFF) * 31_345) >> 26) + 1;
    let j = (ny >= 306) as u64;
    (y + j - 400, m - 12 * j, d, h, mi, s)
}

/// Every multiply-shift constant of [`model`] on all of its reachable inputs, except
/// the day split (see [`check_day_split`]). Returns the number of failures.
pub fn check_constants() -> u64 {
    let mut bad = 0u64;
    for sod in 0..86_400u64 {
        let h = (sod * 37_283) >> 27;
        let r = sod - h * 3600;
        bad += (h != sod / 3600) as u64 + ((r * 2185) >> 17 != r / 60) as u64;
    }
    let days_max = ((MAX_SECS - MIN_SECS) / 86_400) as u64;
    for days in 0..=days_max {
        let n1 = 4 * (days + Z_SHIFT) + 3;
        bad += ((n1 * 15_051_803) >> 41 != n1 / 146_097) as u64;
    }
    for nc in 0..=36_524u64 {
        let low = (((nc << 2) | 3) * 2_939_745) & 0xFFFF_FFFF;
        bad += ((low * 1461) >> 34 != low / 11_758_980) as u64;
    }
    for ny in 0..366u64 {
        let x = (ny * 2141 + 197_913) & 0xFFFF;
        bad += ((x * 31_345) >> 26 != x / 2141) as u64;
    }
    for y in 0..10_000u64 {
        bad += ((y * 5243) >> 19 != y / 100) as u64;
    }
    for x in 0..100u64 {
        bad += ((x * 6554) >> 16 != x / 10) as u64;
    }
    bad
}

/// `((v * M1) >> 41) == v / 675` for every `v <= (MAX_SECS - MIN_SECS) >> 7`, split
/// over `threads`. Returns (values checked, failures).
#[cfg(feature = "std")]
pub fn check_day_split(threads: u64) -> (u64, u64) {
    let vmax = ((MAX_SECS - MIN_SECS) as u64) >> 7;
    let per = (vmax + 1).div_ceil(threads);
    std::thread::scope(|sc| {
        let hs: std::vec::Vec<_> = (0..threads)
            .map(|t| {
                sc.spawn(move || {
                    let (lo, hi) = (t * per, ((t + 1) * per).min(vmax + 1));
                    let mut bad = 0u64;
                    // walk q = v / 675 incrementally instead of dividing
                    let (mut q, mut rem) = (lo / 675, lo % 675);
                    for v in lo..hi {
                        bad += (((v * M1) >> 41) != q) as u64;
                        rem += 1;
                        if rem == 675 {
                            rem = 0;
                            q += 1;
                        }
                    }
                    (hi.saturating_sub(lo), bad)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    })
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use super::{M1, Z_SHIFT};
    use crate::rfc3339::{MAX_SECS, MIN_SECS};
    use core::arch::x86_64::*;

    /// Two ASCII digits per 16-bit field (every field < 100).
    #[inline(always)]
    fn ascii2(x: __m256i) -> __m256i {
        // SAFETY of the intrinsics: callers run with AVX2 enabled.
        unsafe {
            let tens = _mm256_mulhi_epu16(x, _mm256_set1_epi16(6554));
            let ones = _mm256_sub_epi16(x, _mm256_mullo_epi16(tens, _mm256_set1_epi16(10)));
            _mm256_or_si256(_mm256_or_si256(tens, _mm256_slli_epi16::<8>(ones)), _mm256_set1_epi16(0x3030))
        }
    }

    const Z: i8 = -128; // pshufb: write zero
    /// "YYYYMM00DDHHMMSS" -> "YYYY-MM-DDTHH:MM"
    const SH_HEAD: [i8; 16] = [0, 1, 2, 3, Z, 4, 5, Z, 8, 9, Z, 10, 11, Z, 12, 13];
    const TPL_HEAD: [u8; 16] = *b"\0\0\0\0-\0\0-\0\0T\0\0:\0\0";
    /// "YYYYMM00DDHHMMSS" -> "-MM-DDTHH:MM:SSZ" (bytes 4..20 of the output)
    const SH_TAIL: [i8; 16] = [Z, 4, 5, Z, 8, 9, Z, 10, 11, Z, 12, 13, Z, 14, 15, Z];
    const TPL_TAIL: [u8; 16] = *b"-\0\0-\0\0T\0\0:\0\0:\0\0Z";

    /// Formats `src[0..4]` into `dst[0..80]`. Returns false (writing nothing) if a
    /// value is out of range.
    ///
    /// # Safety
    /// AVX2 must be available, `src` readable for 4 i64 and `dst` writable for 80 bytes.
    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn block4(src: *const i64, dst: *mut u8) -> bool {
        let set = |v: u64| _mm256_set1_epi64x(v as i64);
        // SAFETY: caller guarantees 32 readable bytes at src.
        let s = unsafe { _mm256_loadu_si256(src as *const __m256i) };
        let below = _mm256_cmpgt_epi64(_mm256_set1_epi64x(MIN_SECS), s);
        let above = _mm256_cmpgt_epi64(s, _mm256_set1_epi64x(MAX_SECS));
        let out = _mm256_or_si256(below, above);
        if _mm256_testz_si256(out, out) == 0 {
            return false;
        }
        let u = _mm256_sub_epi64(s, _mm256_set1_epi64x(MIN_SECS));
        let days = _mm256_srli_epi64::<41>(_mm256_mul_epu32(_mm256_srli_epi64::<7>(u), set(M1)));
        let sod = _mm256_sub_epi64(u, _mm256_mul_epu32(days, set(86_400)));
        let h = _mm256_srli_epi64::<27>(_mm256_mul_epu32(sod, set(37_283)));
        let r = _mm256_sub_epi64(sod, _mm256_mul_epu32(h, set(3600)));
        let mi = _mm256_srli_epi64::<17>(_mm256_mul_epu32(r, set(2185)));
        let sec = _mm256_sub_epi64(r, _mm256_mul_epu32(mi, set(60)));
        let n1 = _mm256_add_epi64(_mm256_slli_epi64::<2>(_mm256_add_epi64(days, set(Z_SHIFT))), set(3));
        let c = _mm256_srli_epi64::<41>(_mm256_mul_epu32(n1, set(15_051_803)));
        let nc = _mm256_srli_epi64::<2>(_mm256_sub_epi64(n1, _mm256_mul_epu32(c, set(146_097))));
        let n2 = _mm256_or_si256(_mm256_slli_epi64::<2>(nc), set(3));
        let p2 = _mm256_mul_epu32(n2, set(2_939_745));
        let zy = _mm256_srli_epi64::<32>(p2);
        let ny = _mm256_srli_epi64::<34>(_mm256_mul_epu32(p2, set(1461))); // low 32 bits of p2
        let y = _mm256_add_epi64(_mm256_mul_epu32(c, set(100)), zy);
        let n3 = _mm256_add_epi64(_mm256_mul_epu32(ny, set(2141)), set(197_913));
        let m = _mm256_srli_epi64::<16>(n3);
        let d = _mm256_add_epi64(_mm256_srli_epi64::<26>(_mm256_mul_epu32(_mm256_and_si256(n3, set(0xFFFF)), set(31_345))), set(1));
        let j = _mm256_cmpgt_epi64(ny, set(305)); // all ones where ny >= 306
        let y = _mm256_sub_epi64(_mm256_sub_epi64(y, j), set(400));
        let m = _mm256_sub_epi64(m, _mm256_and_si256(j, set(12)));
        let yh = _mm256_srli_epi64::<19>(_mm256_mul_epu32(y, set(5243)));
        let yl = _mm256_sub_epi64(y, _mm256_mul_epu32(yh, set(100)));
        // 16-bit fields: [yh, yl, m, 0] and [d, h, mi, sec]
        let p0 = _mm256_or_si256(_mm256_or_si256(yh, _mm256_slli_epi64::<16>(yl)), _mm256_slli_epi64::<32>(m));
        let p1 = _mm256_or_si256(_mm256_or_si256(d, _mm256_slli_epi64::<16>(h)), _mm256_or_si256(_mm256_slli_epi64::<32>(mi), _mm256_slli_epi64::<48>(sec)));
        let (a0, a1) = (ascii2(p0), ascii2(p1));
        // per 128-bit lane: [a0 lane k | a1 lane k] = "YYYYMM00DDHHMMSS" of one timestamp
        let even = _mm256_unpacklo_epi64(a0, a1); // ts0 | ts2
        let odd = _mm256_unpackhi_epi64(a0, a1); // ts1 | ts3
        // SAFETY: the tables are 16 bytes.
        let (sh_h, tp_h, sh_t, tp_t) = unsafe {
            let l = |p: *const u8| _mm256_broadcastsi128_si256(_mm_loadu_si128(p as *const __m128i));
            (l(SH_HEAD.as_ptr() as *const u8), l(TPL_HEAD.as_ptr()), l(SH_TAIL.as_ptr() as *const u8), l(TPL_TAIL.as_ptr()))
        };
        let he = _mm256_or_si256(_mm256_shuffle_epi8(even, sh_h), tp_h);
        let te = _mm256_or_si256(_mm256_shuffle_epi8(even, sh_t), tp_t);
        let ho = _mm256_or_si256(_mm256_shuffle_epi8(odd, sh_h), tp_h);
        let to = _mm256_or_si256(_mm256_shuffle_epi8(odd, sh_t), tp_t);
        // SAFETY: caller guarantees 80 writable bytes at dst; stores are unaligned.
        unsafe {
            let st = |off: usize, v: __m128i| _mm_storeu_si128(dst.add(off) as *mut __m128i, v);
            st(0, _mm256_castsi256_si128(he));
            st(4, _mm256_castsi256_si128(te));
            st(20, _mm256_castsi256_si128(ho));
            st(24, _mm256_castsi256_si128(to));
            st(40, _mm256_extracti128_si256::<1>(he));
            st(44, _mm256_extracti128_si256::<1>(te));
            st(60, _mm256_extracti128_si256::<1>(ho));
            st(64, _mm256_extracti128_si256::<1>(to));
        }
        true
    }
}

#[cfg(target_arch = "x86_64")]
mod avx512 {
    use super::{M1, Z_SHIFT};
    use crate::rfc3339::{MAX_SECS, MIN_SECS};
    use core::arch::x86_64::*;

    /// Source byte (within a timestamp's 16-byte "YYYYMM00DDHHMMSS" block) of each of
    /// the 20 output bytes; -1 marks a separator.
    const SRC: [i8; 20] = [0, 1, 2, 3, -1, 4, 5, -1, 8, 9, -1, 10, 11, -1, 12, 13, -1, 14, 15, -1];
    const SEP: &[u8; 20] = b"\0\0\0\0-\0\0-\0\0T\0\0:\0\0:\0\0Z";

    /// vpermt2b indices, zero-masks and separator bytes for output bytes
    /// [64k, 64k + 64) of an 8-timestamp block. Even timestamps sit in the first
    /// source register (one per 128-bit lane), odd ones in the second.
    const fn tables(k: usize) -> ([u8; 64], u64, [u8; 64]) {
        let mut idx = [0u8; 64];
        let mut mask = 0u64;
        let mut sep = [0u8; 64];
        let mut i = 0;
        while i < 64 {
            let o = 64 * k + i;
            if o < 160 {
                let (t, b) = (o / 20, o % 20);
                if SRC[b] >= 0 {
                    idx[i] = ((t & 1) * 64 + (t / 2) * 16 + SRC[b] as usize) as u8;
                    mask |= 1 << i;
                } else {
                    sep[i] = SEP[b];
                }
            }
            i += 1;
        }
        (idx, mask, sep)
    }
    const T0: ([u8; 64], u64, [u8; 64]) = tables(0);
    const T1: ([u8; 64], u64, [u8; 64]) = tables(1);
    const T2: ([u8; 64], u64, [u8; 64]) = tables(2);

    #[inline(always)]
    fn ascii2(x: __m512i) -> __m512i {
        // SAFETY of the intrinsics: callers run with AVX-512 F/BW/VBMI enabled.
        unsafe {
            let tens = _mm512_mulhi_epu16(x, _mm512_set1_epi16(6554));
            let ones = _mm512_sub_epi16(x, _mm512_mullo_epi16(tens, _mm512_set1_epi16(10)));
            _mm512_or_si512(_mm512_or_si512(tens, _mm512_slli_epi16::<8>(ones)), _mm512_set1_epi16(0x3030))
        }
    }

    /// Formats `src[0..8]` into `dst[0..160]`. Returns false (writing nothing) if a
    /// value is out of range.
    ///
    /// # Safety
    /// AVX-512 F, BW and VBMI must be available, `src` readable for 8 i64 and `dst`
    /// writable for 160 bytes.
    #[target_feature(enable = "avx512f,avx512bw,avx512vbmi")]
    pub(super) unsafe fn block8(src: *const i64, dst: *mut u8) -> bool {
        let set = |v: u64| _mm512_set1_epi64(v as i64);
        // SAFETY: caller guarantees 64 readable bytes at src.
        let s = unsafe { _mm512_loadu_si512(src as *const __m512i) };
        let bad = _mm512_cmpgt_epi64_mask(_mm512_set1_epi64(MIN_SECS), s) | _mm512_cmpgt_epi64_mask(s, _mm512_set1_epi64(MAX_SECS));
        if bad != 0 {
            return false;
        }
        let u = _mm512_sub_epi64(s, _mm512_set1_epi64(MIN_SECS));
        let days = _mm512_srli_epi64::<41>(_mm512_mul_epu32(_mm512_srli_epi64::<7>(u), set(M1)));
        let sod = _mm512_sub_epi64(u, _mm512_mul_epu32(days, set(86_400)));
        let h = _mm512_srli_epi64::<27>(_mm512_mul_epu32(sod, set(37_283)));
        let r = _mm512_sub_epi64(sod, _mm512_mul_epu32(h, set(3600)));
        let mi = _mm512_srli_epi64::<17>(_mm512_mul_epu32(r, set(2185)));
        let sec = _mm512_sub_epi64(r, _mm512_mul_epu32(mi, set(60)));
        let n1 = _mm512_add_epi64(_mm512_slli_epi64::<2>(_mm512_add_epi64(days, set(Z_SHIFT))), set(3));
        let c = _mm512_srli_epi64::<41>(_mm512_mul_epu32(n1, set(15_051_803)));
        let nc = _mm512_srli_epi64::<2>(_mm512_sub_epi64(n1, _mm512_mul_epu32(c, set(146_097))));
        let n2 = _mm512_or_si512(_mm512_slli_epi64::<2>(nc), set(3));
        let p2 = _mm512_mul_epu32(n2, set(2_939_745));
        let zy = _mm512_srli_epi64::<32>(p2);
        let ny = _mm512_srli_epi64::<34>(_mm512_mul_epu32(p2, set(1461)));
        let y = _mm512_add_epi64(_mm512_mul_epu32(c, set(100)), zy);
        let n3 = _mm512_add_epi64(_mm512_mul_epu32(ny, set(2141)), set(197_913));
        let m = _mm512_srli_epi64::<16>(n3);
        let d = _mm512_add_epi64(_mm512_srli_epi64::<26>(_mm512_mul_epu32(_mm512_and_si512(n3, set(0xFFFF)), set(31_345))), set(1));
        let j = _mm512_cmpgt_epu64_mask(ny, set(305)); // ny >= 306: Jan/Feb of the next year
        let y = _mm512_mask_add_epi64(y, j, y, set(1));
        let y = _mm512_sub_epi64(y, set(400));
        let m = _mm512_mask_sub_epi64(m, j, m, set(12));
        let yh = _mm512_srli_epi64::<19>(_mm512_mul_epu32(y, set(5243)));
        let yl = _mm512_sub_epi64(y, _mm512_mul_epu32(yh, set(100)));
        let p0 = _mm512_or_si512(_mm512_or_si512(yh, _mm512_slli_epi64::<16>(yl)), _mm512_slli_epi64::<32>(m));
        let p1 = _mm512_or_si512(_mm512_or_si512(d, _mm512_slli_epi64::<16>(h)), _mm512_or_si512(_mm512_slli_epi64::<32>(mi), _mm512_slli_epi64::<48>(sec)));
        let (a0, a1) = (ascii2(p0), ascii2(p1));
        let even = _mm512_unpacklo_epi64(a0, a1); // ts 0, 2, 4, 6
        let odd = _mm512_unpackhi_epi64(a0, a1); // ts 1, 3, 5, 7
        // SAFETY: the tables are 64 bytes; dst has 160 writable bytes.
        unsafe {
            let ld = |p: &[u8; 64]| _mm512_loadu_si512(p.as_ptr() as *const __m512i);
            let chunk = |t: &([u8; 64], u64, [u8; 64])| _mm512_or_si512(_mm512_maskz_permutex2var_epi8(t.1, even, ld(&t.0), odd), ld(&t.2));
            _mm512_storeu_si512(dst as *mut __m512i, chunk(&T0));
            _mm512_storeu_si512(dst.add(64) as *mut __m512i, chunk(&T1));
            _mm256_storeu_si256(dst.add(128) as *mut __m256i, _mm512_castsi512_si256(chunk(&T2)));
        }
        true
    }
}

/// Kernel levels: 0 scalar, 1 AVX2, 2 AVX-512 (F, BW, VBMI).
#[cfg(all(target_arch = "x86_64", feature = "std"))]
fn level() -> u8 {
    use core::sync::atomic::{AtomicU8, Ordering};
    static STATE: AtomicU8 = AtomicU8::new(u8::MAX);
    let s = STATE.load(Ordering::Relaxed);
    if s != u8::MAX {
        return s;
    }
    let mut l = 0;
    if std::is_x86_feature_detected!("avx2") {
        l = 1;
    }
    if std::is_x86_feature_detected!("avx512f") && std::is_x86_feature_detected!("avx512bw") && std::is_x86_feature_detected!("avx512vbmi") {
        l = 2;
    }
    // FASTDATE_SIMD=avx2|scalar caps the level (benchmarks and tests of each kernel)
    if let Ok(v) = std::env::var("FASTDATE_SIMD") {
        l = l.min(match v.as_str() {
            "scalar" => 0,
            "avx2" => 1,
            _ => 2,
        });
    }
    STATE.store(l, Ordering::Relaxed);
    l
}

#[cfg(all(target_arch = "x86_64", not(feature = "std")))]
fn level() -> u8 {
    if cfg!(all(target_feature = "avx512f", target_feature = "avx512bw", target_feature = "avx512vbmi")) {
        2
    } else if cfg!(target_feature = "avx2") {
        1
    } else {
        0
    }
}

/// Formats leading blocks with the best vector kernel; returns how many values were
/// written (stops before the first block with an out-of-range value).
pub(crate) fn format_rfc3339_utc(secs: &[i64], out: &mut [u8]) -> usize {
    let n = secs.len().min(out.len() / 20);
    let mut i = 0;
    #[cfg(target_arch = "x86_64")]
    {
        let l = level();
        if l >= 2 {
            while i + 8 <= n {
                // SAFETY: AVX-512 F/BW/VBMI detected; i + 8 <= secs.len(), 20 * (i + 8) <= out.len().
                if !unsafe { avx512::block8(secs.as_ptr().add(i), out.as_mut_ptr().add(20 * i)) } {
                    return i;
                }
                i += 8;
            }
        }
        if l >= 1 {
            while i + 4 <= n {
                // SAFETY: AVX2 detected; i + 4 <= secs.len(), 20 * (i + 4) <= out.len().
                if !unsafe { avx2::block4(secs.as_ptr().add(i), out.as_mut_ptr().add(20 * i)) } {
                    return i;
                }
                i += 4;
            }
        }
    }
    let _ = (secs, out, n);
    i
}

pub(crate) fn available() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        level() > 0
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

pub(crate) fn kernel_name() -> &'static str {
    #[cfg(target_arch = "x86_64")]
    {
        match level() {
            2 => "batch::format_rfc3339_utc (AVX-512, 8 lanes)",
            1 => "batch::format_rfc3339_utc (AVX2, 4 lanes)",
            _ => "batch::format_rfc3339_utc (scalar)",
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        "batch::format_rfc3339_utc (scalar)"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_exhaustive() {
        assert_eq!(check_constants(), 0);
    }

    #[test]
    fn model_matches_scalar_on_samples() {
        let mut x = 7u64;
        for _ in 0..200_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let s = MIN_SECS + (x % (MAX_SECS - MIN_SECS + 1) as u64) as i64;
            let (y, m, d, h, mi, sec) = model(s);
            let (date, hh, mm, ss) = crate::Timestamp::from_secs(s).to_civil();
            assert_eq!((y as i64, m as u8, d as u8, h as u8, mi as u8, sec as u8), (date.year(), date.month(), date.day(), hh, mm, ss));
        }
    }
}
