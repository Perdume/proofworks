//! Office document encryption ([MS-OFFCRYPTO] §2.3.4, ECMA-376 Part 2):
//! opening `.xlsx`, `.docx` and `.pptx` files saved with a password, and
//! saving with one.
//!
//! An encrypted Office file is a Compound File (CFB) holding two streams,
//! `EncryptionInfo` and `EncryptedPackage` (the original zip, encrypted),
//! and, from Excel, a `\x06DataSpaces` storage that names the transform.
//! This module works on the stream bytes; reading and writing the CFB
//! container is the caller's job (the `cfbkit` engine in the products).
//!
//! - **Agile** (version 4.4, Excel 2010 and later): XML descriptor, AES with
//!   CBC, any of SHA-1/256/384/512 or MD5, `spinCount` rounds (100,000 by
//!   default), HMAC over the encrypted package. Opened and written.
//! - **Standard** (version 3.2 or 4.2, Excel 2007, LibreOffice): binary
//!   descriptor, AES-128/192/256 ECB, SHA-1 with 50,000 rounds. Opened.
//!
//! Extensible encryption, RC4 CryptoAPI and certificate-only key encryptors
//! are refused with [`Error::Unsupported`].

use crate::aes::{Aes, iv16};
use crate::hash::{self, Alg, Digest, Md5, Sha1, Sha256, Sha384, Sha512};
use crate::mac::{Hmac, Rng, ct_eq};
use crate::{Error, R, b64};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

const SEGMENT: usize = 4096;
/// Largest `spinCount` accepted ([MS-OFFCRYPTO] §2.3.4.10 caps it at 10,000,000).
pub const MAX_SPIN: u32 = 10_000_000;
/// Rounds [`encrypt`] uses, as Excel does.
pub const DEFAULT_SPIN: u32 = 100_000;

const BLK_VERIFIER_INPUT: [u8; 8] = [0xfe, 0xa7, 0xd2, 0x76, 0x3b, 0x4b, 0x9e, 0x79];
const BLK_VERIFIER_VALUE: [u8; 8] = [0xd7, 0xaa, 0x0f, 0x6d, 0x30, 0x61, 0x34, 0x4e];
const BLK_KEY_VALUE: [u8; 8] = [0x14, 0x6e, 0x0b, 0xe7, 0xab, 0xac, 0xd0, 0xd6];
const BLK_HMAC_KEY: [u8; 8] = [0x5f, 0xb2, 0xad, 0x01, 0x0c, 0xb9, 0xe1, 0xf6];
const BLK_HMAC_VALUE: [u8; 8] = [0xa0, 0x67, 0x7f, 0x02, 0xb2, 0x2c, 0x84, 0x33];

/// Which encryption a file uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// ECMA-376 Standard encryption (binary descriptor, AES-ECB, SHA-1).
    Standard,
    /// ECMA-376 Agile encryption (XML descriptor, AES-CBC, HMAC).
    Agile,
}

/// What `EncryptionInfo` says, read without the password.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Params {
    /// The scheme.
    pub scheme: Scheme,
    /// AES key size in bits (128, 192 or 256).
    pub key_bits: u32,
    /// Hash of the password key derivation.
    pub hash: Alg,
    /// Hash rounds of the password key derivation.
    pub spin_count: u32,
    /// Whether the file carries an HMAC of the encrypted package (Agile only).
    pub has_integrity: bool,
}

/// Result of checking the Agile HMAC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Integrity {
    /// The HMAC matched.
    Ok,
    /// The file has no HMAC (Standard encryption, or Agile without `dataIntegrity`).
    Missing,
    /// The HMAC did not match: the encrypted package was changed or damaged.
    Mismatch,
}

/// An opened file.
#[derive(Clone, Debug)]
pub struct Opened {
    /// The decrypted package (an OOXML zip).
    pub plain: Vec<u8>,
    /// The parameters that were used.
    pub params: Params,
    /// The HMAC check.
    pub integrity: Integrity,
}

