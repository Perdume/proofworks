//! Encrypted zip entries: WinZip AES (AE-1 and AE-2, the format 7-Zip,
//! WinZip, Bandizip and shopping-mall downloads use) and, for opening only,
//! the old "traditional PKWARE" ZipCrypto.
//!
//! The functions work on one entry's data as stored in the archive (what
//! `zipkit`'s `raw()` returns) and its extra field; walking the archive,
//! inflating and checking CRC-32 is the caller's job.
//!
//! WinZip AES ([AE-x spec](https://www.winzip.com/en/support/aes-encryption/)):
//! salt (8, 12 or 16 bytes) + 2-byte password verifier + AES-CTR data
//! (little-endian counter from 1) + the first 10 bytes of HMAC-SHA1 over
//! the encrypted data; keys from PBKDF2-HMAC-SHA1 with 1000 rounds. The
//! entry's method is 99 and the real method sits in extra field 0x9901.

use crate::aes::Aes;
use crate::hash::Sha1;
use crate::mac::{Hmac, Rng, ct_eq, pbkdf2};
use crate::{Error, R};
use alloc::vec::Vec;

/// Compression method number of an AES-encrypted entry.
pub const METHOD_AES: u16 = 99;
/// Extra field id of the AES descriptor.
pub const EXTRA_ID: u16 = 0x9901;

/// The 7-byte AES extra field (0x9901).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AesExtra {
    /// 1 (AE-1: CRC-32 stored and checked) or 2 (AE-2: CRC-32 field is 0).
    pub version: u16,
    /// 1, 2 or 3 for AES-128, AES-192, AES-256.
    pub strength: u8,
    /// The real compression method (0 stored, 8 deflate, ...).
    pub method: u16,
}

impl AesExtra {
    /// AES key length in bytes.
    pub fn key_len(&self) -> usize {
        8 + 8 * self.strength as usize
    }

    /// Salt length in bytes.
    pub fn salt_len(&self) -> usize {
        self.key_len() / 2
    }

    /// Whether the caller should check the entry's CRC-32 after inflating
    /// (AE-1). AE-2 stores 0 and relies on the HMAC alone.
    pub fn crc_checked(&self) -> bool {
        self.version == 1
    }
}

/// Finds and reads the 0x9901 field in an entry's extra field block (local
/// or central header). `None` when it is absent or malformed.
pub fn parse_extra(extra: &[u8]) -> Option<AesExtra> {
    let mut o = 0;
    while o + 4 <= extra.len() {
        let id = u16::from_le_bytes([extra[o], extra[o + 1]]);
        let n = u16::from_le_bytes([extra[o + 2], extra[o + 3]]) as usize;
        let body = extra.get(o + 4..o + 4 + n)?;
        if id == EXTRA_ID {
            if n < 7 || &body[2..4] != b"AE" {
                return None;
            }
            let version = u16::from_le_bytes([body[0], body[1]]);
            let strength = body[4];
            if !matches!(version, 1 | 2) || !matches!(strength, 1..=3) {
                return None;
            }
            return Some(AesExtra {
                version,
                strength,
                method: u16::from_le_bytes([body[5], body[6]]),
            });
        }
        o += 4 + n;
    }
    None
}

/// Opens an AES entry: `raw` is the entry's stored data, `extra` its extra
/// field block, `pw` the password bytes (UTF-8 is what 7-Zip and WinZip
/// use). Returns the real compression method and the decrypted data, still
/// compressed. [`Error::WrongPassword`] when the 2-byte verifier does not
/// match; [`Error::Integrity`] when the verifier matches but the HMAC does
/// not (damaged data, or one wrong password in 65,536).
pub fn decrypt(raw: &[u8], extra: &[u8], pw: &[u8]) -> R<(u16, Vec<u8>)> {
    let x = parse_extra(extra).ok_or(Error::Malformed("no WinZip AES extra field (0x9901)"))?;
    let kl = x.key_len();
    let sl = x.salt_len();
    if raw.len() < sl + 2 + 10 {
        return Err(Error::Malformed(
            "AES entry is shorter than its salt, verifier and HMAC",
        ));
    }
    let (salt, rest) = raw.split_at(sl);
    let (pv, rest) = rest.split_at(2);
    let (enc, mac) = rest.split_at(rest.len() - 10);
    let mut dk = [0u8; 66];
    pbkdf2::<Sha1>(pw, salt, 1000, &mut dk[..2 * kl + 2]);
    if !ct_eq(&dk[2 * kl..2 * kl + 2], pv) {
        return Err(Error::WrongPassword);
    }
    let tag = Hmac::<Sha1>::mac(&dk[kl..2 * kl], enc);
    if !ct_eq(&tag[..10], mac) {
        return Err(Error::Integrity);
    }
    let mut data = enc.to_vec();
    Aes::new(&dk[..kl])
        .expect("key length")
        .ctr_le(1, &mut data);
    Ok((x.method, data))
}

