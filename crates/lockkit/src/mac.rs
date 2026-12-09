//! HMAC (RFC 2104), PBKDF2 (RFC 8018), RC4, a constant-time comparison and
//! the caller-seeded random generator.

use crate::hash::{Digest, Sha512};
use alloc::vec::Vec;

/// HMAC with hash `D`.
#[derive(Clone)]
pub struct Hmac<D: Digest> {
    inner: D,
    outer: D,
}

impl<D: Digest> Hmac<D> {
    /// Keys a new HMAC; keys longer than a block are hashed first.
    pub fn new(key: &[u8]) -> Self {
        let mut k = [0u8; 128];
        if key.len() > D::BLOCK {
            let mut d = D::new();
            d.update(key);
            d.finish_into(&mut k);
        } else {
            k[..key.len()].copy_from_slice(key);
        }
        let mut ipad = [0u8; 128];
        let mut opad = [0u8; 128];
        for i in 0..D::BLOCK {
            ipad[i] = k[i] ^ 0x36;
            opad[i] = k[i] ^ 0x5c;
        }
        let mut inner = D::new();
        inner.update(&ipad[..D::BLOCK]);
        let mut outer = D::new();
        outer.update(&opad[..D::BLOCK]);
        Hmac { inner, outer }
    }

    /// Feeds message bytes.
    pub fn update(&mut self, data: &[u8]) {
        self.inner.update(data);
    }

    /// Writes the `D::LEN`-byte tag to the start of `out`.
    pub fn finish_into(self, out: &mut [u8]) {
        let mut ih = [0u8; 64];
        self.inner.finish_into(&mut ih);
        let mut o = self.outer;
        o.update(&ih[..D::LEN]);
        o.finish_into(out);
    }

    /// The tag as a vector.
    pub fn finish(self) -> Vec<u8> {
        let mut v = alloc::vec![0u8; D::LEN];
        self.finish_into(&mut v);
        v
    }

    /// One-shot HMAC.
    pub fn mac(key: &[u8], data: &[u8]) -> Vec<u8> {
        let mut h = Self::new(key);
        h.update(data);
        h.finish()
    }
}

/// PBKDF2 with HMAC-`D`, `out.len()` bytes of key material.
pub fn pbkdf2<D: Digest>(password: &[u8], salt: &[u8], iterations: u32, out: &mut [u8]) {
    let keyed = Hmac::<D>::new(password);
    for (i, chunk) in out.chunks_mut(D::LEN).enumerate() {
        let mut h = keyed.clone();
        h.update(salt);
        h.update(&(i as u32 + 1).to_be_bytes());
        let mut u = [0u8; 64];
        h.finish_into(&mut u);
        let mut t = u;
        for _ in 1..iterations {
            let mut h = keyed.clone();
            h.update(&u[..D::LEN]);
            h.finish_into(&mut u);
            for j in 0..D::LEN {
                t[j] ^= u[j];
            }
        }
        chunk.copy_from_slice(&t[..chunk.len()]);
    }
}

/// Equality of two byte strings in time that depends only on their lengths
/// (lengths are not secret here: they come from the file format).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut d = 0u8;
    for (x, y) in a.iter().zip(b) {
        d |= x ^ y;
    }
    core::hint::black_box(d) == 0
}

/// RC4 keystream generator. Broken; here only to open old PDFs (revisions
/// 2 and 3) and old Office files that use it.
#[derive(Clone)]
pub struct Rc4 {
    s: [u8; 256],
    i: u8,
    j: u8,
}

impl Rc4 {
    /// Keys the generator (1 to 256 key bytes; an empty key is treated as one zero byte).
    pub fn new(key: &[u8]) -> Rc4 {
        let key: &[u8] = if key.is_empty() { &[0] } else { key };
        let mut s = [0u8; 256];
        for (i, x) in s.iter_mut().enumerate() {
            *x = i as u8;
        }
        let mut j = 0u8;
        for i in 0..256 {
            j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
            s.swap(i, j as usize);
        }
        Rc4 { s, i: 0, j: 0 }
    }

    /// XORs the keystream into `data` (encrypts and decrypts).
    pub fn apply(&mut self, data: &mut [u8]) {
        for b in data {
            self.i = self.i.wrapping_add(1);
            self.j = self.j.wrapping_add(self.s[self.i as usize]);
            self.s.swap(self.i as usize, self.j as usize);
            let k =
                self.s[(self.s[self.i as usize].wrapping_add(self.s[self.j as usize])) as usize];
            *b ^= k;
        }
    }

    /// One-shot RC4 of `data` with `key`.
    pub fn crypt(key: &[u8], data: &[u8]) -> Vec<u8> {
        let mut v = data.to_vec();
        Rc4::new(key).apply(&mut v);
        v
    }
}

/// Deterministic random bit generator seeded by the caller: HMAC_DRBG with
/// SHA-512 (NIST SP 800-90A §10.1.2), no reseeding. The engine is `no_std`
/// and has no entropy source of its own; a browser passes
/// `crypto.getRandomValues` output, a command line `/dev/urandom` bytes. The
/// same seed gives the same output, which the tests rely on.
#[derive(Clone)]
pub struct Rng {
    k: [u8; 64],
    v: [u8; 64],
}

/// Fewest seed bytes [`Rng::new`] accepts (256 bits).
pub const MIN_SEED: usize = 32;

impl Rng {
    /// A generator from at least [`MIN_SEED`] bytes of entropy; `None` for a
    /// shorter seed.
    pub fn new(seed: &[u8]) -> Option<Rng> {
        if seed.len() < MIN_SEED {
            return None;
        }
        let mut r = Rng {
            k: [0; 64],
            v: [1; 64],
        };
        r.update(seed);
        Some(r)
    }

    fn update(&mut self, data: &[u8]) {
        for round in 0..2u8 {
            let mut h = Hmac::<Sha512>::new(&self.k);
            h.update(&self.v);
            h.update(&[round]);
            h.update(data);
            h.finish_into(&mut self.k);
            let mut h = Hmac::<Sha512>::new(&self.k);
            h.update(&self.v);
            h.finish_into(&mut self.v);
            if data.is_empty() {
                break;
            }
        }
    }

    /// Fills `out` with pseudo-random bytes.
    pub fn fill(&mut self, out: &mut [u8]) {
        for chunk in out.chunks_mut(64) {
            let mut h = Hmac::<Sha512>::new(&self.k);
            h.update(&self.v);
            h.finish_into(&mut self.v);
            chunk.copy_from_slice(&self.v[..chunk.len()]);
        }
        self.update(&[]);
    }

    /// `n` pseudo-random bytes.
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        let mut v = alloc::vec![0u8; n];
        self.fill(&mut v);
        v
    }
}
