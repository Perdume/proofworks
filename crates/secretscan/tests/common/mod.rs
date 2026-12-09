//! Deterministic generators of real-format secrets (checksums and key
//! arithmetic correct), of look-alikes, and of documents around them.
//!
//! Nothing checksum-valid is committed to the repository: every token is
//! made here at test time, so secret scanners and push protection never see
//! one.
#![allow(dead_code)]

use secretscan::bignum::Big;
use secretscan::check::{base62_6, crc24, crc32};
use secretscan::{Kind, Verdict};

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo + 1)
    }
    pub fn chance(&mut self, p: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }
    pub fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize]
    }
    pub fn from(&mut self, alphabet: &[u8], n: usize) -> String {
        (0..n)
            .map(|_| alphabet[self.below(alphabet.len() as u64) as usize] as char)
            .collect()
    }
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

pub const ALNUM: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
pub const B64U: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
pub const UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
pub const HEX: &[u8] = b"0123456789abcdef";

pub fn b64(data: &[u8], url: bool, pad: bool) -> String {
    let a: &[u8] = if url {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
    } else {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
    };
    let mut s = String::new();
    for ch in data.chunks(3) {
        let n = (ch[0] as u32) << 16
            | (*ch.get(1).unwrap_or(&0) as u32) << 8
            | *ch.get(2).unwrap_or(&0) as u32;
        for k in 0..=ch.len() {
            s.push(a[(n >> (18 - 6 * k) & 63) as usize] as char);
        }
        if pad {
            for _ in ch.len()..3 {
                s.push('=');
            }
        }
    }
    s
}

/// `ghp_`-style: 30 random base62 + CRC-32 in base62.
pub fn crc_token(r: &mut Rng, prefix: &str) -> String {
    let body = r.from(ALNUM, 30);
    let sum = base62_6(crc32(body.as_bytes()));
    format!("{prefix}{body}{}", std::str::from_utf8(&sum).unwrap())
}

fn polymod(v: &[u8]) -> u32 {
    const G: [u32; 5] = [
        0x3b6a_57b2,
        0x2650_8e6d,
        0x1ea1_19fa,
        0x3d42_33dd,
        0x2a14_62b3,
    ];
    let mut chk: u32 = 1;
    for &x in v {
        let b = chk >> 25;
        chk = ((chk & 0x01ff_ffff) << 5) ^ x as u32;
        for (i, g) in G.iter().enumerate() {
            if (b >> i) & 1 != 0 {
                chk ^= g;
            }
        }
    }
    chk
}

/// An age secret key: Bech32 of 32 random bytes, upper case.
pub fn age_key(r: &mut Rng) -> String {
    const CH: &[u8] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";
    let key = r.bytes(32);
    let mut vals = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for &x in &key {
        acc = (acc << 8) | x as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            vals.push(((acc >> bits) & 31) as u8);
        }
    }
    if bits > 0 {
        vals.push(((acc << (5 - bits)) & 31) as u8);
    }
    let hrp = b"age-secret-key-";
    let mut e: Vec<u8> = hrp.iter().map(|c| c >> 5).collect();
    e.push(0);
    e.extend(hrp.iter().map(|c| c & 31));
    e.extend(&vals);
    e.extend([0u8; 6]);
    let m = polymod(&e) ^ 1;
    for i in 0..6 {
        vals.push(((m >> (5 * (5 - i))) & 31) as u8);
    }
    let data: String = vals
        .iter()
        .map(|&v| CH[v as usize].to_ascii_uppercase() as char)
        .collect();
    format!("AGE-SECRET-KEY-1{data}")
}

fn field(t: u8, d: &[u8]) -> Vec<u8> {
    let mut v = vec![t];
    let mut n = d.len();
    loop {
        let b = (n & 0x7F) as u8;
        n >>= 7;
        if n == 0 {
            v.push(b);
            break;
        }
        v.push(b | 0x80);
    }
    v.extend_from_slice(d);
    v
}

