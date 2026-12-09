//! PDF standard security handler, revision 6 (AES-256, ISO 32000-2 §7.6.4):
//! make a new `/Encrypt` dictionary for a password, encrypt every string and
//! stream through pdfpages' hook, and open such a file again with the
//! password (for the check before download).
//!
//! **Stand-in for `lockkit::pdf` (R6-02)**, with its contract:
//! `new_encryption(pw_user, pw_owner, perms, rng) -> (EncryptDict, encryptor)`
//! and `open_key(encrypt_dict, pw) -> FileKey` + `object_decryptor`. Random
//! bytes come from the caller (the browser's `crypto.getRandomValues`), as
//! lockkit's will. Only R6 is written; only R6 is read back (the check reads
//! files this module made).

use super::crypto::{Aes, sha256, sha384, sha512};
use pdfpages::{Dict, EncryptDict, Kind, Obj};
use std::cell::Cell;

/// The 32-byte file key of an R6 file.
#[derive(Clone)]
pub struct FileKey(pub [u8; 32]);

/// Why a password does not open a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenError {
    /// Not the standard handler at revision 6 (this stand-in reads only what it writes).
    Unsupported,
    /// The password is neither the user nor the owner password.
    WrongPassword,
    /// `/U`, `/UE`, `/Perms` are missing or the wrong size.
    Damaged,
}

/// Algorithm 2.B (ISO 32000-2 §7.6.4.3.4): the hash of a password with a salt
/// and, for the owner password, the 48 bytes of `/U`.
pub fn hash_2b(pw: &[u8], salt: &[u8], udata: &[u8]) -> [u8; 32] {
    let pw = &pw[..pw.len().min(127)];
    let mut k: Vec<u8> = sha256(&[pw, salt, udata]).to_vec();
    let mut round = 0u32;
    loop {
        let mut k1 = Vec::with_capacity(64 * (pw.len() + k.len() + udata.len()));
        for _ in 0..64 {
            k1.extend_from_slice(pw);
            k1.extend_from_slice(&k);
            k1.extend_from_slice(udata);
        }
        let aes = Aes::new(&k[..16]);
        let iv: [u8; 16] = k[16..32].try_into().expect("16 bytes");
        aes.cbc_encrypt(&iv, &mut k1);
        let e = k1;
        // the first 16 bytes of E as a big number, mod 3 (= sum of the bytes mod 3)
        let m = e[..16].iter().map(|&b| b as u32).sum::<u32>() % 3;
        k = match m {
            0 => sha256(&[&e]).to_vec(),
            1 => sha384(&[&e]).to_vec(),
            _ => sha512(&[&e]).to_vec(),
        };
        round += 1;
        if round >= 64 && (*e.last().expect("non-empty") as u32) <= round - 32 {
            break;
        }
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&k[..32]);
    out
}

/// A key stream from the caller's seed: AES-256 in counter mode. Used for the
/// IV of every encrypted string and stream (they must not repeat or be
/// predictable; they are not secret).
struct Ivs {
    aes: Aes,
    n: Cell<u64>,
}

impl Ivs {
    fn next(&self) -> [u8; 16] {
        let n = self.n.get();
        self.n.set(n + 1);
        let mut b = [0u8; 16];
        b[8..].copy_from_slice(&n.to_be_bytes());
        self.aes.encrypt_block(&mut b);
        b
    }
}

/// Encrypts strings and streams with the file key (AES-256-CBC, a fresh IV
/// first, PKCS #7 padding): what pdfpages' `assemble_with` hook calls.
pub struct Encryptor {
    aes: Aes,
    ivs: Ivs,
}

impl Encryptor {
    /// One string or stream.
    pub fn encrypt(&self, _num: u32, _gen: u16, _kind: Kind, data: &[u8]) -> Vec<u8> {
        let iv = self.ivs.next();
        let pad = 16 - data.len() % 16;
        let mut body = Vec::with_capacity(16 + data.len() + pad);
        body.extend_from_slice(&iv);
        body.extend_from_slice(data);
        body.extend(std::iter::repeat_n(pad as u8, pad));
        self.aes.cbc_encrypt(&iv, &mut body[16..]);
        body
    }
}

