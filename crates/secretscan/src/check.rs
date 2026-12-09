//! Checksums and small decoders: CRC-32 (IEEE) with single-edit repair,
//! base62, CRC-24 (OpenPGP), Bech32, base64, entropy and placeholder tests.

use alloc::vec::Vec;

const fn crc32_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}

/// The reflected CRC-32 table (zlib, PNG, Ethernet).
pub const CRC32: [u32; 256] = crc32_table();

/// For each top byte of a table entry, its index. The 256 top bytes of the
/// reflected CRC-32 table are distinct, which makes a zero byte undoable.
const fn crc32_rev() -> [u8; 256] {
    let t = crc32_table();
    let mut r = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        r[(t[i] >> 24) as usize] = i as u8;
        i += 1;
    }
    r
}
const CRC32_REV: [u8; 256] = crc32_rev();

/// CRC-32 (IEEE 802.3, as zlib's `crc32`).
pub fn crc32(b: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &x in b {
        c = (c >> 8) ^ CRC32[((c ^ x as u32) & 0xFF) as usize];
    }
    !c
}

/// Base62 alphabet used by GitHub and npm tokens.
pub const B62: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// `n` in base62, left-padded with `0` to 6 characters.
pub fn base62_6(mut n: u32) -> [u8; 6] {
    let mut o = [b'0'; 6];
    let mut i = 6;
    while n > 0 && i > 0 {
        i -= 1;
        o[i] = B62[(n % 62) as usize];
        n /= 62;
    }
    o
}

fn b62_val(c: u8) -> Option<u64> {
    Some(match c {
        b'0'..=b'9' => c - b'0',
        b'A'..=b'Z' => c - b'A' + 10,
        b'a'..=b'z' => c - b'a' + 36,
        _ => return None,
    } as u64)
}

/// Decode a base62 number (`None` if not base62).
pub fn base62_decode(s: &[u8]) -> Option<u64> {
    let mut n = 0u64;
    for &c in s {
        n = n.checked_mul(62)?.checked_add(b62_val(c)?)?;
    }
    Some(n)
}

/// Result of checking a 30+6 CRC-32 token body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Crc62 {
    /// The checksum matches.
    Ok,
    /// One changed character (in the random part or the checksum) would make
    /// it match: position and the character that fits there.
    OneEdit(usize, u8),
    /// Neither.
    Bad,
}

/// Check a GitHub/npm token body: 30 random base62 characters and the
/// CRC-32 of those 30 bytes in base62 (6 characters, left-padded with `0`).
///
/// When the checksum fails, look for a single substituted character that
/// would make it hold. CRC-32 is linear, so changing byte `k` by `d` changes
/// the CRC by `Z^(29-k)(T[d])` (`T` the table, `Z` the step over a zero
/// byte). Undoing `Z` one byte at a time from the syndrome
/// `crc(body) ^ checksum` finds `d` at every position in 30 steps, instead of
/// trying 30 × 61 strings.
pub fn crc62_check(body: &[u8]) -> Crc62 {
    debug_assert_eq!(body.len(), 36);
    let (data, sum) = body.split_at(30);
    let c = crc32(data);
    let expect = base62_6(c);
    if expect == sum {
        return Crc62::Ok;
    }
    // an edit in the checksum characters
    let diff: Vec<usize> = (0..6).filter(|&i| expect[i] != sum[i]).collect();
    if diff.len() == 1 {
        return Crc62::OneEdit(30 + diff[0], expect[diff[0]]);
    }
    // an edit in the random part: the stored checksum must be a 32-bit value
    let target = match base62_decode(sum) {
        Some(t) if t <= u32::MAX as u64 => t as u32,
        _ => return Crc62::Bad,
    };
    let mut s = c ^ target;
    for k in (0..30).rev() {
        // is s the effect of one byte `d` at position k?
        let d = CRC32_REV[(s >> 24) as usize];
        if d != 0 && CRC32[d as usize] == s {
            let fixed = data[k] ^ d;
            if b62_val(fixed).is_some() {
                return Crc62::OneEdit(k, fixed);
            }
        }
        // undo one zero byte: s = (p >> 8) ^ T[p & 0xFF]
        let i = CRC32_REV[(s >> 24) as usize];
        s = ((s ^ CRC32[i as usize]) << 8) | i as u32;
    }
    Crc62::Bad
}