fn uuid(r: &mut Rng) -> String {
    let h = r.from(HEX, 32);
    format!(
        "{}-{}-4{}-a{}-{}",
        &h[..8],
        &h[8..12],
        &h[13..16],
        &h[17..20],
        &h[20..32]
    )
}

/// A PyPI token: macaroon v2 with location, identifier, caveats, signature.
pub fn pypi_token(r: &mut Rng) -> String {
    let mut m = vec![2u8];
    m.extend(field(
        1,
        if r.chance(0.8) {
            b"pypi.org"
        } else {
            b"test.pypi.org"
        },
    ));
    m.extend(field(2, uuid(r).as_bytes()));
    m.push(0);
    for _ in 0..r.range(0, 3) {
        let cav = if r.chance(0.5) {
            "{\"permissions\": \"user\", \"version\": 1}".to_string()
        } else {
            format!("[1,[\"{}\"]]", r.from(b"abcdefghijklmnopqrstuvwxyz-", 12))
        };
        m.extend(field(2, cav.as_bytes()));
        m.push(0);
    }
    m.push(0);
    m.extend(field(6, &r.bytes(32)));
    format!("pypi-{}", b64(&m, true, false))
}

pub fn jwt(r: &mut Rng) -> String {
    let alg = r.pick(&["HS256", "RS256", "ES256", "EdDSA", "PS384"]);
    let h = if r.chance(0.5) {
        format!("{{\"alg\":\"{alg}\",\"typ\":\"JWT\"}}")
    } else {
        format!(
            "{{\"typ\":\"JWT\",\"alg\":\"{alg}\",\"kid\":\"{}\"}}",
            r.from(HEX, 16)
        )
    };
    let p = format!(
        "{{\"sub\":\"{}\",\"iat\":{},\"exp\":{},\"scope\":\"read write\"}}",
        r.from(ALNUM, 10),
        r.range(1_600_000_000, 1_800_000_000),
        r.range(1_800_000_000, 1_900_000_000)
    );
    let sig = r.bytes(if alg.starts_with("HS") { 32 } else { 64 });
    format!(
        "{}.{}.{}",
        b64(h.as_bytes(), true, false),
        b64(p.as_bytes(), true, false),
        b64(&sig, true, false)
    )
}

// ---------- keys ----------

const SMALL_PRIMES: [u32; 60] = [
    3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73, 79, 83, 89, 97,
    101, 103, 107, 109, 113, 127, 131, 137, 139, 149, 151, 157, 163, 167, 173, 179, 181, 191, 193,
    197, 199, 211, 223, 227, 229, 233, 239, 241, 251, 257, 263, 269, 271, 277, 281, 283,
];

fn rand_big(r: &mut Rng, bits: usize) -> Big {
    let mut b = r.bytes(bits.div_ceil(8));
    let extra = b.len() * 8 - bits;
    b[0] &= 0xFF >> extra;
    b[0] |= 0xC0 >> extra; // top two bits set
    Big::from_be(&b)
}

pub fn is_probable_prime(r: &mut Rng, n: &Big, rounds: usize) -> bool {
    for &p in &SMALL_PRIMES {
        if n.rem(&Big::from_u64(p as u64)).unwrap().is_zero() {
            return n == &Big::from_u64(p as u64);
        }
    }
    let n1 = n.dec().unwrap();
    let mut d = n1.clone();
    let mut s = 0;
    while !d.bit(0) {
        d = d.divrem(&Big::from_u64(2)).unwrap().0;
        s += 1;
    }
    'outer: for _ in 0..rounds {
        let a = Big::from_u64(r.range(2, 1 << 40)).rem(&n1).unwrap();
        if a.cmp(&Big::from_u64(2)).is_lt() {
            continue;
        }
        let mut x = a.modpow(&d, n);
        if x.is_one() || x == n1 {
            continue;
        }
        for _ in 1..s {
            x = x.mul(&x).rem(n).unwrap();
            if x == n1 {
                continue 'outer;
            }
        }
        return false;
    }
    true
}