/// Decrypts what [`Encryptor`] wrote (for `pdfpages::Doc::open_with`).
pub struct Decryptor {
    aes: Aes,
}

impl Decryptor {
    /// One string or stream; data that is not IV + whole blocks with valid
    /// padding comes back empty.
    pub fn decrypt(&self, _num: u32, _gen: u16, _kind: Kind, data: &[u8]) -> Vec<u8> {
        if data.len() < 32 || data.len() % 16 != 0 {
            return Vec::new();
        }
        let iv: [u8; 16] = data[..16].try_into().expect("16 bytes");
        let mut body = data[16..].to_vec();
        self.aes.cbc_decrypt(&iv, &mut body);
        let pad = *body.last().expect("non-empty") as usize;
        if pad == 0 || pad > 16 || body[body.len() - pad..].iter().any(|&b| b as usize != pad) {
            return Vec::new();
        }
        body.truncate(body.len() - pad);
        body
    }
}

/// Random bytes [`new_encryption`] needs: file key 32, four 8-byte salts,
/// 4 for `/Perms`, 32 seeding the IVs, 16 for `/ID`.
pub const RANDOM_BYTES: usize = 32 + 32 + 4 + 32 + 16;

fn aes_ecb_no_iv(key: &[u8; 32], data: &mut [u8]) {
    Aes::new(key).cbc_encrypt(&[0u8; 16], data);
}

/// A new R6 `/Encrypt` dictionary for `user_pw` (asked when the file is
/// opened) and `owner_pw`, permissions `perms` (the `/P` bits), and the
/// encryptor for pdfpages' hook. `rng` must be [`RANDOM_BYTES`] fresh random
/// bytes. Passwords are UTF-8 (the caller normalizes them, NFKC), cut at
/// 127 bytes as the standard says.
pub fn new_encryption(user_pw: &str, owner_pw: &str, perms: i32, rng: &[u8]) -> (EncryptDict, Encryptor) {
    assert!(rng.len() >= RANDOM_BYTES, "new_encryption needs {RANDOM_BYTES} random bytes");
    let mut key = [0u8; 32];
    key.copy_from_slice(&rng[..32]);
    let (uvs, uks, ovs, oks) = (&rng[32..40], &rng[40..48], &rng[48..56], &rng[56..64]);
    let up = user_pw.as_bytes();
    let op = owner_pw.as_bytes();
    // Algorithm 8: U and UE
    let mut u = Vec::with_capacity(48);
    u.extend_from_slice(&hash_2b(up, uvs, &[]));
    u.extend_from_slice(uvs);
    u.extend_from_slice(uks);
    let mut ue = key;
    aes_ecb_no_iv(&hash_2b(up, uks, &[]), &mut ue);
    // Algorithm 9: O and OE (with the 48 bytes of U)
    let mut o = Vec::with_capacity(48);
    o.extend_from_slice(&hash_2b(op, ovs, &u));
    o.extend_from_slice(ovs);
    o.extend_from_slice(oks);
    let mut oe = key;
    aes_ecb_no_iv(&hash_2b(op, oks, &u), &mut oe);
    // Algorithm 10: Perms
    let mut p = [0u8; 16];
    p[..4].copy_from_slice(&perms.to_le_bytes());
    p[4..8].copy_from_slice(&[0xFF; 4]);
    p[8] = b'T';
    p[9..12].copy_from_slice(b"adb");
    p[12..16].copy_from_slice(&rng[64..68]);
    Aes::new(&key).encrypt_block(&mut p);

    let name = |s: &[u8]| Obj::Name(s.to_vec());
    let mut stdcf = Dict::new();
    stdcf.insert(b"AuthEvent", name(b"DocOpen"));
    stdcf.insert(b"CFM", name(b"AESV3"));
    stdcf.insert(b"Length", Obj::Int(32));
    let mut cf = Dict::new();
    cf.insert(b"StdCF", Obj::Dict(stdcf));
    let mut d = Dict::new();
    d.insert(b"Filter", name(b"Standard"));
    d.insert(b"V", Obj::Int(5));
    d.insert(b"R", Obj::Int(6));
    d.insert(b"Length", Obj::Int(256));
    d.insert(b"CF", Obj::Dict(cf));
    d.insert(b"StmF", name(b"StdCF"));
    d.insert(b"StrF", name(b"StdCF"));
    d.insert(b"O", Obj::Str(o));
    d.insert(b"U", Obj::Str(u));
    d.insert(b"OE", Obj::Str(oe.to_vec()));
    d.insert(b"UE", Obj::Str(ue.to_vec()));
    d.insert(b"P", Obj::Int(perms as i64));
    d.insert(b"Perms", Obj::Str(p.to_vec()));
    d.insert(b"EncryptMetadata", Obj::Bool(true));
    let id = rng[100..116].to_vec();
    let ed = EncryptDict { dict: d, id: vec![id.clone(), id] };
    let enc = Encryptor { aes: Aes::new(&key), ivs: Ivs { aes: Aes::new(&rng[68..100]), n: Cell::new(0) } };
    (ed, enc)
}

