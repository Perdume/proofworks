//! AES-128/192/256 (FIPS-197) with ECB, CBC and the WinZip little-endian CTR
//! mode. Table-driven (one forward and one inverse 32-bit table, rotated);
//! not constant time, which the callers here do not need: the keys protect
//! files at rest, not a network service an attacker can time.

use alloc::vec::Vec;

const fn xtime(x: u8) -> u8 {
    (x << 1) ^ if x & 0x80 != 0 { 0x1b } else { 0 }
}

const fn gmul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    while b != 0 {
        if b & 1 != 0 {
            p ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    p
}

const fn make_sbox() -> [u8; 256] {
    let mut s = [0u8; 256];
    let (mut p, mut q) = (1u8, 1u8);
    loop {
        // p * 3 and q / 3 walk the multiplicative group in step.
        p = p ^ (p << 1) ^ if p & 0x80 != 0 { 0x1b } else { 0 };
        q ^= q << 1;
        q ^= q << 2;
        q ^= q << 4;
        if q & 0x80 != 0 {
            q ^= 0x09;
        }
        let x = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4);
        s[p as usize] = x ^ 0x63;
        if p == 1 {
            break;
        }
    }
    s[0] = 0x63;
    s
}

const fn invert(s: &[u8; 256]) -> [u8; 256] {
    let mut inv = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        inv[s[i] as usize] = i as u8;
        i += 1;
    }
    inv
}

const SBOX: [u8; 256] = make_sbox();
const INV_SBOX: [u8; 256] = invert(&SBOX);

const fn make_te() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let s = SBOX[i];
        t[i] = (gmul(s, 2) as u32) << 24 | (s as u32) << 16 | (s as u32) << 8 | gmul(s, 3) as u32;
        i += 1;
    }
    t
}

const fn make_td() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let s = INV_SBOX[i];
        t[i] = (gmul(s, 14) as u32) << 24
            | (gmul(s, 9) as u32) << 16
            | (gmul(s, 13) as u32) << 8
            | gmul(s, 11) as u32;
        i += 1;
    }
    t
}

const TE: [u32; 256] = make_te();
const TD: [u32; 256] = make_td();

/// An expanded AES key (128, 192 or 256 bits).
#[derive(Clone)]
pub struct Aes {
    enc: Vec<u32>,
    dec: Vec<u32>,
    rounds: usize,
}

fn sub_word(w: u32) -> u32 {
    (SBOX[(w >> 24) as usize] as u32) << 24
        | (SBOX[(w >> 16 & 0xff) as usize] as u32) << 16
        | (SBOX[(w >> 8 & 0xff) as usize] as u32) << 8
        | SBOX[(w & 0xff) as usize] as u32
}

fn inv_mix(w: u32) -> u32 {
    // InvMixColumns of a round-key word: Td(SBOX[b]) undoes the S-box.
    TD[SBOX[(w >> 24) as usize] as usize]
        ^ TD[SBOX[(w >> 16 & 0xff) as usize] as usize].rotate_right(8)
        ^ TD[SBOX[(w >> 8 & 0xff) as usize] as usize].rotate_right(16)
        ^ TD[SBOX[(w & 0xff) as usize] as usize].rotate_right(24)
}

impl Aes {
    /// Expands a 16-, 24- or 32-byte key; `None` for any other length.
    pub fn new(key: &[u8]) -> Option<Aes> {
        let nk = match key.len() {
            16 | 24 | 32 => key.len() / 4,
            _ => return None,
        };
        let rounds = nk + 6;
        let total = 4 * (rounds + 1);
        let mut w = Vec::with_capacity(total);
        for c in key.chunks(4) {
            w.push(u32::from_be_bytes([c[0], c[1], c[2], c[3]]));
        }
        let mut rcon = 1u8;
        for i in nk..total {
            let mut t = w[i - 1];
            if i % nk == 0 {
                t = sub_word(t.rotate_left(8)) ^ (rcon as u32) << 24;
                rcon = xtime(rcon);
            } else if nk > 6 && i % nk == 4 {
                t = sub_word(t);
            }
            w.push(w[i - nk] ^ t);
        }
        // Equivalent inverse cipher: round keys in reverse order, the inner
        // ones passed through InvMixColumns.
        let mut dec = Vec::with_capacity(total);
        for r in (0..=rounds).rev() {
            for j in 0..4 {
                let k = w[4 * r + j];
                dec.push(if r == 0 || r == rounds { k } else { inv_mix(k) });
            }
        }
        Some(Aes {
            enc: w,
            dec,
            rounds,
        })
    }

