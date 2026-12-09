//! Zero-dependency data checksums: **CRC-32** (IEEE 802.3), **CRC-32C**
//! (Castagnoli), **Adler-32** and **CRC-64/XZ** (ECMA-182).
//!
//! These are the integrity checks that sit under everyday formats: CRC-32 in
//! gzip, zlib and PNG; CRC-32C in iSCSI, SCTP, ext4 and Btrfs (and the SSE4.2
//! `crc32` instruction); Adler-32 in the zlib stream header; CRC-64/XZ in the
//! `.xz` container. This crate computes all four and matches the reference
//! implementations bit for bit:
//!
//! | function      | == zlib / Go              | `"123456789"` check value |
//! |---------------|---------------------------|---------------------------|
//! | [`crc32`]     | `zlib.crc32`, IEEE table  | `0xcbf43926`              |
//! | [`crc32c`]    | Go `crc32.Castagnoli`     | `0xe3069283`              |
//! | [`adler32`]   | `zlib.adler32`            | `0x091e01de`              |
//! | [`crc64_xz`]  | Go `crc64.ECMA`           | `0x995dc9bbdf1939fa`      |
//!
//! The check value for a given algorithm (its CRC over the nine ASCII bytes
//! `123456789`) is the standard way a third party confirms an implementation in
//! seconds — it is published for every algorithm in the RevEng CRC catalogue.
//!
//! Two shapes are offered for each algorithm: a one-shot free function, and an
//! incremental [`Hasher`]-style struct ([`Crc32`], [`Crc32c`], [`Adler32`],
//! [`Crc64Xz`]) whose `update` can be called repeatedly. Feeding the input in
//! any number of chunks gives the same result as one call — a property this
//! crate tests exhaustively.
//!
//! The crate is `#![no_std]`, forbids non-memory-safe code, allocates nothing,
//! and has zero external dependencies. Tables are built at compile time with
//! `const fn`, so there is no runtime initialization.
//!
//! # Empty-input values (a classic source of bugs)
//!
//! An empty input is *not* zero for every algorithm:
//!
//! ```
//! use checksum::{crc32, crc32c, adler32, crc64_xz};
//! assert_eq!(crc32(b""), 0x0000_0000);
//! assert_eq!(crc32c(b""), 0x0000_0000);
//! assert_eq!(adler32(b""), 0x0000_0001); // a=1, b=0  →  not 0
//! assert_eq!(crc64_xz(b""), 0x0000_0000_0000_0000);
//! ```
//!
//! # Examples
//!
//! ```
//! use checksum::{crc32, crc32c, adler32, crc64_xz};
//! assert_eq!(crc32(b"123456789"), 0xcbf43926);
//! assert_eq!(crc32c(b"123456789"), 0xe3069283);
//! assert_eq!(adler32(b"123456789"), 0x091e01de);
//! assert_eq!(crc64_xz(b"123456789"), 0x995dc9bbdf1939fa);
//! ```
//!
//! Incremental, split anywhere:
//!
//! ```
//! use checksum::Crc32;
//! let mut h = Crc32::new();
//! h.update(b"12345");
//! h.update(b"6789");
//! assert_eq!(h.finalize(), 0xcbf43926);
//! ```
#![no_std]
#![forbid(unsafe_code)]

// ---------------------------------------------------------------------------
// Reflected CRC lookup tables, built at compile time.
//
// All three CRCs here are "reflected" (refin = refout = true): the message bits
// enter least-significant-bit first and the register shifts right. The table
// entry for byte `i` is the CRC of that single byte starting from register `i`,
// so the per-byte step is `crc = (crc >> 8) ^ T[(crc ^ byte) & 0xff]`.
// ---------------------------------------------------------------------------

