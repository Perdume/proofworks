//! Zero-dependency data checksums: **CRC-32** (IEEE 802.3), **CRC-32C**
//! (Castagnoli), **Adler-32**, and four **CRC-64**s: CRC-64/XZ (ECMA-182),
//! CRC-64/NVME, CRC-64/REDIS (Jones) and CRC-64/GO-ISO.
//!
//! These are the integrity checks that sit under everyday formats: CRC-32 in
//! gzip, zlib and PNG; CRC-32C in iSCSI, SCTP, ext4 and Btrfs (and the SSE4.2
//! `crc32` instruction); Adler-32 in the zlib stream header; CRC-64/XZ in the
//! `.xz` container and Go's `crc64.ECMA`; CRC-64/NVME in NVMe end-to-end data
//! protection; CRC-64/REDIS in Redis RDB files; CRC-64/GO-ISO in Go's
//! `crc64.ISO`. This crate computes all of them and matches the reference
//! implementations bit for bit:
//!
//! | function          | == zlib / Go / spec                 | `"123456789"` check value |
//! |-------------------|-------------------------------------|---------------------------|
//! | [`crc32`]         | `zlib.crc32`, IEEE table            | `0xcbf43926`              |
//! | [`crc32c`]        | Go `crc32.Castagnoli`               | `0xe3069283`              |
//! | [`adler32`]       | `zlib.adler32`                      | `0x091e01de`              |
//! | [`crc64_xz`]      | Go `crc64.ECMA`                     | `0x995dc9bbdf1939fa`      |
//! | [`crc64_nvme`]    | NVMe (Rocksoft polynomial)          | `0xae8b14860a799888`      |
//! | [`crc64_redis`]   | Redis `crc64` (Jones polynomial)    | `0xe9c6d914c4b8d9ca`      |
//! | [`crc64_go_iso`]  | Go `crc64.ISO`                      | `0xb90956c775a41001`      |
//!
//! The check value for a given algorithm (its CRC over the nine ASCII bytes
//! `123456789`) is the standard way a third party confirms an implementation in
//! seconds — it is published for every algorithm in the RevEng CRC catalogue.
//!
//! Two shapes are offered for each algorithm: a one-shot free function, and an
//! incremental [`Hasher`]-style struct ([`Crc32`], [`Crc32c`], [`Adler32`],
//! [`Crc64Xz`], [`Crc64Nvme`], [`Crc64Redis`], [`Crc64GoIso`]) whose `update`
//! can be called repeatedly. Feeding the input in any number of chunks gives
//! the same result as one call — a property this crate tests exhaustively.
//!
//! The checksums are `#![no_std]`, forbid non-memory-safe code, allocate
//! nothing, and have zero external dependencies. Tables are built at compile
//! time with `const fn`, so there is no runtime initialization. With the
//! default `std` feature, the `hd` module measures the Hamming distance of
//! any CRC polynomial (up to 64 bits) by data length, and knows the measured
//! profiles of the four CRC-64s (research/checksum-hd).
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

// ---------------------------------------------------------------------------
// More reflected CRC-64s: NVMe, Redis (Jones), Go ISO
// ---------------------------------------------------------------------------

/// Bit-reverses a 64-bit word (normal-form polynomial -> reflected form).
const fn reflect64(x: u64) -> u64 {
    let mut r = 0u64;
    let mut i = 0;
    while i < 64 {
        if x & (1u64 << i) != 0 {
            r |= 1u64 << (63 - i);
        }
        i += 1;
    }
    r
}

/// Normal-form polynomial of CRC-64/NVME (NVMe end-to-end protection, the
/// "Rocksoft" polynomial; Linux `crc64_rocksoft`).
pub const CRC64_NVME_POLY: u64 = 0xAD93_D235_94C9_3659;
/// Normal-form polynomial of CRC-64/REDIS (Jones; Redis RDB and cluster).
pub const CRC64_REDIS_POLY: u64 = 0xAD93_D235_94C9_35A9;
/// Normal-form polynomial of CRC-64/GO-ISO (ISO 3309, Go `crc64.ISO`).
pub const CRC64_GO_ISO_POLY: u64 = 0x0000_0000_0000_001B;
/// Normal-form polynomial of CRC-64/XZ (ECMA-182, Go `crc64.ECMA`).
pub const CRC64_XZ_POLY: u64 = 0x42F0_E1EB_A9EA_3693;

static CRC64NVME_T: [u64; 256] = crc64_table(reflect64(CRC64_NVME_POLY));
static CRC64REDIS_T: [u64; 256] = crc64_table(reflect64(CRC64_REDIS_POLY));
static CRC64GOISO_T: [u64; 256] = crc64_table(reflect64(CRC64_GO_ISO_POLY));