pub fn prime(r: &mut Rng, bits: usize) -> Big {
    loop {
        let mut c = rand_big(r, bits);
        if !c.bit(0) {
            c = c.add(&Big::from_u64(1));
        }
        if is_probable_prime(r, &c, 12) {
            return c;
        }
    }
}

pub fn modinv(a: &Big, m: &Big) -> Big {
    let (mut or, mut rr) = (a.rem(m).unwrap(), m.clone());
    let (mut os, mut s) = (Big::from_u64(1), Big::default());
    while !rr.is_zero() {
        let (q, rem) = or.divrem(&rr).unwrap();
        or = std::mem::replace(&mut rr, rem);
        let qs = q.mul(&s).rem(m).unwrap();
        let ns = os.add(m).sub(&qs).unwrap().rem(m).unwrap();
        os = std::mem::replace(&mut s, ns);
    }
    assert!(or.is_one(), "not invertible");
    os
}

pub struct Rsa {
    pub n: Big,
    pub e: Big,
    pub d: Big,
    pub p: Big,
    pub q: Big,
    pub dp: Big,
    pub dq: Big,
    pub qi: Big,
}

pub fn rsa(r: &mut Rng, bits: usize) -> Rsa {
    let e = Big::from_u64(65537);
    loop {
        let p = prime(r, bits / 2);
        let q = prime(r, bits - bits / 2);
        if p == q {
            continue;
        }
        let (p1, q1) = (p.dec().unwrap(), q.dec().unwrap());
        if p1.rem(&e).unwrap().is_zero() || q1.rem(&e).unwrap().is_zero() {
            continue;
        }
        let phi = p1.mul(&q1);
        let d = modinv(&e, &phi);
        let dp = d.rem(&p1).unwrap();
        let dq = d.rem(&q1).unwrap();
        let qi = modinv(&q, &p);
        return Rsa {
            n: p.mul(&q),
            e,
            d,
            p,
            q,
            dp,
            dq,
            qi,
        };
    }
}

pub fn tlv(tag: u8, c: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    let n = c.len();
    if n < 0x80 {
        v.push(n as u8);
    } else {
        let bytes: Vec<u8> = n
            .to_be_bytes()
            .iter()
            .copied()
            .skip_while(|&x| x == 0)
            .collect();
        v.push(0x80 | bytes.len() as u8);
        v.extend(bytes);
    }
    v.extend_from_slice(c);
    v
}

pub fn der_int(x: &Big) -> Vec<u8> {
    let mut b = x.to_be();
    if b.is_empty() || b[0] & 0x80 != 0 {
        b.insert(0, 0);
    }
    tlv(0x02, &b)
}

pub fn pkcs1(k: &Rsa) -> Vec<u8> {
    let mut c = der_int(&Big::default());
    for x in [&k.n, &k.e, &k.d, &k.p, &k.q, &k.dp, &k.dq, &k.qi] {
        c.extend(der_int(x));
    }
    tlv(0x30, &c)
}

pub fn pkcs8_rsa(k: &Rsa) -> Vec<u8> {
    let mut c = der_int(&Big::default());
    let mut alg = tlv(
        0x06,
        &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01],
    );
    alg.extend([0x05, 0x00]);
    c.extend(tlv(0x30, &alg));
    c.extend(tlv(0x04, &pkcs1(k)));
    tlv(0x30, &c)
}

fn ssh_string(v: &mut Vec<u8>, s: &[u8]) {
    v.extend((s.len() as u32).to_be_bytes());
    v.extend_from_slice(s);
}

fn ssh_mpint(v: &mut Vec<u8>, x: &Big) {
    let mut b = x.to_be();
    if b.first().is_some_and(|&c| c & 0x80 != 0) {
        b.insert(0, 0);
    }
    ssh_string(v, &b);
}

