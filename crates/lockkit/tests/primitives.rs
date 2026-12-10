//! Primitives against published vectors: FIPS-197 and SP 800-38A (AES),
//! FIPS 180-4 / RFC 1321 (hashes), RFC 2202 / RFC 4231 (HMAC), RFC 6070
//! (PBKDF2), RFC 6229 (RC4), RFC 4648 (base64). Hash, HMAC and PBKDF2
//! expectations are in tests/data/vectors.tsv, computed by Python's hashlib
//! (research/lockkit/gen_vectors.py) from the standards' inputs.

use lockkit::aes::Aes;
use lockkit::b64;
use lockkit::hash::{Alg, Md5, Sha1, Sha256, Sha384, Sha512};
use lockkit::mac::{Hmac, Rc4, Rng, ct_eq, pbkdf2};

fn h(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn aes_fips197_appendix_c() {
    let pt: [u8; 16] = h("00112233445566778899aabbccddeeff").try_into().unwrap();
    for (klen, ct) in [
        (16, "69c4e0d86a7b0430d8cdb78070b4c55a"),
        (24, "dda97ca4864cdfe06eaf70a0ec0d7191"),
        (32, "8ea2b7ca516745bfeafc49904b496089"),
    ] {
        let key: Vec<u8> = (0..klen as u8).collect();
        let a = Aes::new(&key).unwrap();
        let mut b = pt;
        a.encrypt_block(&mut b);
        assert_eq!(hex(&b), ct, "AES-{} encrypt", klen * 8);
        a.decrypt_block(&mut b);
        assert_eq!(b, pt, "AES-{} decrypt", klen * 8);
    }
    assert!(Aes::new(&[0; 15]).is_none());
    println!("aes: FIPS-197 C.1-C.3 encrypt and decrypt ok");
}

#[test]
fn aes_sp800_38a_modes() {
    let p = h(
        "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710",
    );
    // F.2.1 CBC-AES128
    let a = Aes::new(&h("2b7e151628aed2a6abf7158809cf4f3c")).unwrap();
    let iv: [u8; 16] = core::array::from_fn(|i| i as u8);
    let mut c = p.clone();
    a.cbc_encrypt(&iv, &mut c);
    assert_eq!(
        hex(&c),
        "7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b273bed6b8e3c1743b7116e69e222295163ff1caa1681fac09120eca307586e1a7"
    );
    a.cbc_decrypt(&iv, &mut c);
    assert_eq!(c, p);
    // F.1.3 / F.1.5 ECB-AES192 / ECB-AES256, first block
    for (k, ct) in [
        (
            "8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b",
            "bd334f1d6e45f25ff712a214571fa5cc",
        ),
        (
            "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4",
            "f3eed1bdb5d2a03c064b5a7e3db181f8",
        ),
    ] {
        let a = Aes::new(&h(k)).unwrap();
        let mut b = p[..16].to_vec();
        a.ecb_encrypt(&mut b);
        assert_eq!(hex(&b), ct);
        a.ecb_decrypt(&mut b);
        assert_eq!(b, p[..16]);
    }
    // CTR with a little-endian counter is its own inverse and matches ECB of the counter blocks.
    let a = Aes::new(&[9u8; 32]).unwrap();
    let mut d: Vec<u8> = (0..100u8).collect();
    a.ctr_le(1, &mut d);
    let mut ks = Vec::new();
    for n in 1u128..=7 {
        let mut b = n.to_le_bytes();
        a.encrypt_block(&mut b);
        ks.extend_from_slice(&b);
    }
    assert!(
        d.iter()
            .zip(&ks)
            .enumerate()
            .all(|(i, (x, k))| x ^ k == i as u8)
    );
    a.ctr_le(1, &mut d);
    assert_eq!(d, (0..100u8).collect::<Vec<_>>());
    println!("aes: SP 800-38A CBC/ECB vectors and little-endian CTR ok");
}

fn data_of(s: &str) -> Vec<u8> {
    if let Some(r) = s.strip_prefix("rep:") {
        let (b, n) = r.split_once(':').unwrap();
        return h(b).repeat(n.parse().unwrap());
    }
    h(s)
}

fn alg_hash(alg: &str, d: &[u8]) -> Vec<u8> {
    let a = Alg::from_name(alg).unwrap();
    let one = a.digest(&[d]);
    // Streaming in odd pieces must give the same digest.
    let mut parts: Vec<&[u8]> = Vec::new();
    let mut rest = d;
    let mut k = 1;
    while !rest.is_empty() {
        let n = k.min(rest.len());
        parts.push(&rest[..n]);
        rest = &rest[n..];
        k = k * 3 % 200 + 1;
    }
    assert_eq!(a.digest(&parts), one, "{alg} streaming");
    one
}

fn alg_hmac(alg: &str, k: &[u8], d: &[u8]) -> Vec<u8> {
    match alg {
        "md5" => Hmac::<Md5>::mac(k, d),
        "sha1" => Hmac::<Sha1>::mac(k, d),
        "sha256" => Hmac::<Sha256>::mac(k, d),
        "sha384" => Hmac::<Sha384>::mac(k, d),
        "sha512" => Hmac::<Sha512>::mac(k, d),
        _ => unreachable!(),
    }
}

#[test]
fn hash_hmac_pbkdf2_vectors() {
    let t = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/vectors.tsv"
    ))
    .unwrap();
    let mut n = [0usize; 3];
    for line in t.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let (kind, alg, key, data, want) = (f[0], f[1], h(f[2]), data_of(f[3]), f[4]);
        let got = match kind {
            "hash" => {
                n[0] += 1;
                alg_hash(alg, &data)
            }
            "hmac" => {
                n[1] += 1;
                alg_hmac(alg, &key, &data)
            }
            "pbkdf2" => {
                n[2] += 1;
                let (a, c) = alg.split_once(':').unwrap();
                let mut out = vec![0u8; want.len() / 2];
                let c: u32 = c.parse().unwrap();
                match a {
                    "sha1" => pbkdf2::<Sha1>(&key, &data, c, &mut out),
                    "sha256" => pbkdf2::<Sha256>(&key, &data, c, &mut out),
                    "sha512" => pbkdf2::<Sha512>(&key, &data, c, &mut out),
                    _ => unreachable!(),
                }
                out
            }
            _ => unreachable!(),
        };
        assert_eq!(
            hex(&got),
            want,
            "{kind} {alg} {}",
            f[3].get(..40).unwrap_or(f[3])
        );
    }
    println!(
        "hashes: {} FIPS 180-4 / RFC 1321 digests, {} RFC 2202/4231 HMACs, {} RFC 6070 PBKDF2 ok",
        n[0], n[1], n[2]
    );
}