/// What [`encrypt`] produces: the two streams and the `\x06DataSpaces`
/// storage, each stream as `(path, bytes)` with `/` between storage names.
#[derive(Clone, Debug)]
pub struct Encrypted {
    /// The `EncryptionInfo` stream.
    pub info: Vec<u8>,
    /// The `EncryptedPackage` stream.
    pub package: Vec<u8>,
    /// The streams under `\x06DataSpaces` (Excel refuses a file without them).
    pub dataspaces: Vec<(&'static str, Vec<u8>)>,
}

fn utf16le(pw: &str) -> Vec<u8> {
    pw.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn u16_at(b: &[u8], o: usize) -> R<u16> {
    b.get(o..o + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or(Error::Malformed("EncryptionInfo is truncated"))
}

fn u32_at(b: &[u8], o: usize) -> R<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or(Error::Malformed("EncryptionInfo is truncated"))
}

fn package_size(package: &[u8]) -> R<usize> {
    let s = package
        .get(..8)
        .ok_or(Error::Malformed("EncryptedPackage is shorter than 8 bytes"))?;
    let n = u64::from_le_bytes(s.try_into().unwrap());
    if n > (package.len() - 8) as u64 {
        return Err(Error::Malformed(
            "EncryptedPackage is shorter than its stated size",
        ));
    }
    Ok(n as usize)
}

// ------------------------------------------------------------------ XML

/// Attributes of the first element whose local name is `local` and that
/// has attribute `needs` (an empty `needs` matches any).
fn element_attrs<'a>(xml: &'a str, local: &str, needs: &str) -> Option<Vec<(&'a str, String)>> {
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt + 1..];
        let end = tag_end(rest)?;
        let tag = &rest[..end];
        rest = &rest[end..];
        if tag.starts_with('/') || tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        let name_end = tag
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(tag.len());
        let name = &tag[..name_end];
        let lname = name.rsplit(':').next().unwrap_or(name);
        if lname != local {
            continue;
        }
        let attrs = parse_attrs(&tag[name_end..])?;
        if needs.is_empty() || attrs.iter().any(|(k, _)| *k == needs) {
            return Some(attrs);
        }
    }
    None
}

/// Index of the `>` that closes a tag, skipping quoted values.
fn tag_end(s: &str) -> Option<usize> {
    let mut q: Option<u8> = None;
    for (i, c) in s.bytes().enumerate() {
        match (q, c) {
            (None, b'"' | b'\'') => q = Some(c),
            (Some(x), _) if x == c => q = None,
            (None, b'>') => return Some(i),
            _ => {}
        }
    }
    None
}

fn parse_attrs(s: &str) -> Option<Vec<(&str, String)>> {
    let mut out = Vec::new();
    let mut rest = s;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if rest.is_empty() {
            return Some(out);
        }
        let eq = rest.find('=')?;
        let key = rest[..eq].trim();
        rest = rest[eq + 1..].trim_start();
        let quote = rest.chars().next()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        let close = rest[1..].find(quote)? + 1;
        out.push((key, unescape(&rest[1..close])));
        rest = &rest[close + 1..];
    }
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return String::from(s);
    }
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn attr<'a>(a: &'a [(&str, String)], k: &str) -> R<&'a str> {
    a.iter()
        .find(|(n, _)| *n == k)
        .map(|(_, v)| v.as_str())
        .ok_or(Error::Malformed("encryption XML lacks an attribute"))
}

fn attr_u32(a: &[(&str, String)], k: &str) -> R<u32> {
    attr(a, k)?
        .trim()
        .parse()
        .map_err(|_| Error::Malformed("encryption XML has a bad number"))
}

fn attr_b64(a: &[(&str, String)], k: &str) -> R<Vec<u8>> {
    b64::decode(attr(a, k)?).ok_or(Error::Malformed("encryption XML has bad base64"))
}

// --------------------------------------------------------------- Agile

struct CipherParams {
    key_bytes: usize,
    hash: Alg,
    salt: Vec<u8>,
}