fn openssh_wrap(r: &mut Rng, pubblob: &[u8], keypart: &[u8], comment: &str) -> Vec<u8> {
    let mut v = b"openssh-key-v1\0".to_vec();
    ssh_string(&mut v, b"none");
    ssh_string(&mut v, b"none");
    ssh_string(&mut v, b"");
    v.extend(1u32.to_be_bytes());
    ssh_string(&mut v, pubblob);
    let mut prv = Vec::new();
    let check = r.next() as u32;
    prv.extend(check.to_be_bytes());
    prv.extend(check.to_be_bytes());
    prv.extend_from_slice(keypart);
    ssh_string(&mut prv, comment.as_bytes());
    let mut i = 1u8;
    while prv.len() % 8 != 0 {
        prv.push(i);
        i += 1;
    }
    ssh_string(&mut v, &prv);
    v
}

pub fn openssh_rsa(r: &mut Rng, k: &Rsa, comment: &str) -> Vec<u8> {
    let mut pb = Vec::new();
    ssh_string(&mut pb, b"ssh-rsa");
    ssh_mpint(&mut pb, &k.e);
    ssh_mpint(&mut pb, &k.n);
    let mut kp = Vec::new();
    ssh_string(&mut kp, b"ssh-rsa");
    for x in [&k.n, &k.e, &k.d, &k.qi, &k.p, &k.q] {
        ssh_mpint(&mut kp, x);
    }
    openssh_wrap(r, &pb, &kp, comment)
}

pub fn openssh_ed25519(r: &mut Rng, comment: &str) -> Vec<u8> {
    let pk = r.bytes(32);
    let sk = r.bytes(32);
    let mut pb = Vec::new();
    ssh_string(&mut pb, b"ssh-ed25519");
    ssh_string(&mut pb, &pk);
    let mut kp = Vec::new();
    ssh_string(&mut kp, b"ssh-ed25519");
    ssh_string(&mut kp, &pk);
    let mut both = sk.clone();
    both.extend(&pk);
    ssh_string(&mut kp, &both);
    openssh_wrap(r, &pb, &kp, comment)
}

pub fn pkcs8_ed25519(r: &mut Rng) -> Vec<u8> {
    let mut c = der_int(&Big::default());
    c.extend(tlv(0x30, &tlv(0x06, &[0x2B, 0x65, 0x70])));
    c.extend(tlv(0x04, &tlv(0x04, &r.bytes(32))));
    tlv(0x30, &c)
}

pub fn sec1_p256(r: &mut Rng) -> Vec<u8> {
    let mut c = der_int(&Big::from_u64(1));
    c.extend(tlv(0x04, &r.bytes(32)));
    c.extend(tlv(
        0xA0,
        &tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07]),
    ));
    let mut pt = vec![0u8, 4];
    pt.extend(r.bytes(64));
    c.extend(tlv(0xA1, &tlv(0x03, &pt)));
    tlv(0x30, &c)
}

pub struct Dsa {
    pub p: Big,
    pub q: Big,
    pub g: Big,
    pub y: Big,
    pub x: Big,
}

pub fn dsa(r: &mut Rng) -> Dsa {
    let q = prime(r, 160);
    loop {
        let k = rand_big(r, 512 - 160);
        let k = if k.bit(0) {
            k.add(&Big::from_u64(1))
        } else {
            k
        };
        let p = k.mul(&q).add(&Big::from_u64(1));
        if !is_probable_prime(r, &p, 12) {
            continue;
        }
        let e = p.dec().unwrap().divrem(&q).unwrap().0;
        let g = Big::from_u64(2).modpow(&e, &p);
        if g.is_one() {
            continue;
        }
        let x = rand_big(r, 150);
        let y = g.modpow(&x, &p);
        return Dsa { p, q, g, y, x };
    }
}

pub fn dsa_der(k: &Dsa) -> Vec<u8> {
    let mut c = der_int(&Big::default());
    for x in [&k.p, &k.q, &k.g, &k.y, &k.x] {
        c.extend(der_int(x));
    }
    tlv(0x30, &c)
}