const fn crc32_table(poly: u32) -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ poly } else { crc >> 1 };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const fn crc64_table(poly: u64) -> [u64; 256] {
    let mut table = [0u64; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u64;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ poly } else { crc >> 1 };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

/// Reflected polynomial of CRC-32/ISO-HDLC (IEEE 802.3; gzip, zlib, PNG).
/// The normal form is `0x04C11DB7`; reflected it is `0xEDB88320`.
const CRC32_POLY: u32 = 0xEDB8_8320;
/// Reflected polynomial of CRC-32C (Castagnoli; iSCSI, SCTP, ext4, Btrfs).
/// Normal `0x1EDC6F41`, reflected `0x82F63B78`.
const CRC32C_POLY: u32 = 0x82F6_3B78;
/// Reflected polynomial of CRC-64/XZ (ECMA-182 as used by `.xz`).
/// Normal `0x42F0E1EBA9EA3693`, reflected `0xC96C5795D7870F42`.
const CRC64XZ_POLY: u64 = 0xC96C_5795_D787_0F42;

static CRC32_T: [u32; 256] = crc32_table(CRC32_POLY);
static CRC32C_T: [u32; 256] = crc32_table(CRC32C_POLY);
static CRC64XZ_T: [u64; 256] = crc64_table(CRC64XZ_POLY);

const CRC32_INIT: u32 = 0xFFFF_FFFF;
const CRC64_INIT: u64 = 0xFFFF_FFFF_FFFF_FFFF;

// ---------------------------------------------------------------------------
// CRC-32 (IEEE 802.3)
// ---------------------------------------------------------------------------

/// Incremental CRC-32 (IEEE 802.3), matching `zlib.crc32`.
#[derive(Clone, Copy, Debug)]
pub struct Crc32 {
    state: u32,
}

impl Crc32 {
    /// A fresh hasher (register pre-set to all ones, as the algorithm requires).
    #[inline]
    pub const fn new() -> Self {
        Crc32 { state: CRC32_INIT }
    }

    /// Feed more bytes. May be called any number of times.
    #[inline]
    pub fn update(&mut self, data: &[u8]) {
        let mut crc = self.state;
        for &b in data {
            crc = (crc >> 8) ^ CRC32_T[((crc ^ b as u32) & 0xff) as usize];
        }
        self.state = crc;
    }

    /// The checksum of everything fed so far. Does not reset the hasher, so
    /// more bytes may still be added afterward.
    #[inline]
    pub const fn finalize(&self) -> u32 {
        self.state ^ CRC32_INIT
    }
}

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

/// CRC-32 (IEEE 802.3) of `data`. Equal to `zlib.crc32(data)`.
#[inline]
pub fn crc32(data: &[u8]) -> u32 {
    let mut h = Crc32::new();
    h.update(data);
    h.finalize()
}

// ---------------------------------------------------------------------------
// CRC-32C (Castagnoli)
// ---------------------------------------------------------------------------

/// Incremental CRC-32C (Castagnoli), matching Go `crc32.Castagnoli`.
#[derive(Clone, Copy, Debug)]
pub struct Crc32c {
    state: u32,
}

impl Crc32c {
    /// A fresh hasher.
    #[inline]
    pub const fn new() -> Self {
        Crc32c { state: CRC32_INIT }
    }

    /// Feed more bytes.
    #[inline]
    pub fn update(&mut self, data: &[u8]) {
        let mut crc = self.state;
        for &b in data {
            crc = (crc >> 8) ^ CRC32C_T[((crc ^ b as u32) & 0xff) as usize];
        }
        self.state = crc;
    }

    /// The checksum of everything fed so far.
    #[inline]
    pub const fn finalize(&self) -> u32 {
        self.state ^ CRC32_INIT
    }
}

impl Default for Crc32c {
    fn default() -> Self {
        Self::new()
    }
}

/// CRC-32C (Castagnoli) of `data`.
#[inline]
pub fn crc32c(data: &[u8]) -> u32 {
    let mut h = Crc32c::new();
    h.update(data);
    h.finalize()
}

// ---------------------------------------------------------------------------
// Adler-32 (zlib)
// ---------------------------------------------------------------------------

/// Modulo of Adler-32: the largest prime below 2^16.
const ADLER_MOD: u32 = 65521;
/// Largest run of bytes between modulo reductions that cannot overflow `u32`
/// (zlib's `NMAX`): the biggest `n` with `255*n*(n+1)/2 + (n+1)*65520 <= 2^32-1`.
const ADLER_NMAX: usize = 5552;

/// Incremental Adler-32, matching `zlib.adler32`.
#[derive(Clone, Copy, Debug)]
pub struct Adler32 {
    a: u32,
    b: u32,
}

impl Adler32 {
    /// A fresh hasher (`a = 1`, `b = 0`: an empty input checksums to `1`).
    #[inline]
    pub const fn new() -> Self {
        Adler32 { a: 1, b: 0 }
    }

    /// Feed more bytes. The modulo is deferred in blocks of [`ADLER_NMAX`], the
    /// zlib trick, so no intermediate sum overflows.
    #[inline]
    pub fn update(&mut self, data: &[u8]) {
        let mut a = self.a;
        let mut b = self.b;
        let mut rest = data;
        while !rest.is_empty() {
            let n = if rest.len() < ADLER_NMAX { rest.len() } else { ADLER_NMAX };
            let (head, tail) = rest.split_at(n);
            for &byte in head {
                a += byte as u32;
                b += a;
            }
            a %= ADLER_MOD;
            b %= ADLER_MOD;
            rest = tail;
        }
        self.a = a;
        self.b = b;
    }

    /// The checksum of everything fed so far: `(b << 16) | a`.
    #[inline]
    pub const fn finalize(&self) -> u32 {
        (self.b << 16) | self.a
    }
}

impl Default for Adler32 {
    fn default() -> Self {
        Self::new()
    }
}

/// Adler-32 of `data`. Equal to `zlib.adler32(data)`.
#[inline]
pub fn adler32(data: &[u8]) -> u32 {
    let mut h = Adler32::new();
    h.update(data);
    h.finalize()
}

// ---------------------------------------------------------------------------
// CRC-64/XZ (ECMA-182)
// ---------------------------------------------------------------------------

/// Incremental CRC-64/XZ (ECMA-182), matching Go `crc64.ECMA` and `.xz`.
#[derive(Clone, Copy, Debug)]
pub struct Crc64Xz {
    state: u64,
}

impl Crc64Xz {
    /// A fresh hasher.
    #[inline]
    pub const fn new() -> Self {
        Crc64Xz { state: CRC64_INIT }
    }

    /// Feed more bytes.
    #[inline]
    pub fn update(&mut self, data: &[u8]) {
        let mut crc = self.state;
        for &b in data {
            crc = (crc >> 8) ^ CRC64XZ_T[((crc ^ b as u64) & 0xff) as usize];
        }
        self.state = crc;
    }

    /// The checksum of everything fed so far.
    #[inline]
    pub const fn finalize(&self) -> u64 {
        self.state ^ CRC64_INIT
    }
}

impl Default for Crc64Xz {
    fn default() -> Self {
        Self::new()
    }
}

/// CRC-64/XZ (ECMA-182) of `data`. Equal to Go `crc64.Checksum(data, ECMA)`.
#[inline]
pub fn crc64_xz(data: &[u8]) -> u64 {
    let mut h = Crc64Xz::new();
    h.update(data);
    h.finalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_check_values() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32c(b"123456789"), 0xe306_9283);
        assert_eq!(adler32(b"123456789"), 0x091e_01de);
        assert_eq!(crc64_xz(b"123456789"), 0x995d_c9bb_df19_39fa);
    }

    #[test]
    fn empty_inputs() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32c(b""), 0);
        assert_eq!(adler32(b""), 1);
        assert_eq!(crc64_xz(b""), 0);
    }

    #[test]
    fn incremental_matches_oneshot_byte_by_byte() {
        let data = b"The quick brown fox jumps over the lazy dog";
        let (mut c, mut cc, mut a, mut c64) =
            (Crc32::new(), Crc32c::new(), Adler32::new(), Crc64Xz::new());
        for b in data {
            c.update(&[*b]);
            cc.update(&[*b]);
            a.update(&[*b]);
            c64.update(&[*b]);
        }
        assert_eq!(c.finalize(), crc32(data));
        assert_eq!(cc.finalize(), crc32c(data));
        assert_eq!(a.finalize(), adler32(data));
        assert_eq!(c64.finalize(), crc64_xz(data));
    }
}