fn cipher_params(a: &[(&str, String)]) -> R<CipherParams> {
    if !attr(a, "cipherAlgorithm")?.eq_ignore_ascii_case("AES") {
        return Err(Error::Unsupported("Office cipher other than AES"));
    }
    if attr(a, "cipherChaining")? != "ChainingModeCBC" {
        return Err(Error::Unsupported("Office cipher chaining other than CBC"));
    }
    if attr_u32(a, "blockSize")? != 16 {
        return Err(Error::Malformed("AES block size is not 16"));
    }
    let bits = attr_u32(a, "keyBits")?;
    if !matches!(bits, 128 | 192 | 256) {
        return Err(Error::Unsupported(
            "AES key size other than 128, 192 or 256 bits",
        ));
    }
    let hash = Alg::from_name(attr(a, "hashAlgorithm")?)
        .ok_or(Error::Unsupported("Office hash algorithm"))?;
    let salt = attr_b64(a, "saltValue")?;
    if salt.is_empty() || salt.len() > 64 {
        return Err(Error::Malformed("salt size"));
    }
    Ok(CipherParams {
        key_bytes: bits as usize / 8,
        hash,
        salt,
    })
}

struct Agile<'a> {
    key_data: CipherParams,
    pw_key: CipherParams,
    spin: u32,
    pw: Vec<(&'a str, String)>,
    integrity: Option<(Vec<u8>, Vec<u8>)>,
}

fn parse_agile(info: &[u8]) -> R<Agile<'_>> {
    let xml = core::str::from_utf8(info.get(8..).unwrap_or_default())
        .map_err(|_| Error::Malformed("encryption XML is not UTF-8"))?;
    let xml = xml.trim_start_matches('\u{feff}');
    let kd = element_attrs(xml, "keyData", "")
        .ok_or(Error::Malformed("encryption XML lacks keyData"))?;
    let pw = element_attrs(xml, "encryptedKey", "spinCount").ok_or(Error::Unsupported(
        "Office file encrypted for certificates, not a password",
    ))?;
    let spin = attr_u32(&pw, "spinCount")?;
    if spin > MAX_SPIN {
        return Err(Error::Malformed("spinCount above 10,000,000"));
    }
    let integrity = match element_attrs(xml, "dataIntegrity", "") {
        Some(di) => Some((
            attr_b64(&di, "encryptedHmacKey")?,
            attr_b64(&di, "encryptedHmacValue")?,
        )),
        None => None,
    };
    Ok(Agile {
        key_data: cipher_params(&kd)?,
        pw_key: cipher_params(&pw)?,
        spin,
        pw,
        integrity,
    })
}

fn spin(alg: Alg, h0: &[u8], count: u32) -> Vec<u8> {
    match alg {
        Alg::Md5 => hash::office_spin::<Md5>(h0, count),
        Alg::Sha1 => hash::office_spin::<Sha1>(h0, count),
        Alg::Sha256 => hash::office_spin::<Sha256>(h0, count),
        Alg::Sha384 => hash::office_spin::<Sha384>(h0, count),
        Alg::Sha512 => hash::office_spin::<Sha512>(h0, count),
    }
}

fn hmac(alg: Alg, key: &[u8], data: &[u8]) -> Vec<u8> {
    match alg {
        Alg::Md5 => Hmac::<Md5>::mac(key, data),
        Alg::Sha1 => Hmac::<Sha1>::mac(key, data),
        Alg::Sha256 => Hmac::<Sha256>::mac(key, data),
        Alg::Sha384 => Hmac::<Sha384>::mac(key, data),
        Alg::Sha512 => Hmac::<Sha512>::mac(key, data),
    }
}

/// `H(h || block)` cut or padded with 0x36 to the key size (§2.3.4.11).
fn derive(alg: Alg, h: &[u8], block: &[u8], n: usize) -> Vec<u8> {
    let mut k = alg.digest(&[h, block]);
    k.resize(n, 0x36);
    k
}

fn cbc_dec(key: &[u8], iv: &[u8], data: &[u8]) -> R<Vec<u8>> {
    if data.len() % 16 != 0 {
        return Err(Error::Malformed(
            "encrypted value is not a whole number of AES blocks",
        ));
    }
    let a = Aes::new(key).ok_or(Error::Malformed("AES key size"))?;
    let mut v = data.to_vec();
    a.cbc_decrypt(&iv16(iv, 0x36), &mut v);
    Ok(v)
}