macro_rules! reflected_crc64 {
    ($(#[$doc:meta])* $name:ident, $func:ident, $table:ident, $init:expr, $xorout:expr, $fdoc:literal) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug)]
        pub struct $name {
            state: u64,
        }

        impl $name {
            /// A fresh hasher.
            #[inline]
            pub const fn new() -> Self {
                $name { state: $init }
            }

            /// Feed more bytes. May be called any number of times.
            #[inline]
            pub fn update(&mut self, data: &[u8]) {
                let mut crc = self.state;
                for &b in data {
                    crc = (crc >> 8) ^ $table[((crc ^ b as u64) & 0xff) as usize];
                }
                self.state = crc;
            }

            /// The checksum of everything fed so far.
            #[inline]
            pub const fn finalize(&self) -> u64 {
                self.state ^ $xorout
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        #[doc = $fdoc]
        #[inline]
        pub fn $func(data: &[u8]) -> u64 {
            let mut h = $name::new();
            h.update(data);
            h.finalize()
        }
    };
}

reflected_crc64!(
    /// Incremental CRC-64/NVME: polynomial `0xAD93D23594C93659` reflected,
    /// init and xorout all ones (RevEng check `0xae8b14860a799888`).
    Crc64Nvme, crc64_nvme, CRC64NVME_T, CRC64_INIT, CRC64_INIT,
    "CRC-64/NVME of `data` (NVMe end-to-end data protection, Linux `crc64_rocksoft`)."
);
reflected_crc64!(
    /// Incremental CRC-64/REDIS (Jones polynomial `0xAD93D23594C935A9`
    /// reflected, init 0, xorout 0; RevEng check `0xe9c6d914c4b8d9ca`).
    Crc64Redis, crc64_redis, CRC64REDIS_T, 0, 0,
    "CRC-64/REDIS of `data`, the checksum of Redis RDB files and `CLUSTER` slots."
);
reflected_crc64!(
    /// Incremental CRC-64/GO-ISO (polynomial `0x1B` reflected, init and xorout
    /// all ones; RevEng check `0xb90956c775a41001`), Go `crc64.ISO`.
    Crc64GoIso, crc64_go_iso, CRC64GOISO_T, CRC64_INIT, CRC64_INIT,
    "CRC-64/GO-ISO of `data`. Equal to Go `crc64.Checksum(data, crc64.MakeTable(crc64.ISO))`."
);

/// `x^e1 + x^e2 + ...` reduced modulo the CRC generator `x^width + poly`
/// (`poly` in normal, MSB-first form without the `x^width` term).
///
/// A zero result means the exponent list is a multiple of the generator: an
/// error pattern that flips exactly those bit positions of a codeword is not
/// detected. This is how the witnesses behind a Hamming-distance table are
/// checked; see [`hd`] (with the `std` feature) for the search that finds them.
///
/// ```
/// // CRC-32 (IEEE): 1 + x^41678 + x^91639 is a multiple of the generator, so
/// // a 3-bit error is undetected once the codeword is 91,640 bits long.
/// assert_eq!(checksum::poly_mod_exps(0x04C1_1DB7, 32, &[0, 41678, 91639]), 0);
/// assert_ne!(checksum::poly_mod_exps(0x04C1_1DB7, 32, &[0, 41678, 91638]), 0);
/// ```
pub fn poly_mod_exps(poly: u64, width: u32, exps: &[u64]) -> u64 {
    let mut r = 0u64;
    for &e in exps {
        r ^= xpow_mod(poly, width, e);
    }
    r
}

/// Multiply by x modulo `x^width + poly`.
#[inline]
const fn mulx_mod(s: u64, poly: u64, width: u32, mask: u64) -> u64 {
    let top = s >> (width - 1) & 1;
    let s = (s << 1) & mask;
    if top != 0 { s ^ (poly & mask) } else { s }
}

const fn width_mask(width: u32) -> u64 {
    if width >= 64 { u64::MAX } else { (1u64 << width) - 1 }
}

/// `a * b mod (x^width + poly)`, both reduced.
const fn mulmod(a: u64, b: u64, poly: u64, width: u32) -> u64 {
    let mask = width_mask(width);
    let (mut r, mut a, mut b) = (0u64, a, b);
    while b != 0 {
        if b & 1 == 1 {
            r ^= a;
        }
        a = mulx_mod(a, poly, width, mask);
        b >>= 1;
    }
    r
}

/// `x^e mod (x^width + poly)` by square-and-multiply (64 steps at most).
pub const fn xpow_mod(poly: u64, width: u32, e: u64) -> u64 {
    assert!(width >= 1 && width <= 64);
    let mask = width_mask(width);
    let mut r = 1u64 & mask;
    if width == 1 {
        // generator x + 1 (poly = 1): x = 1
        r = 1;
    }
    let mut base = mulx_mod(1, poly, width, mask);
    let mut e = e;
    while e != 0 {
        if e & 1 == 1 {
            r = mulmod(r, base, poly, width);
        }
        base = mulmod(base, base, poly, width);
        e >>= 1;
    }
    r
}

#[cfg(feature = "std")]
extern crate std;

#[cfg(feature = "std")]
pub mod hd;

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
    fn catalogue_check_values_crc64() {
        assert_eq!(crc64_nvme(b"123456789"), 0xae8b_1486_0a79_9888);
        assert_eq!(crc64_redis(b"123456789"), 0xe9c6_d914_c4b8_d9ca);
        assert_eq!(crc64_go_iso(b"123456789"), 0xb909_56c7_75a4_1001);
        assert_eq!(reflect64(CRC64_XZ_POLY), CRC64XZ_POLY);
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