/// PEM text, lines of 64 (or `width`), joined by `nl` (`\n` or a literal `\\n`).
pub fn pem(label: &str, der: &[u8], nl: &str, headers: &[&str]) -> String {
    let b = b64(der, false, true);
    let mut s = format!("-----BEGIN {label}-----{nl}");
    for h in headers {
        s.push_str(h);
        s.push_str(nl);
    }
    if !headers.is_empty() {
        s.push_str(nl);
    }
    for ch in b.as_bytes().chunks(64) {
        s.push_str(std::str::from_utf8(ch).unwrap());
        s.push_str(nl);
    }
    s.push_str(&format!("-----END {label}-----"));
    s
}

pub fn pgp_block(r: &mut Rng) -> String {
    let n = r.range(200, 900) as usize;
    let data = r.bytes(n);
    let c = crc24(&data);
    let sum = b64(&[(c >> 16) as u8, (c >> 8) as u8, c as u8], false, true);
    let b = b64(&data, false, true);
    let mut s = String::from("-----BEGIN PGP PRIVATE KEY BLOCK-----\nVersion: GnuPG v2\n\n");
    for ch in b.as_bytes().chunks(64) {
        s.push_str(std::str::from_utf8(ch).unwrap());
        s.push('\n');
    }
    s.push('=');
    s.push_str(&sum);
    s.push_str("\n-----END PGP PRIVATE KEY BLOCK-----");
    s
}

// ---------- format secrets ----------

/// A real-format secret: the text, its kind and the verdict it must get.
pub struct Secret {
    pub text: String,
    pub kind: Kind,
    pub verdict: Verdict,
    pub name: &'static str,
}

fn s(text: String, kind: Kind, verdict: Verdict, name: &'static str) -> Secret {
    Secret {
        text,
        kind,
        verdict,
        name,
    }
}

/// Every token format, cheap ones (no keys).
pub const FORMATS: [&str; 30] = [
    "ghp",
    "gho",
    "ghu",
    "ghr",
    "ghs-jwt",
    "github_pat",
    "npm",
    "pypi",
    "slack-bot",
    "slack-user",
    "slack-app",
    "slack-webhook",
    "stripe-live",
    "stripe-test",
    "stripe-rk",
    "whsec",
    "openai-proj",
    "openai-legacy",
    "anthropic",
    "google",
    "gocspx",
    "aws-pair",
    "gitlab",
    "huggingface",
    "sendgrid",
    "age",
    "jwt",
    "openrouter",
    "pgp",
    "sk-generic",
];