fn cbc_enc(key: &[u8], iv: &[u8], data: &[u8]) -> Vec<u8> {
    let a = Aes::new(key).expect("AES key size");
    let mut v = data.to_vec();
    v.resize(data.len().div_ceil(16) * 16, 0);
    a.cbc_encrypt(&iv16(iv, 0x36), &mut v);
    v
}

fn agile_open(info: &[u8], package: &[u8], pw: &str) -> R<Opened> {
    let a = parse_agile(info)?;
    let p = &a.pw_key;
    let h0 = p.hash.digest(&[&p.salt, &utf16le(pw)]);
    let h = spin(p.hash, &h0, a.spin);
    let vin = cbc_dec(
        &derive(p.hash, &h, &BLK_VERIFIER_INPUT, p.key_bytes),
        &p.salt,
        &attr_b64(&a.pw, "encryptedVerifierHashInput")?,
    )?;
    let vhash = cbc_dec(
        &derive(p.hash, &h, &BLK_VERIFIER_VALUE, p.key_bytes),
        &p.salt,
        &attr_b64(&a.pw, "encryptedVerifierHashValue")?,
    )?;
    let salt_size = p.salt.len().min(vin.len());
    let want = p.hash.digest(&[&vin[..salt_size]]);
    if vhash.len() < want.len() || !ct_eq(&want, &vhash[..want.len()]) {
        return Err(Error::WrongPassword);
    }
    let kd = &a.key_data;
    let mut secret = cbc_dec(
        &derive(p.hash, &h, &BLK_KEY_VALUE, p.key_bytes),
        &p.salt,
        &attr_b64(&a.pw, "encryptedKeyValue")?,
    )?;
    if secret.len() < kd.key_bytes {
        return Err(Error::Malformed("encrypted key is too short"));
    }
    secret.truncate(kd.key_bytes);
    let size = package_size(package)?;
    let body = &package[8..];
    let aes = Aes::new(&secret).ok_or(Error::Malformed("AES key size"))?;
    let mut plain = Vec::with_capacity(body.len());
    for (n, seg) in body.chunks(SEGMENT).enumerate() {
        let iv = kd.hash.digest(&[&kd.salt, &(n as u32).to_le_bytes()]);
        let whole = seg.len() / 16 * 16;
        let start = plain.len();
        plain.extend_from_slice(&seg[..whole]);
        aes.cbc_decrypt(&iv16(&iv, 0x36), &mut plain[start..]);
        if plain.len() >= size {
            break;
        }
    }
    if plain.len() < size {
        return Err(Error::Malformed(
            "EncryptedPackage is shorter than its stated size",
        ));
    }
    plain.truncate(size);
    let integrity = match &a.integrity {
        None => Integrity::Missing,
        Some((ekey, eval)) => {
            let n = kd.hash.len();
            let iv1 = kd.hash.digest(&[&kd.salt, &BLK_HMAC_KEY]);
            let iv2 = kd.hash.digest(&[&kd.salt, &BLK_HMAC_VALUE]);
            let hkey = cbc_dec(&secret, &iv1, ekey)?;
            let hval = cbc_dec(&secret, &iv2, eval)?;
            if hkey.len() < n || hval.len() < n {
                Integrity::Mismatch
            } else if ct_eq(&hmac(kd.hash, &hkey[..n], package), &hval[..n]) {
                Integrity::Ok
            } else {
                Integrity::Mismatch
            }
        }
    };
    let params = Params {
        scheme: Scheme::Agile,
        key_bits: kd.key_bytes as u32 * 8,
        hash: p.hash,
        spin_count: a.spin,
        has_integrity: a.integrity.is_some(),
    };
    Ok(Opened {
        plain,
        params,
        integrity,
    })
}

// ------------------------------------------------------------ Standard

struct Standard<'a> {
    key_bytes: usize,
    salt: &'a [u8],
    verifier: &'a [u8],
    verifier_hash: &'a [u8],
}