/// Encrypts one entry's (already compressed) data as AE-2. `strength` is 1,
/// 2 or 3 (AES-128/192/256); `rng` supplies the salt. Returns the data to
/// store (salt, verifier, encrypted data, HMAC) and the 11-byte extra field
/// to add. The caller writes method 99, sets general-purpose bit 0, stores
/// CRC-32 = 0 (AE-2) and the compressed size = `raw.len()`.
pub fn encrypt(
    compressed: &[u8],
    method: u16,
    strength: u8,
    pw: &[u8],
    rng: &mut Rng,
) -> R<(Vec<u8>, Vec<u8>)> {
    if !matches!(strength, 1..=3) {
        return Err(Error::Usage("AES strength must be 1, 2 or 3"));
    }
    if pw.is_empty() {
        return Err(Error::Usage("empty password"));
    }
    let salt = rng.bytes(4 + 4 * strength as usize);
    encrypt_with_salt(compressed, method, strength, pw, &salt)
}

/// [`encrypt`] with a given salt (8, 12 or 16 bytes for strength 1, 2, 3),
/// for known-answer tests. A salt must never be reused with a password:
/// use [`encrypt`].
pub fn encrypt_with_salt(
    compressed: &[u8],
    method: u16,
    strength: u8,
    pw: &[u8],
    salt: &[u8],
) -> R<(Vec<u8>, Vec<u8>)> {
    let x = AesExtra {
        version: 2,
        strength,
        method,
    };
    if !matches!(strength, 1..=3) || salt.len() != x.salt_len() {
        return Err(Error::Usage(
            "AES strength must be 1, 2 or 3 with an 8-, 12- or 16-byte salt",
        ));
    }
    let kl = x.key_len();
    let mut dk = [0u8; 66];
    pbkdf2::<Sha1>(pw, salt, 1000, &mut dk[..2 * kl + 2]);
    let mut data = compressed.to_vec();
    Aes::new(&dk[..kl])
        .expect("key length")
        .ctr_le(1, &mut data);
    let tag = Hmac::<Sha1>::mac(&dk[kl..2 * kl], &data);
    let mut raw = Vec::with_capacity(salt.len() + 2 + data.len() + 10);
    raw.extend_from_slice(salt);
    raw.extend_from_slice(&dk[2 * kl..2 * kl + 2]);
    raw.extend_from_slice(&data);
    raw.extend_from_slice(&tag[..10]);
    let mut extra = Vec::with_capacity(11);
    extra.extend_from_slice(&EXTRA_ID.to_le_bytes());
    extra.extend_from_slice(&7u16.to_le_bytes());
    extra.extend_from_slice(&2u16.to_le_bytes());
    extra.extend_from_slice(b"AE");
    extra.push(strength);
    extra.extend_from_slice(&method.to_le_bytes());
    Ok((raw, extra))
}

// ----------------------------------------------------------- ZipCrypto

fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for (i, x) in t.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xedb88320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *x = c;
    }
    t
}

struct Keys {
    k: [u32; 3],
    t: [u32; 256],
}

impl Keys {
    fn new(pw: &[u8]) -> Keys {
        let mut k = Keys {
            k: [0x12345678, 0x23456789, 0x34567890],
            t: crc_table(),
        };
        for &c in pw {
            k.update(c);
        }
        k
    }

    fn crc(&self, c: u32, b: u8) -> u32 {
        self.t[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8)
    }

    fn update(&mut self, b: u8) {
        self.k[0] = self.crc(self.k[0], b);
        self.k[1] = self.k[1]
            .wrapping_add(self.k[0] & 0xff)
            .wrapping_mul(134775813)
            .wrapping_add(1);
        self.k[2] = self.crc(self.k[2], (self.k[1] >> 24) as u8);
    }

    fn stream_byte(&self) -> u8 {
        let t = (self.k[2] | 2) as u16;
        (t.wrapping_mul(t ^ 1) >> 8) as u8
    }
}

/// Opens a traditional ZipCrypto entry (general-purpose bit 0, no 0x9901
/// field): `raw` is the stored data starting with the 12-byte encryption
/// header, `check` the byte the header's last byte must equal (the high
/// byte of the CRC-32, or of the DOS time when bit 3 is set). Returns the
/// data, still compressed; the caller checks CRC-32 after inflating, which
/// catches the one wrong password in 256 that passes `check`. There is no
/// `encrypt`: the cipher is broken and nothing here writes it.
pub fn zipcrypto_decrypt(raw: &[u8], check: u8, pw: &[u8]) -> R<Vec<u8>> {
    if raw.len() < 12 {
        return Err(Error::Malformed(
            "ZipCrypto entry is shorter than its 12-byte header",
        ));
    }
    let mut k = Keys::new(pw);
    let mut out = Vec::with_capacity(raw.len() - 12);
    let mut last = 0u8;
    for (i, &c) in raw.iter().enumerate() {
        let p = c ^ k.stream_byte();
        k.update(p);
        if i < 12 {
            last = p;
        } else {
            out.push(p);
        }
    }
    if last != check {
        return Err(Error::WrongPassword);
    }
    Ok(out)
}