pub fn format_secret(r: &mut Rng, name: &str) -> Secret {
    use Kind::*;
    use Verdict::*;
    match name {
        "ghp" => s(crc_token(r, "ghp_"), Github, Valid, "ghp"),
        "gho" => s(crc_token(r, "gho_"), Github, Valid, "gho"),
        "ghu" => s(crc_token(r, "ghu_"), Github, Valid, "ghu"),
        "ghr" => s(crc_token(r, "ghr_"), Github, Valid, "ghr"),
        "ghs-jwt" => s(
            format!("ghs_{}_{}", r.range(10000, 9_999_999), jwt(r)),
            Github,
            Unverifiable,
            "ghs-jwt",
        ),
        "github_pat" => s(
            format!("github_pat_{}_{}", r.from(ALNUM, 22), r.from(ALNUM, 59)),
            Github,
            Unverifiable,
            "github_pat",
        ),
        "npm" => s(crc_token(r, "npm_"), Npm, Valid, "npm"),
        "pypi" => s(pypi_token(r), Pypi, Unverifiable, "pypi"),
        "slack-bot" => s(
            format!(
                "xoxb-{}-{}-{}",
                r.range(1e9 as u64, 9e12 as u64),
                r.range(1e9 as u64, 9e12 as u64),
                r.from(ALNUM, 24)
            ),
            Slack,
            Unverifiable,
            "slack-bot",
        ),
        "slack-user" => s(
            format!(
                "xoxp-{}-{}-{}-{}",
                r.range(1e9 as u64, 9e12 as u64),
                r.range(1e9 as u64, 9e12 as u64),
                r.range(1e9 as u64, 9e12 as u64),
                r.from(HEX, 32)
            ),
            Slack,
            Unverifiable,
            "slack-user",
        ),
        "slack-app" => s(
            format!(
                "xapp-1-A{}-{}-{}",
                r.from(UPPER, 10),
                r.range(1e9 as u64, 9e12 as u64),
                r.from(HEX, 64)
            ),
            Slack,
            Unverifiable,
            "slack-app",
        ),
        "slack-webhook" => s(
            format!(
                "https://hooks.slack.com/services/T{}/B{}/{}",
                r.from(UPPER, 10),
                r.from(UPPER, 10),
                r.from(ALNUM, 24)
            ),
            SlackWebhook,
            Unverifiable,
            "slack-webhook",
        ),
        "stripe-live" => s(
            format!("sk_live_{}", {
                let n = r.pick(&[24, 99]) as usize;
                r.from(ALNUM, n)
            }),
            Stripe,
            Unverifiable,
            "stripe-live",
        ),
        "stripe-test" => s(
            format!("sk_test_{}", {
                let n = r.pick(&[24, 99]) as usize;
                r.from(ALNUM, n)
            }),
            Stripe,
            Unverifiable,
            "stripe-test",
        ),
        "stripe-rk" => s(
            format!("rk_live_{}", r.from(ALNUM, 99)),
            Stripe,
            Unverifiable,
            "stripe-rk",
        ),
        "whsec" => s(
            format!("whsec_{}", r.from(ALNUM, 32)),
            Stripe,
            Unverifiable,
            "whsec",
        ),
        "openai-proj" => s(
            format!("sk-proj-{}T3BlbkFJ{}", r.from(B64U, 74), r.from(B64U, 74)),
            Openai,
            Unverifiable,
            "openai-proj",
        ),
        "openai-legacy" => s(
            format!("sk-{}T3BlbkFJ{}", r.from(ALNUM, 20), r.from(ALNUM, 20)),
            ApiKey,
            Unverifiable,
            "openai-legacy",
        ),
        "anthropic" => s(
            format!("sk-ant-api03-{}AA", r.from(B64U, 93)),
            Anthropic,
            Unverifiable,
            "anthropic",
        ),
        "google" => s(
            format!("AIza{}", r.from(B64U, 35)),
            Google,
            Unverifiable,
            "google",
        ),
        "gocspx" => s(
            format!("GOCSPX-{}", r.from(B64U, 28)),
            Google,
            Unverifiable,
            "gocspx",
        ),
        "aws-pair" => s(
            format!("AKIA{}", r.from(UPPER, 16)),
            AwsKeyId,
            Unverifiable,
            "aws-pair",
        ),
        "gitlab" => s(
            format!("glpat-{}", r.from(B64U, 20)),
            Gitlab,
            Unverifiable,
            "gitlab",
        ),
        "huggingface" => s(
            format!(
                "hf_{}",
                r.from(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz", 34)
            ),
            Huggingface,
            Unverifiable,
            "huggingface",
        ),
        "sendgrid" => s(
            format!("SG.{}.{}", r.from(B64U, 22), r.from(B64U, 43)),
            Sendgrid,
            Unverifiable,
            "sendgrid",
        ),
        "age" => s(age_key(r), Age, Valid, "age"),
        "jwt" => s(jwt(r), Jwt, Unverifiable, "jwt"),
        "openrouter" => s(
            format!("sk-or-v1-{}", r.from(HEX, 64)),
            ApiKey,
            Unverifiable,
            "openrouter",
        ),
        "pgp" => s(pgp_block(r), PrivateKey, Valid, "pgp"),
        "sk-generic" => s(
            format!("sk-{}", r.from(HEX, 32)),
            ApiKey,
            Unverifiable,
            "sk-generic",
        ),
        _ => panic!("{name}"),
    }
}

/// Keys: slow to make (RSA, DSA), so tests make a few and reuse them.
pub fn key_secret(r: &mut Rng, which: usize, rsa_keys: &[Rsa], dsa_keys: &[Dsa]) -> Secret {
    use Kind::PrivateKey;
    use Verdict::*;
    let nl = if r.chance(0.3) { "\\n" } else { "\n" };
    let k = &rsa_keys[r.below(rsa_keys.len() as u64) as usize];
    match which % 8 {
        0 => s(
            pem("RSA PRIVATE KEY", &pkcs1(k), nl, &[]),
            PrivateKey,
            Valid,
            "rsa-pkcs1",
        ),
        1 => s(
            pem("PRIVATE KEY", &pkcs8_rsa(k), nl, &[]),
            PrivateKey,
            Valid,
            "rsa-pkcs8",
        ),
        2 => s(
            pem(
                "OPENSSH PRIVATE KEY",
                &openssh_rsa(r, k, "user@host"),
                nl,
                &[],
            ),
            PrivateKey,
            Valid,
            "rsa-openssh",
        ),
        3 => s(
            pem(
                "OPENSSH PRIVATE KEY",
                &openssh_ed25519(r, "me@laptop"),
                nl,
                &[],
            ),
            PrivateKey,
            Unverifiable,
            "ed25519-openssh",
        ),
        4 => s(
            pem("PRIVATE KEY", &pkcs8_ed25519(r), nl, &[]),
            PrivateKey,
            Unverifiable,
            "ed25519-pkcs8",
        ),
        5 => s(
            pem("EC PRIVATE KEY", &sec1_p256(r), nl, &[]),
            PrivateKey,
            Unverifiable,
            "ec-sec1",
        ),
        6 => s(
            pem(
                "DSA PRIVATE KEY",
                &dsa_der(&dsa_keys[r.below(dsa_keys.len() as u64) as usize]),
                nl,
                &[],
            ),
            PrivateKey,
            Valid,
            "dsa",
        ),
        _ => s(
            pem(
                "RSA PRIVATE KEY",
                &r.bytes(1190),
                nl,
                &[
                    "Proc-Type: 4,ENCRYPTED",
                    "DEK-Info: AES-128-CBC,0123456789ABCDEF0123456789ABCDEF",
                ],
            ),
            PrivateKey,
            Unverifiable,
            "rsa-encrypted",
        ),
    }
}

// ---------- documents ----------

const WORDS: [&str; 24] = [
    "request",
    "failed",
    "retrying",
    "connection",
    "user",
    "deploy",
    "build",
    "cache",
    "timeout",
    "배포",
    "실패",
    "다시",
    "시도",
    "설정",
    "서버",
    "로그",
    "ok",
    "warn",
    "error",
    "info",
    "upstream",
    "worker",
    "queue",
    "done",
];

pub fn filler(r: &mut Rng) -> String {
    let n = r.range(0, 8);
    let mut s = String::new();
    for _ in 0..n {
        match r.below(6) {
            0 => s.push_str(&format!("{} ", r.range(0, 99999))),
            1 => s.push_str(&format!(
                "2026-12-{:02}T{:02}:{:02}:00Z ",
                r.range(1, 28),
                r.range(0, 23),
                r.range(0, 59)
            )),
            _ => {
                s.push_str(r.pick(&WORDS));
                s.push(' ');
            }
        }
    }
    s
}

/// Put `secret` in a context: returns the document piece and the byte range
/// of the secret in it.
pub fn embed(r: &mut Rng, secret: &str, multiline: bool) -> (String, std::ops::Range<usize>) {
    let (pre, post): (String, String) = if multiline {
        match r.below(4) {
            0 => ("key: |\n".into(), "\n".into()),
            1 => ("```\n".into(), "\n```".into()),
            2 => ("cat id_key\n".into(), "\n".into()),
            _ => ("".into(), "\n".into()),
        }
    } else {
        match r.below(12) {
            0 => ("export TOKEN=\"".into(), "\"".into()),
            1 => ("  token: ".into(), "".into()),
            2 => ("{\"value\": \"".into(), "\", \"ok\": true}".into()),
            3 => ("ERROR auth failed for ".into(), " (401)".into()),
            4 => (
                "curl -H \"X-Debug: ".into(),
                "\" https://api.example.com/v1/items".into(),
            ),
            5 => (
                "설정 파일에 ".into(),
                " 값이 그대로 들어 있었습니다.".into(),
            ),
            6 => ("client = Client(key=\"".into(), "\")".into()),
            7 => ("`".into(), "`".into()),
            8 => ("value=".into(), "&next=1".into()),
            9 => ("(".into(), ")".into()),
            10 => ("'".into(), "',".into()),
            _ => ("".into(), "".into()),
        }
    };
    let s = pre.len();
    (format!("{pre}{secret}{post}"), s..s + secret.len())
}

/// A context secret: document piece, value range, kind, verdict.
pub fn context_secret(r: &mut Rng) -> (String, std::ops::Range<usize>, Kind) {
    let pw = loop {
        let p = {
            let n = r.range(8, 20) as usize;
            r.from(
                b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789!@%^*-_+",
                n,
            )
        };
        if secretscan::check::placeholder(p.as_bytes()).is_none() && !p.contains("://") {
            break p;
        }
    };
    let tok = {
        let n = r.range(24, 48) as usize;
        r.from(ALNUM, n)
    };
    let host = r.pick(&["db.internal", "10.0.3.7", "localhost", "pg.example.com"]);
    let user = r.pick(&["admin", "app", "svc_user", "postgres"]);
    let (doc, vs, kind) = match r.below(16) {
        0 => {
            let pw = pw.replace('@', "A");
            (
                format!("DATABASE_URL=postgres://{user}:{pw}@{host}:5432/app"),
                pw,
                Kind::DbPassword,
            )
        }
        1 => {
            let pw = pw.replace('@', "A");
            (
                format!(
                    "mongodb+srv://{user}:{pw}@cluster0.abcde.mongodb.net/test?retryWrites=true"
                ),
                pw,
                Kind::DbPassword,
            )
        }
        2 => {
            let pw = pw.replace('@', "A");
            (format!("redis://:{pw}@{host}:6379/0"), pw, Kind::DbPassword)
        }
        3 => {
            let pw = pw.replace('@', "A");
            (
                format!("git clone https://{user}:{pw}@git.example.com/team/repo.git"),
                pw,
                Kind::UrlPassword,
            )
        }
        4 => (format!("DB_PASSWORD={pw}"), pw, Kind::Password),
        5 => (format!("  password: \"{pw}\""), pw, Kind::Password),
        6 => (
            format!("{{\"username\": \"{user}\", \"password\": \"{pw}\"}}"),
            pw,
            Kind::Password,
        ),
        7 => (
            format!("mysql --user={user} --password={pw} -h {host}"),
            pw,
            Kind::Password,
        ),
        8 => (
            format!("Server={host};Database=app;User Id={user};Password={pw};"),
            pw,
            Kind::Password,
        ),
        9 => (format!("<password>{pw}</password>"), pw, Kind::Password),
        10 => (format!("api_key = \"{tok}\""), tok, Kind::Secret),
        11 => (format!("CLIENT_SECRET={tok}"), tok, Kind::Secret),
        12 => (
            format!("curl -H \"Authorization: Bearer {tok}\" https://api.example.com"),
            tok,
            Kind::Secret,
        ),
        13 => (
            format!(
                "Authorization: Basic {}",
                b64(format!("{user}:{pw}").as_bytes(), false, true)
            ),
            b64(format!("{user}:{pw}").as_bytes(), false, true),
            Kind::Secret,
        ),
        14 => (
            format!(
                "aws_secret_access_key = {}",
                r.from(
                    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/",
                    40
                )
            ),
            String::new(),
            Kind::AwsSecret,
        ),
        _ => (
            format!("비밀번호: {}", pw.replace([',', '"', '\''], "x")),
            String::new(),
            Kind::Password,
        ),
    };
    let vs = if vs.is_empty() {
        // value is the tail after the separator
        let p = doc.rfind([' ', ':']).unwrap() + 1;
        doc[p..].to_string()
    } else {
        vs
    };
    let at = doc.find(&vs).unwrap();
    (doc.clone(), at..at + vs.len(), kind)
}