/// CRC-24 of OpenPGP ASCII armor (RFC 4880 §6.1).
pub fn crc24(b: &[u8]) -> u32 {
    let mut c: u32 = 0x00B7_04CE;
    for &x in b {
        c ^= (x as u32) << 16;
        for _ in 0..8 {
            c <<= 1;
            if c & 0x0100_0000 != 0 {
                c ^= 0x0186_4CFB;
            }
        }
    }
    c & 0x00FF_FFFF
}

const BECH32_CHARS: &[u8; 32] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";

fn bech32_val(c: u8) -> Option<u8> {
    let c = c.to_ascii_lowercase();
    BECH32_CHARS.iter().position(|&x| x == c).map(|p| p as u8)
}

fn polymod(values: impl Iterator<Item = u8>) -> u32 {
    const G: [u32; 5] = [
        0x3b6a_57b2,
        0x2650_8e6d,
        0x1ea1_19fa,
        0x3d42_33dd,
        0x2a14_62b3,
    ];
    let mut chk: u32 = 1;
    for v in values {
        let b = chk >> 25;
        chk = ((chk & 0x01ff_ffff) << 5) ^ v as u32;
        for (i, g) in G.iter().enumerate() {
            if (b >> i) & 1 != 0 {
                chk ^= g;
            }
        }
    }
    chk
}

/// Bech32 (BIP-173) or Bech32m (BIP-350) checksum of `hrp` + `1` + `data`
/// (data includes the 6 checksum characters). `None` if a character is not
/// in the Bech32 alphabet; otherwise whether either checksum holds.
pub fn bech32_ok(hrp: &[u8], data: &[u8]) -> Option<bool> {
    let mut vals = Vec::with_capacity(data.len());
    for &c in data {
        vals.push(bech32_val(c)?);
    }
    let hl = hrp.iter().map(|c| c.to_ascii_lowercase());
    let e = hl
        .clone()
        .map(|c| c >> 5)
        .chain(core::iter::once(0))
        .chain(hl.map(|c| c & 31))
        .chain(vals.iter().copied());
    let p = polymod(e);
    Some(p == 1 || p == 0x2bc8_30a3)
}

/// The 5-bit values of Bech32 data characters converted to bytes, with the
/// padding bits required to be zero.
pub fn bech32_bytes(data: &[u8]) -> Option<Vec<u8>> {
    let mut acc: u32 = 0;
    let mut bits = 0;
    let mut out = Vec::new();
    for &c in data {
        acc = (acc << 5) | bech32_val(c)? as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    if bits >= 5 || (acc & ((1 << bits) - 1)) != 0 {
        return None;
    }
    Some(out)
}

fn b64_val(c: u8) -> Option<u8> {
    Some(match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' | b'-' => 62,
        b'/' | b'_' => 63,
        _ => return None,
    })
}