fn parse_standard(info: &[u8]) -> R<Standard<'_>> {
    let flags = u32_at(info, 4)?;
    let hsize = u32_at(info, 8)? as usize;
    if !(32..=4096).contains(&hsize) {
        return Err(Error::Malformed("EncryptionHeader size"));
    }
    let h = info
        .get(12..12 + hsize)
        .ok_or(Error::Malformed("EncryptionInfo is truncated"))?;
    let alg_id = u32_at(h, 8)?;
    let alg_hash = u32_at(h, 12)?;
    let key_bits = u32_at(h, 16)?;
    if flags & 0x20 == 0 || !matches!(alg_id, 0x660e..=0x6610) {
        return Err(Error::Unsupported(
            "Office encryption other than AES (RC4 CryptoAPI)",
        ));
    }
    if alg_hash != 0x8004 && alg_hash != 0 {
        return Err(Error::Unsupported(
            "Standard encryption hash other than SHA-1",
        ));
    }
    let want_bits = match alg_id {
        0x660e => 128,
        0x660f => 192,
        _ => 256,
    };
    if key_bits != want_bits {
        return Err(Error::Malformed(
            "key size does not match the AES algorithm id",
        ));
    }
    let v = &info[12 + hsize..];
    let salt_size = u32_at(v, 0)? as usize;
    if salt_size != 16 {
        return Err(Error::Malformed("Standard encryption salt is not 16 bytes"));
    }
    let salt = v
        .get(4..20)
        .ok_or(Error::Malformed("EncryptionVerifier is truncated"))?;
    let verifier = v
        .get(20..36)
        .ok_or(Error::Malformed("EncryptionVerifier is truncated"))?;
    let hash_size = u32_at(v, 36)?;
    if hash_size != 20 {
        return Err(Error::Malformed("verifier hash is not 20 bytes"));
    }
    let verifier_hash = v
        .get(40..72)
        .ok_or(Error::Malformed("EncryptionVerifier is truncated"))?;
    Ok(Standard {
        key_bytes: key_bits as usize / 8,
        salt,
        verifier,
        verifier_hash,
    })
}

/// The Standard encryption key (§2.3.4.7).
fn standard_key(salt: &[u8], pw: &str, key_bytes: usize) -> Vec<u8> {
    let h0 = Sha1::digest(&[salt, &utf16le(pw)]);
    let h = hash::office_spin::<Sha1>(&h0, 50_000);
    let hfinal = Sha1::digest(&[&h, &0u32.to_le_bytes()]);
    let mut b1 = [0x36u8; 64];
    let mut b2 = [0x5cu8; 64];
    for i in 0..20 {
        b1[i] ^= hfinal[i];
        b2[i] ^= hfinal[i];
    }
    let mut x = Sha1::digest(&[&b1]);
    x.extend_from_slice(&Sha1::digest(&[&b2]));
    x.truncate(key_bytes);
    x
}

fn standard_open(info: &[u8], package: &[u8], pw: &str) -> R<Opened> {
    let s = parse_standard(info)?;
    let key = standard_key(s.salt, pw, s.key_bytes);
    let aes = Aes::new(&key).ok_or(Error::Malformed("AES key size"))?;
    let mut ver = s.verifier.to_vec();
    aes.ecb_decrypt(&mut ver);
    let mut vh = s.verifier_hash.to_vec();
    aes.ecb_decrypt(&mut vh);
    if !ct_eq(&Sha1::digest(&[&ver]), &vh[..20]) {
        return Err(Error::WrongPassword);
    }
    let size = package_size(package)?;
    let body = &package[8..];
    let mut plain = body[..body.len() / 16 * 16].to_vec();
    if plain.len() < size {
        return Err(Error::Malformed(
            "EncryptedPackage is shorter than its stated size",
        ));
    }
    plain.truncate(size.div_ceil(16) * 16);
    aes.ecb_decrypt(&mut plain);
    plain.truncate(size);
    let params = Params {
        scheme: Scheme::Standard,
        key_bits: s.key_bytes as u32 * 8,
        hash: Alg::Sha1,
        spin_count: 50_000,
        has_integrity: false,
    };
    Ok(Opened {
        plain,
        params,
        integrity: Integrity::Missing,
    })
}

// ------------------------------------------------------------- public API

