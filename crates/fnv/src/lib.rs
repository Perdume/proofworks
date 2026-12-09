#![no_std]
#![forbid(unsafe_code)]
//! FNV-1 and FNV-1a hashes in 32, 64 and 128 bits, zero dependencies.
//!
//! Byte-for-byte compatible with Go's [`hash/fnv`] (`New32`/`New32a`,
//! `New64`/`New64a`, `New128`/`New128a`): same offset bases, same primes,
//! same FNV-1 vs FNV-1a ordering, and the 128-bit [`Fnv128::finish_bytes`]
//! matches Go's `Sum(nil)` (16 bytes, big-endian).
//!
//! The crate is `#![no_std]`, allocation-free and `#![forbid(unsafe_code)]`.
//! All arithmetic wraps (mod 2^bits), as FNV requires. The 64-bit hashers also
//! implement [`core::hash::Hasher`], and [`FnvBuildHasher`] lets a `HashMap`
//! use FNV-1a directly.
//!
//! [`hash/fnv`]: https://pkg.go.dev/hash/fnv
//!
//! ```
//! assert_eq!(fnv::fnv1a_32(b"a"), 0xe40c292c);
//! assert_eq!(fnv::fnv1_64(b"foobar"), 0x340d8765a4dda9c2);
//! assert_eq!(fnv::fnv1a_128(b""), 0x6c62272e07bb014262b821756295c58d);
//! ```

/// 32-bit FNV offset basis.
pub const OFFSET32: u32 = 0x811c_9dc5;
/// 32-bit FNV prime.
pub const PRIME32: u32 = 0x0100_0193;
/// 64-bit FNV offset basis.
pub const OFFSET64: u64 = 0xcbf2_9ce4_8422_2325;
/// 64-bit FNV prime.
pub const PRIME64: u64 = 0x0000_0100_0000_01b3;
/// 128-bit FNV offset basis.
pub const OFFSET128: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
/// 128-bit FNV prime (2^88 + 2^8 + 0x3b).
pub const PRIME128: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

macro_rules! fnv_hasher {
    ($name:ident, $int:ty, $offset:expr, $prime:expr, fnv1) => {
        #[doc = concat!("Incremental FNV-1 (", stringify!($int), ").")]
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub struct $name {
            hash: $int,
        }
        impl $name {
            /// A fresh hasher seeded with the FNV offset basis.
            pub const fn new() -> Self {
                Self { hash: $offset }
            }
            /// Fold `data` into the running hash.
            pub fn write(&mut self, data: &[u8]) {
                let mut h = self.hash;
                for &b in data {
                    h = h.wrapping_mul($prime);
                    h ^= b as $int;
                }
                self.hash = h;
            }
            /// The current hash value.
            pub const fn finish(&self) -> $int {
                self.hash
            }
        }
        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
    };
    ($name:ident, $int:ty, $offset:expr, $prime:expr, fnv1a) => {
        #[doc = concat!("Incremental FNV-1a (", stringify!($int), ").")]
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub struct $name {
            hash: $int,
        }
        impl $name {
            /// A fresh hasher seeded with the FNV offset basis.
            pub const fn new() -> Self {
                Self { hash: $offset }
            }
            /// Fold `data` into the running hash.
            pub fn write(&mut self, data: &[u8]) {
                let mut h = self.hash;
                for &b in data {
                    h ^= b as $int;
                    h = h.wrapping_mul($prime);
                }
                self.hash = h;
            }
            /// The current hash value.
            pub const fn finish(&self) -> $int {
                self.hash
            }
        }
        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
    };
}

fnv_hasher!(Fnv32, u32, OFFSET32, PRIME32, fnv1);
fnv_hasher!(Fnv32a, u32, OFFSET32, PRIME32, fnv1a);
fnv_hasher!(Fnv64, u64, OFFSET64, PRIME64, fnv1);
fnv_hasher!(Fnv64a, u64, OFFSET64, PRIME64, fnv1a);
fnv_hasher!(Fnv128, u128, OFFSET128, PRIME128, fnv1);
fnv_hasher!(Fnv128a, u128, OFFSET128, PRIME128, fnv1a);

impl Fnv128 {
    /// The hash as 16 big-endian bytes, matching Go's `New128().Sum(nil)`.
    pub const fn finish_bytes(&self) -> [u8; 16] {
        self.hash.to_be_bytes()
    }
}
impl Fnv128a {
    /// The hash as 16 big-endian bytes, matching Go's `New128a().Sum(nil)`.
    pub const fn finish_bytes(&self) -> [u8; 16] {
        self.hash.to_be_bytes()
    }
}

/// One-shot FNV-1 (32-bit).
pub fn fnv1_32(data: &[u8]) -> u32 {
    let mut h = Fnv32::new();
    h.write(data);
    h.finish()
}
/// One-shot FNV-1a (32-bit).
pub fn fnv1a_32(data: &[u8]) -> u32 {
    let mut h = Fnv32a::new();
    h.write(data);
    h.finish()
}
/// One-shot FNV-1 (64-bit).
pub fn fnv1_64(data: &[u8]) -> u64 {
    let mut h = Fnv64::new();
    h.write(data);
    h.finish()
}
/// One-shot FNV-1a (64-bit).
pub fn fnv1a_64(data: &[u8]) -> u64 {
    let mut h = Fnv64a::new();
    h.write(data);
    h.finish()
}
/// One-shot FNV-1 (128-bit).
pub fn fnv1_128(data: &[u8]) -> u128 {
    let mut h = Fnv128::new();
    h.write(data);
    h.finish()
}
/// One-shot FNV-1a (128-bit).
pub fn fnv1a_128(data: &[u8]) -> u128 {
    let mut h = Fnv128a::new();
    h.write(data);
    h.finish()
}

// ----------------------------------------------------------------------------
// core::hash integration (so `std::collections::HashMap` can use FNV).
// ----------------------------------------------------------------------------

impl core::hash::Hasher for Fnv64a {
    fn finish(&self) -> u64 {
        self.hash
    }
    fn write(&mut self, bytes: &[u8]) {
        Fnv64a::write(self, bytes);
    }
}
impl core::hash::Hasher for Fnv64 {
    fn finish(&self) -> u64 {
        self.hash
    }
    fn write(&mut self, bytes: &[u8]) {
        Fnv64::write(self, bytes);
    }
}
impl core::hash::Hasher for Fnv32a {
    fn finish(&self) -> u64 {
        self.hash as u64
    }
    fn write(&mut self, bytes: &[u8]) {
        Fnv32a::write(self, bytes);
    }
}
impl core::hash::Hasher for Fnv32 {
    fn finish(&self) -> u64 {
        self.hash as u64
    }
    fn write(&mut self, bytes: &[u8]) {
        Fnv32::write(self, bytes);
    }
}

/// A [`core::hash::BuildHasher`] that produces FNV-1a (64-bit) hashers — a
/// drop-in for `HashMap<K, V, FnvBuildHasher>`.
#[derive(Clone, Copy, Default, Debug)]
pub struct FnvBuildHasher;

impl core::hash::BuildHasher for FnvBuildHasher {
    type Hasher = Fnv64a;
    fn build_hasher(&self) -> Fnv64a {
        Fnv64a::new()
    }
}