fn str_of<'a>(d: &'a Dict, k: &[u8], n: usize) -> Result<&'a [u8], OpenError> {
    match d.get(k) {
        Some(Obj::Str(s)) if s.len() >= n => Ok(&s[..n]),
        _ => Err(OpenError::Damaged),
    }
}

/// The file key of an R6 file for `pw` (user or owner password), checked
/// against `/Perms`.
pub fn open_key(e: &EncryptDict, pw: &str) -> Result<FileKey, OpenError> {
    let d = &e.dict;
    let int = |k: &[u8]| d.get(k).and_then(Obj::as_int);
    if !d.get(b"Filter").is_some_and(|f| f.is_name(b"Standard")) || int(b"R") != Some(6) || int(b"V") != Some(5) {
        return Err(OpenError::Unsupported);
    }
    let (u, ue, o, oe, perms) =
        (str_of(d, b"U", 48)?, str_of(d, b"UE", 32)?, str_of(d, b"O", 48)?, str_of(d, b"OE", 32)?, str_of(d, b"Perms", 16)?);
    let pw = &pw.as_bytes()[..pw.len().min(127)];
    let (ikey, wrapped) = if hash_2b(pw, &o[32..40], u)[..] == o[..32] {
        (hash_2b(pw, &o[40..48], u), oe)
    } else if hash_2b(pw, &u[32..40], &[])[..] == u[..32] {
        (hash_2b(pw, &u[40..48], &[]), ue)
    } else {
        return Err(OpenError::WrongPassword);
    };
    let mut key: [u8; 32] = wrapped.try_into().expect("32 bytes");
    Aes::new(&ikey).cbc_decrypt(&[0u8; 16], &mut key);
    let mut p: [u8; 16] = perms.try_into().expect("16 bytes");
    Aes::new(&key).decrypt_block(&mut p);
    if &p[9..12] != b"adb" {
        return Err(OpenError::Damaged);
    }
    Ok(FileKey(key))
}

/// The decryptor for a key from [`open_key`].
pub fn object_decryptor(k: &FileKey) -> Decryptor {
    Decryptor { aes: Aes::new(&k.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_wrong_password() {
        let rng: Vec<u8> = (0..RANDOM_BYTES as u32).map(|i| (i * 37 + 11) as u8).collect();
        let (ed, enc) = new_encryption("비밀1234", "owner-secret", -4, &rng);
        let k = open_key(&ed, "비밀1234").unwrap();
        assert_eq!(k.0.to_vec(), rng[..32].to_vec());
        assert_eq!(open_key(&ed, "owner-secret").unwrap().0, k.0);
        assert_eq!(open_key(&ed, "비밀1235").err(), Some(OpenError::WrongPassword));
        assert_eq!(open_key(&ed, "").err(), Some(OpenError::WrongPassword));
        let dec = object_decryptor(&k);
        for n in [0usize, 1, 15, 16, 17, 1000] {
            let data: Vec<u8> = (0..n).map(|i| i as u8).collect();
            let c = enc.encrypt(1, 0, Kind::Stream, &data);
            assert_eq!(c.len(), 16 + (n / 16 + 1) * 16);
            assert_eq!(dec.decrypt(1, 0, Kind::Stream, &c), data);
        }
        // IVs differ between objects
        let a = enc.encrypt(1, 0, Kind::String, b"same");
        let b = enc.encrypt(1, 0, Kind::String, b"same");
        assert_ne!(a, b);
    }
}