/// Reads the parameters from `EncryptionInfo` without a password.
pub fn inspect(info: &[u8]) -> R<Params> {
    let (major, minor) = (u16_at(info, 0)?, u16_at(info, 2)?);
    match (major, minor) {
        (4, 4) => {
            let a = parse_agile(info)?;
            Ok(Params {
                scheme: Scheme::Agile,
                key_bits: a.key_data.key_bytes as u32 * 8,
                hash: a.pw_key.hash,
                spin_count: a.spin,
                has_integrity: a.integrity.is_some(),
            })
        }
        (2..=4, 2) => {
            let s = parse_standard(info)?;
            Ok(Params {
                scheme: Scheme::Standard,
                key_bits: s.key_bytes as u32 * 8,
                hash: Alg::Sha1,
                spin_count: 50_000,
                has_integrity: false,
            })
        }
        (3 | 4, 3) => Err(Error::Unsupported("Office extensible encryption")),
        (1..=4, 1..=4) => Err(Error::Unsupported("Office RC4 encryption")),
        _ => Err(Error::Malformed("unknown EncryptionInfo version")),
    }
}

/// Opens with the password and reports the HMAC check instead of failing
/// on it. [`Error::WrongPassword`] when the password verifier does not match.
pub fn open(info: &[u8], package: &[u8], pw: &str) -> R<Opened> {
    match inspect(info)?.scheme {
        Scheme::Agile => agile_open(info, package, pw),
        Scheme::Standard => standard_open(info, package, pw),
    }
}

/// Decrypts `EncryptedPackage` with the password: the original OOXML zip.
/// Fails with [`Error::WrongPassword`] for a wrong password and with
/// [`Error::Integrity`] when an Agile file's HMAC does not match.
pub fn decrypt(info: &[u8], package: &[u8], pw: &str) -> R<Vec<u8>> {
    let o = open(info, package, pw)?;
    if o.integrity == Integrity::Mismatch {
        return Err(Error::Integrity);
    }
    Ok(o.plain)
}

/// Encrypts an OOXML zip the way Excel 2010 and later do: Agile, AES-256-CBC,
/// SHA-512 with 100,000 rounds, HMAC-SHA-512. `rng` supplies the salts, the
/// key and the HMAC key (144 bytes).
pub fn encrypt(plain: &[u8], pw: &str, rng: &mut Rng) -> R<Encrypted> {
    encrypt_with(plain, pw, rng, DEFAULT_SPIN)
}

/// [`encrypt`] with another round count (tests use fewer).
pub fn encrypt_with(plain: &[u8], pw: &str, rng: &mut Rng, spin_count: u32) -> R<Encrypted> {
    if pw.is_empty() {
        return Err(Error::Usage("empty password"));
    }
    if pw.encode_utf16().count() > 255 {
        return Err(Error::Usage("Office passwords are at most 255 characters"));
    }
    if spin_count > MAX_SPIN {
        return Err(Error::Usage("spinCount above 10,000,000"));
    }
    let kd_salt = rng.bytes(16);
    let pw_salt = rng.bytes(16);
    let vin = rng.bytes(16);
    let secret = rng.bytes(32);
    let hmac_key = rng.bytes(64);

    let h0 = Sha512::digest(&[&pw_salt, &utf16le(pw)]);
    let h = hash::office_spin::<Sha512>(&h0, spin_count);
    let k = |blk: &[u8]| derive(Alg::Sha512, &h, blk, 32);

    let mut package = Vec::with_capacity(8 + plain.len().div_ceil(16) * 16);
    package.extend_from_slice(&(plain.len() as u64).to_le_bytes());
    let aes = Aes::new(&secret).expect("32-byte key");
    for (n, seg) in plain.chunks(SEGMENT).enumerate() {
        let iv = Sha512::digest(&[&kd_salt, &(n as u32).to_le_bytes()]);
        let start = package.len();
        package.extend_from_slice(seg);
        package.resize(start + seg.len().div_ceil(16) * 16, 0);
        aes.cbc_encrypt(&iv16(&iv, 0x36), &mut package[start..]);
    }
    let iv1 = Sha512::digest(&[&kd_salt, &BLK_HMAC_KEY]);
    let iv2 = Sha512::digest(&[&kd_salt, &BLK_HMAC_VALUE]);
    let hmac_value = Hmac::<Sha512>::mac(&hmac_key, &package);
    let e = b64::encode;
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n\
<encryption xmlns=\"http://schemas.microsoft.com/office/2006/encryption\" \
xmlns:p=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\" \
xmlns:c=\"http://schemas.microsoft.com/office/2006/keyEncryptor/certificate\">\
<keyData saltSize=\"16\" blockSize=\"16\" keyBits=\"256\" hashSize=\"64\" cipherAlgorithm=\"AES\" \
cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"SHA512\" saltValue=\"{}\"/>\
<dataIntegrity encryptedHmacKey=\"{}\" encryptedHmacValue=\"{}\"/>\
<keyEncryptors><keyEncryptor uri=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\">\
<p:encryptedKey spinCount=\"{}\" saltSize=\"16\" blockSize=\"16\" keyBits=\"256\" hashSize=\"64\" \
cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"SHA512\" saltValue=\"{}\" \
encryptedVerifierHashInput=\"{}\" encryptedVerifierHashValue=\"{}\" encryptedKeyValue=\"{}\"/>\
</keyEncryptor></keyEncryptors></encryption>",
        e(&kd_salt),
        e(&cbc_enc(&secret, &iv1, &hmac_key)),
        e(&cbc_enc(&secret, &iv2, &hmac_value)),
        spin_count,
        e(&pw_salt),
        e(&cbc_enc(&k(&BLK_VERIFIER_INPUT), &pw_salt, &vin)),
        e(&cbc_enc(
            &k(&BLK_VERIFIER_VALUE),
            &pw_salt,
            &Sha512::digest(&[&vin])
        )),
        e(&cbc_enc(&k(&BLK_KEY_VALUE), &pw_salt, &secret)),
    );
    let mut info = Vec::with_capacity(8 + xml.len());
    info.extend_from_slice(&4u16.to_le_bytes());
    info.extend_from_slice(&4u16.to_le_bytes());
    info.extend_from_slice(&0x40u32.to_le_bytes());
    info.extend_from_slice(xml.as_bytes());
    Ok(Encrypted {
        info,
        package,
        dataspaces: dataspaces(),
    })
}