/// Strict base64 (standard or URL-safe alphabet, padding optional): the
/// unused low bits of the last character must be zero, as every encoder
/// writes them. `None` on any other character.
pub fn b64_decode(s: &[u8]) -> Option<Vec<u8>> {
    let mut n = s.len();
    while n > 0 && s[n - 1] == b'=' {
        n -= 1;
    }
    if s.len() - n > 2 || (s.len() != n && s.len() % 4 != 0) {
        return None;
    }
    let s = &s[..n];
    if s.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0;
    for &c in s {
        acc = (acc << 6) | b64_val(c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    if acc & ((1 << bits) - 1) != 0 {
        return None;
    }
    Some(out)
}

/// Shannon entropy in bits per byte.
pub fn entropy(b: &[u8]) -> f32 {
    if b.is_empty() {
        return 0.0;
    }
    let mut h = [0u32; 256];
    for &x in b {
        h[x as usize] += 1;
    }
    let n = b.len() as f32;
    let mut e = 0.0f32;
    for &c in h.iter() {
        if c > 0 {
            let p = c as f32 / n;
            e -= p * log2(p);
        }
    }
    e
}

/// log2 for 0 < x <= 1 without std (frexp + a short series; plenty for a
/// threshold test).
fn log2(x: f32) -> f32 {
    let bits = x.to_bits();
    let exp = ((bits >> 23) & 0xFF) as i32 - 127;
    let m = f32::from_bits((bits & 0x007F_FFFF) | 0x3F80_0000); // [1, 2)
    // ln(m) via atanh series: ln(m) = 2 atanh((m-1)/(m+1))
    let y = (m - 1.0) / (m + 1.0);
    let y2 = y * y;
    let ln =
        2.0 * y * (1.0 + y2 / 3.0 + y2 * y2 / 5.0 + y2 * y2 * y2 / 7.0 + y2 * y2 * y2 * y2 / 9.0);
    exp as f32 + ln * core::f32::consts::LOG2_E
}

fn contains_ci(h: &[u8], n: &[u8]) -> bool {
    h.len() >= n.len() && h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

/// Why `v` looks like a placeholder or a documented example, if it does:
/// mostly one repeated character (`xxxx`, `0000`, `****`), a long run of
/// consecutive characters (`1234567890abcdef`), template words (`your…key`,
/// `placeholder`, `redacted`, `example`, `dummy`, `insert`), or brackets.
pub fn placeholder(v: &[u8]) -> Option<&'static str> {
    if v.is_empty() {
        return Some("빈 값");
    }
    let mut h = [0u32; 256];
    for &x in v {
        h[x.to_ascii_lowercase() as usize] += 1;
    }
    let top = *h.iter().max().unwrap_or(&0) as usize;
    if v.len() >= 4 && top * 10 >= v.len() * 6 {
        return Some("같은 글자가 대부분인 자리표시자");
    }
    let mut run = 1;
    let mut best = 1;
    for w in v.windows(2) {
        let a = w[0].to_ascii_lowercase();
        let b = w[1].to_ascii_lowercase();
        if b == a.wrapping_add(1) || (a == b'9' && b == b'a') || (a == b'9' && b == b'0') {
            run += 1;
            best = best.max(run);
        } else {
            run = 1;
        }
    }
    if best >= 8 {
        return Some("연속된 글자(1234…, abcd…)로 만든 예시");
    }
    // the whole value is a word that stands for a password in docs, or a
    // published default (RabbitMQ guest, Java keystore changeit, ...)
    const WHOLE: [&[u8]; 24] = [
        b"password",
        b"passwd",
        b"pass",
        b"pwd",
        b"passw0rd",
        b"p@ssw0rd",
        b"p@ssword",
        b"secret",
        b"changeme",
        b"change_me",
        b"change-me",
        b"changeit",
        b"mypassword",
        b"my_password",
        b"my-password",
        b"mysecret",
        b"my_secret",
        b"yourpassword",
        b"foobar",
        b"foo",
        b"bar",
        b"guest",
        b"admin",
        b"root",
    ];
    if WHOLE.iter().any(|w| v.eq_ignore_ascii_case(w)) {
        return Some("문서 예시용 낱말이나 널리 알려진 기본값 비밀번호");
    }
    const WORDS: [&[u8]; 14] = [
        b"example",
        b"placeholder",
        b"redacted",
        b"dummy",
        b"your_",
        b"your-",
        b"yourkey",
        b"yourtoken",
        b"yourapi",
        b"yoursecret",
        b"insert",
        b"replace_me",
        b"replaceme",
        b"changeme_",
    ];
    for w in WORDS {
        if contains_ci(v, w) {
            return Some("예시·자리표시 낱말이 들어 있음");
        }
    }
    if matches!(v[0], b'<' | b'{' | b'[')
        || v.starts_with(b"${")
        || v.starts_with(b"$(")
        || v.starts_with(b"%(")
    {
        return Some("괄호로 감싼 자리표시자");
    }
    if v.iter().all(|&c| {
        matches!(
            c,
            b'*' | b'x' | b'X' | b'.' | b'#' | b'-' | b'_' | b'?' | b'0'
        )
    }) {
        return Some("가려진 값");
    }
    None
}

/// ASCII letters or digits.
#[inline]
pub fn is_alnum(c: u8) -> bool {
    c.is_ascii_alphanumeric()
}