    /// Encrypts one 16-byte block in place.
    pub fn encrypt_block(&self, b: &mut [u8; 16]) {
        let k = &self.enc;
        let mut s = [0u32; 4];
        for i in 0..4 {
            s[i] = u32::from_be_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]) ^ k[i];
        }
        for r in 1..self.rounds {
            let mut t = [0u32; 4];
            for i in 0..4 {
                t[i] = TE[(s[i] >> 24) as usize]
                    ^ TE[(s[(i + 1) & 3] >> 16 & 0xff) as usize].rotate_right(8)
                    ^ TE[(s[(i + 2) & 3] >> 8 & 0xff) as usize].rotate_right(16)
                    ^ TE[(s[(i + 3) & 3] & 0xff) as usize].rotate_right(24)
                    ^ k[4 * r + i];
            }
            s = t;
        }
        let r = self.rounds;
        for i in 0..4 {
            let w = (SBOX[(s[i] >> 24) as usize] as u32) << 24
                | (SBOX[(s[(i + 1) & 3] >> 16 & 0xff) as usize] as u32) << 16
                | (SBOX[(s[(i + 2) & 3] >> 8 & 0xff) as usize] as u32) << 8
                | SBOX[(s[(i + 3) & 3] & 0xff) as usize] as u32;
            b[4 * i..4 * i + 4].copy_from_slice(&(w ^ k[4 * r + i]).to_be_bytes());
        }
    }

    /// Decrypts one 16-byte block in place.
    pub fn decrypt_block(&self, b: &mut [u8; 16]) {
        let k = &self.dec;
        let mut s = [0u32; 4];
        for i in 0..4 {
            s[i] = u32::from_be_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]) ^ k[i];
        }
        for r in 1..self.rounds {
            let mut t = [0u32; 4];
            for i in 0..4 {
                t[i] = TD[(s[i] >> 24) as usize]
                    ^ TD[(s[(i + 3) & 3] >> 16 & 0xff) as usize].rotate_right(8)
                    ^ TD[(s[(i + 2) & 3] >> 8 & 0xff) as usize].rotate_right(16)
                    ^ TD[(s[(i + 1) & 3] & 0xff) as usize].rotate_right(24)
                    ^ k[4 * r + i];
            }
            s = t;
        }
        let r = self.rounds;
        for i in 0..4 {
            let w = (INV_SBOX[(s[i] >> 24) as usize] as u32) << 24
                | (INV_SBOX[(s[(i + 3) & 3] >> 16 & 0xff) as usize] as u32) << 16
                | (INV_SBOX[(s[(i + 2) & 3] >> 8 & 0xff) as usize] as u32) << 8
                | INV_SBOX[(s[(i + 1) & 3] & 0xff) as usize] as u32;
            b[4 * i..4 * i + 4].copy_from_slice(&(w ^ k[4 * r + i]).to_be_bytes());
        }
    }

    /// ECB encryption of whole blocks; a trailing partial block is left as is.
    pub fn ecb_encrypt(&self, data: &mut [u8]) {
        for c in data.chunks_exact_mut(16) {
            self.encrypt_block(c.try_into().unwrap());
        }
    }

    /// ECB decryption of whole blocks; a trailing partial block is left as is.
    pub fn ecb_decrypt(&self, data: &mut [u8]) {
        for c in data.chunks_exact_mut(16) {
            self.decrypt_block(c.try_into().unwrap());
        }
    }

    /// CBC encryption of whole blocks (no padding added).
    pub fn cbc_encrypt(&self, iv: &[u8; 16], data: &mut [u8]) {
        let mut prev = *iv;
        for c in data.chunks_exact_mut(16) {
            let b: &mut [u8; 16] = c.try_into().unwrap();
            for i in 0..16 {
                b[i] ^= prev[i];
            }
            self.encrypt_block(b);
            prev = *b;
        }
    }

    /// CBC decryption of whole blocks (no padding removed).
    pub fn cbc_decrypt(&self, iv: &[u8; 16], data: &mut [u8]) {
        let mut prev = *iv;
        for c in data.chunks_exact_mut(16) {
            let b: &mut [u8; 16] = c.try_into().unwrap();
            let ct = *b;
            self.decrypt_block(b);
            for i in 0..16 {
                b[i] ^= prev[i];
            }
            prev = ct;
        }
    }

    /// CTR mode with a 128-bit little-endian counter starting at `start`, as
    /// WinZip AES uses (counter 1 for the first block). Encrypts and decrypts.
    pub fn ctr_le(&self, start: u128, data: &mut [u8]) {
        let mut n = start;
        for c in data.chunks_mut(16) {
            let mut ks = n.to_le_bytes();
            self.encrypt_block(&mut ks);
            for (x, k) in c.iter_mut().zip(ks.iter()) {
                *x ^= k;
            }
            n = n.wrapping_add(1);
        }
    }
}

/// Builds a 16-byte IV from a slice: truncated, or padded with `pad` (the
/// MS-OFFCRYPTO rule pads salts and hashes with 0x36).
pub fn iv16(s: &[u8], pad: u8) -> [u8; 16] {
    let mut iv = [pad; 16];
    let n = s.len().min(16);
    iv[..n].copy_from_slice(&s[..n]);
    iv
}