/// UNICODE-LP-P4: byte length, UTF-16LE, zero padding to 4 bytes.
fn lp_p4(out: &mut Vec<u8>, s: &str) {
    let u = utf16le(s);
    out.extend_from_slice(&(u.len() as u32).to_le_bytes());
    out.extend_from_slice(&u);
    out.resize(out.len().div_ceil(4) * 4, 0);
}

fn u32s(out: &mut Vec<u8>, v: &[u32]) {
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
}

/// The `\x06DataSpaces` streams for password encryption ([MS-OFFCRYPTO] §2.1).
pub fn dataspaces() -> Vec<(&'static str, Vec<u8>)> {
    let mut version = Vec::new();
    lp_p4(&mut version, "Microsoft.Container.DataSpaces");
    u32s(&mut version, &[1, 1, 1]);

    let mut entry = Vec::new();
    u32s(&mut entry, &[1, 0]);
    lp_p4(&mut entry, "EncryptedPackage");
    lp_p4(&mut entry, "StrongEncryptionDataSpace");
    let mut map = Vec::new();
    u32s(&mut map, &[8, 1, entry.len() as u32 + 4]);
    map.extend_from_slice(&entry);

    let mut def = Vec::new();
    u32s(&mut def, &[8, 1]);
    lp_p4(&mut def, "StrongEncryptionTransform");

    let mut id = Vec::new();
    lp_p4(&mut id, "{FF9A3F03-56EF-4613-BDD5-5A41C1D07246}");
    let mut primary = Vec::new();
    u32s(&mut primary, &[8 + id.len() as u32, 1]);
    primary.extend_from_slice(&id);
    lp_p4(&mut primary, "Microsoft.Container.EncryptionTransform");
    u32s(&mut primary, &[1, 1, 1, 0, 0, 0, 4]);

    alloc::vec![
        ("\u{6}DataSpaces/Version", version),
        ("\u{6}DataSpaces/DataSpaceMap", map),
        (
            "\u{6}DataSpaces/DataSpaceInfo/StrongEncryptionDataSpace",
            def
        ),
        (
            "\u{6}DataSpaces/TransformInfo/StrongEncryptionTransform/\u{6}Primary",
            primary
        ),
    ]
}