#[test]
#[ignore = "16,777,216 rounds; run by make verify-full"]
fn pbkdf2_rfc6070_long() {
    let mut out = [0u8; 20];
    pbkdf2::<Sha1>(b"password", b"salt", 16_777_216, &mut out);
    assert_eq!(hex(&out), "eefe3d61cd4da4e4e9945b3d6ba2158c2634e984");
    println!("pbkdf2: RFC 6070 16,777,216-round vector ok");
}

#[test]
fn rc4_rfc6229() {
    // RFC 6229 §2, 40-bit key 0x0102030405: keystream at offsets 0, 16, 240, 256, 4096.
    let mut ks = vec![0u8; 4112];
    Rc4::new(&h("0102030405")).apply(&mut ks);
    assert_eq!(hex(&ks[0..16]), "b2396305f03dc027ccc3524a0a1118a8");
    assert_eq!(hex(&ks[16..32]), "6982944f18fc82d589c403a47a0d0919");
    assert_eq!(hex(&ks[240..256]), "28cb1132c96ce286421dcaadb8b69eae");
    assert_eq!(hex(&ks[256..272]), "1cfcf62b03eddb641d77dfcf7f8d8c93");
    assert_eq!(hex(&ks[4096..4112]), "ff25b58995996707e51fbdf08b34d875");
    // 128-bit key 0x0102..10
    let mut ks = vec![0u8; 32];
    Rc4::new(&h("0102030405060708090a0b0c0d0e0f10")).apply(&mut ks);
    assert_eq!(hex(&ks[0..16]), "9ac7cc9a609d1ef7b2932899cde41b97");
    println!("rc4: RFC 6229 keystream ok");
}

#[test]
fn base64_rfc4648() {
    for (p, e) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(b64::encode(p.as_bytes()), e);
        assert_eq!(b64::decode(e).unwrap(), p.as_bytes());
    }
    assert!(b64::decode("Zm9v!").is_none());
    assert!(b64::decode("Zg==Zg").is_none());
    assert!(b64::decode("Z").is_none());
    let all: Vec<u8> = (0..=255).collect();
    assert_eq!(b64::decode(&b64::encode(&all)).unwrap(), all);
    println!("base64: RFC 4648 §10 ok");
}

#[test]
fn ct_eq_and_rng() {
    assert!(ct_eq(b"abc", b"abc"));
    assert!(!ct_eq(b"abc", b"abd"));
    assert!(!ct_eq(b"abc", b"ab"));
    assert!(Rng::new(&[0; 31]).is_none());
    let mut a = Rng::new(&[1; 32]).unwrap();
    let mut b = Rng::new(&[1; 32]).unwrap();
    let mut c = Rng::new(&[2; 32]).unwrap();
    let (x, y, z) = (a.bytes(200), b.bytes(200), c.bytes(200));
    assert_eq!(x, y);
    assert_ne!(x, z);
    assert_ne!(a.bytes(64), x[..64]);
    // Byte frequencies of 1 MiB: every value within 15% of the mean.
    let mut f = [0u32; 256];
    for v in Rng::new(&[3; 64]).unwrap().bytes(1 << 20) {
        f[v as usize] += 1;
    }
    assert!(f.iter().all(|&n| (3480..=4710).contains(&n)), "{f:?}");
    println!("rng: deterministic from the seed, seeds differ, byte frequencies flat");
}
