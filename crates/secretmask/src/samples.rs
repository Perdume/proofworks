//! Deterministic look-alike secrets for fixtures, tests and the page's
//! "예시 넣어 보기" button.
//!
//! The repository never stores a string that a secret scanner (GitHub push
//! protection, gitleaks, trufflehog) would flag: fixtures are templates with
//! `{{kind:n}}` placeholders that [`expand`] turns into values here, at test
//! time. None of these values is a working credential; the GitHub and npm ones
//! carry a correct checksum, which is exactly what a checksum test needs.

use crate::engine::{base62_6, crc32};
use secretscan::bignum::Big;

const ALNUM: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const URLSAFE: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_-";
const B64STD: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz+/";
const B32: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const PW: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!^";

/// splitmix64.
struct Rng(u64);
impl Rng {
    fn new(kind: &str, n: u64) -> Rng {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in kind.bytes() {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
        Rng(h ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn pick(&mut self, alphabet: &[u8], n: usize) -> String {
        (0..n)
            .map(|_| alphabet[(self.next() % alphabet.len() as u64) as usize] as char)
            .collect()
    }
    /// Never ends in `-` or `_`, so a word scanner sees the whole value.
    fn urlsafe(&mut self, n: usize) -> String {
        let mut s = self.pick(URLSAFE, n - 1);
        s.push_str(&self.pick(ALNUM, 1));
        s
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

fn b64(data: &[u8], alphabet: &[u8], pad: bool) -> String {
    let mut s = String::with_capacity(data.len() * 4 / 3 + 4);
    for c in data.chunks(3) {
        let v = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..=c.len() {
            s.push(alphabet[(v >> (18 - 6 * k) & 63) as usize] as char);
        }
        if pad {
            for _ in c.len()..3 {
                s.push('=');
            }
        }
    }
    s
}

fn checksummed(prefix: &str, r: &mut Rng) -> String {
    let body = r.pick(ALNUM, 30);
    let c = base62_6(crc32(body.as_bytes()));
    format!("{prefix}{body}{}", std::str::from_utf8(&c).unwrap_or(""))
}

// ------------------------------------------------------------------ keys

/// `x mod m` for a small `m`.
fn small_mod(x: &Big, m: u32) -> u32 {
    let mut r = 0u64;
    for &w in x.0.iter().rev() {
        r = ((r << 32) | w as u64) % m as u64;
    }
    r as u32
}

/// The odd primes below 2000, for trial division.
fn small_primes() -> Vec<u32> {
    (3..2000u32)
        .step_by(2)
        .filter(|&n| {
            (3..)
                .step_by(2)
                .take_while(|d| d * d <= n)
                .all(|d| n % d != 0)
        })
        .collect()
}

/// Miller-Rabin with `rounds` random bases (`n` odd, larger than 2^64).
fn probable_prime(n: &Big, r: &mut Rng, rounds: usize) -> bool {
    let two = Big::from_u64(2);
    let Some(n1) = n.dec() else { return false };
    let (mut d, mut s) = (n1.clone(), 0);
    while !d.bit(0) {
        d = d.divrem(&two).map(|x| x.0).unwrap_or_default();
        s += 1;
    }
    'round: for _ in 0..rounds {
        let a = Big::from_u64(2 + r.next() % (u64::MAX / 2));
        let mut x = a.modpow(&d, n);
        if x.is_one() || x == n1 {
            continue;
        }
        for _ in 1..s {
            x = x.mul(&x).rem(n).unwrap_or_default();
            if x == n1 {
                continue 'round;
            }
        }
        return false;
    }
    true
}

/// A random prime of exactly `bits` bits (top two bits set, so the product of
/// two has exactly `2 * bits`), with `p - 1` prime to 65537.
fn prime(r: &mut Rng, bits: usize, small: &[u32]) -> Big {
    loop {
        let mut b = r.bytes(bits / 8);
        b[0] |= 0xC0;
        let last = b.len() - 1;
        b[last] |= 1;
        let n = Big::from_be(&b);
        if small.iter().any(|&p| small_mod(&n, p) == 0) || small_mod(&n, 65537) == 1 {
            continue;
        }
        if probable_prime(&n, r, 12) {
            return n;
        }
    }
}

/// `a⁻¹ mod m` (extended Euclid, coefficients kept in `[0, m)`).
fn modinv(a: &Big, m: &Big) -> Option<Big> {
    let (mut r0, mut r1) = (m.clone(), a.rem(m)?);
    let (mut t0, mut t1) = (Big::default(), Big::from_u64(1));
    while !r1.is_zero() {
        let (q, r2) = r0.divrem(&r1)?;
        let qt = q.mul(&t1).rem(m)?;
        let t2 = if t0 >= qt {
            t0.sub(&qt)?
        } else {
            t0.add(m).sub(&qt)?
        };
        (r0, r1, t0, t1) = (r1, r2, t1, t2);
    }
    r0.is_one().then_some(t0)
}

/// DER type-length-value.
fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    let n = body.len();
    if n < 0x80 {
        v.push(n as u8);
    } else if n < 0x100 {
        v.extend([0x81, n as u8]);
    } else {
        v.extend([0x82, (n >> 8) as u8, n as u8]);
    }
    v.extend_from_slice(body);
    v
}

/// DER INTEGER of a non-negative number.
fn der_int(x: &Big) -> Vec<u8> {
    let mut b: Vec<u8> = x.to_be().into_iter().skip_while(|&c| c == 0).collect();
    if b.first().is_none_or(|&c| c & 0x80 != 0) {
        b.insert(0, 0);
    }
    tlv(0x02, &b)
}

/// A 512-bit RSA key in PKCS#8 DER whose numbers all agree (n = p·q,
/// e·d ≡ 1, CRT values), so the engine's key arithmetic accepts it. Too short
/// to protect anything, which is fine for a sample.
fn rsa_pkcs8(r: &mut Rng) -> Vec<u8> {
    let small = small_primes();
    let e = Big::from_u64(65537);
    loop {
        let (a, b) = (prime(r, 256, &small), prime(r, 256, &small));
        if a == b {
            continue;
        }
        let (p, q) = if a > b { (a, b) } else { (b, a) };
        let (Some(p1), Some(q1)) = (p.dec(), q.dec()) else {
            continue;
        };
        let n = p.mul(&q);
        let (Some(d), Some(qi)) = (modinv(&e, &p1.mul(&q1)), modinv(&q, &p)) else {
            continue;
        };
        let (Some(dp), Some(dq)) = (d.rem(&p1), d.rem(&q1)) else {
            continue;
        };
        let mut k = vec![0x02, 0x01, 0x00];
        for x in [&n, &e, &d, &p, &q, &dp, &dq, &qi] {
            k.extend(der_int(x));
        }
        let mut body = vec![0x02, 0x01, 0x00];
        // AlgorithmIdentifier { rsaEncryption, NULL }
        body.extend(tlv(
            0x30,
            &[
                0x06, 0x09, 0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01, 0x05, 0x00,
            ],
        ));
        body.extend(tlv(0x04, &tlv(0x30, &k)));
        return tlv(0x30, &body);
    }
}

/// A PEM private key block; `cut` keeps two lines of the body and `...`.
fn pem(r: &mut Rng, cut: bool) -> String {
    let body = b64(&rsa_pkcs8(r), STD_B64, true);
    let mut s = String::from("-----BEGIN PRIVATE KEY-----\n");
    let lines: Vec<&str> = body
        .as_bytes()
        .chunks(64)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect();
    let keep = if cut { 2 } else { lines.len() };
    for l in &lines[..keep] {
        s.push_str(l);
        s.push('\n');
    }
    if cut {
        s.push_str("...\n");
    }
    s.push_str("-----END PRIVATE KEY-----");
    s
}

/// A PyPI token: a macaroon v2 (location, identifier, caveats, signature).
fn pypi(r: &mut Rng, n: u64) -> String {
    fn field(t: u8, d: &[u8]) -> Vec<u8> {
        let mut v = vec![t];
        let mut len = d.len();
        while len >= 0x80 {
            v.push(len as u8 | 0x80);
            len >>= 7;
        }
        v.push(len as u8);
        v.extend_from_slice(d);
        v
    }
    let id = format!("{:016x}{:016x}", r.next(), r.next());
    let mut m = vec![2u8];
    m.extend(field(1, b"pypi.org"));
    m.extend(field(2, id.as_bytes()));
    m.push(0);
    let cav = format!("{{\"version\": 1, \"permissions\": {{\"projects\": [\"demo-{n}\"]}}}}");
    m.extend(field(2, cav.as_bytes()));
    m.push(0);
    m.push(0);
    m.extend(field(6, &r.bytes(32)));
    format!("pypi-{}", b64(&m, URLSAFE_B64, false))
}

/// One look-alike value of `kind` number `n`, or `None` for an unknown kind.
///
/// Kinds: `github` (checksum right), `github-bad` (checksum made up),
/// `github-app` (`ghs_<app id>_<JWT>`), `github-pat`, `npm`, `pypi`, `slack`, `stripe`, `openai`, `anthropic`,
/// `google`, `aws-id`, `aws-secret`, `jwt`, `pem` (a 512-bit RSA key whose
/// numbers agree), `pem-cut` (body cut short),
/// `pem-json` (newlines written `\n`, as in a JSON string), `pem-quote`,
/// `pem-diff`, `pem-log` (the same key with `> `, `+` or `web-1  | ` before
/// every line), `password`.
pub fn sample(kind: &str, n: u64) -> Option<String> {
    let mut r = Rng::new(
        kind.trim_end_matches("-bad")
            .trim_end_matches("-cut")
            .trim_end_matches("-json"),
        n,
    );
    Some(match kind {
        "github" => checksummed("ghp_", &mut r),
        "github-bad" => {
            // a made-up checksum: far from any real token (one changed
            // character would read as a typo of a real one and stay masked)
            let good = checksummed("ghp_", &mut r);
            let mut bad = format!("{}{}", &good[..34], r.pick(ALNUM, 6));
            while bad == good {
                bad = format!("{}{}", &good[..34], r.pick(ALNUM, 6));
            }
            bad
        }
        "github-app" => {
            let h = b64(br#"{"alg":"RS256","typ":"JWT"}"#, URLSAFE_B64, false);
            let p = format!(
                r#"{{"iss":"{}","iat":{}}}"#,
                100_000 + n,
                1_760_000_000 + r.next() % 50_000_000
            );
            let sig = b64(&r.bytes(256), URLSAFE_B64, false);
            format!(
                "ghs_{}_{h}.{}.{sig}",
                100_000 + n,
                b64(p.as_bytes(), URLSAFE_B64, false)
            )
        }
        "github-pat" => format!("github_pat_{}_{}", r.pick(ALNUM, 22), r.pick(ALNUM, 59)),
        "npm" => checksummed("npm_", &mut r),
        "pypi" => pypi(&mut r, n),
        "slack" => format!(
            "xoxb-{}-{}-{}",
            r.pick(b"0123456789", 12),
            r.pick(b"0123456789", 13),
            r.pick(ALNUM, 24)
        ),
        "stripe" => format!("sk_live_{}", r.pick(ALNUM, 48)),
        "openai" => format!("sk-proj-{}", r.urlsafe(124)),
        "anthropic" => format!("sk-ant-api03-{}AA", r.urlsafe(93)),
        "google" => format!("AIza{}", r.urlsafe(35)),
        "aws-id" => format!("AKIA{}", r.pick(B32, 16)),
        "aws-secret" => r.pick(B64STD, 40),
        "jwt" => {
            let h = b64(br#"{"alg":"HS256","typ":"JWT"}"#, URLSAFE_B64, false);
            let p = format!(
                r#"{{"sub":"user-{n}","iat":{}}}"#,
                1_700_000_000 + r.next() % 50_000_000
            );
            let sig = b64(&r.bytes(32), URLSAFE_B64, false);
            format!("{h}.{}.{sig}", b64(p.as_bytes(), URLSAFE_B64, false))
        }
        "pem" => pem(&mut r, false),
        "pem-json" => {
            let mut r = Rng::new("pem", n);
            pem(&mut r, false).replace('\n', "\\n") + "\\n"
        }
        "pem-cut" => pem(&mut r, true),
        // the same key as it reaches a chat: quoted in a mail reply, in the
        // added lines of a diff, behind a container log's prefix
        "pem-quote" | "pem-diff" | "pem-log" => {
            let prefix = match kind {
                "pem-quote" => "> ",
                "pem-diff" => "+",
                _ => "web-1  | ",
            };
            let mut r = Rng::new("pem", n);
            let key = pem(&mut r, false);
            let lines: Vec<String> = key.lines().map(|l| format!("{prefix}{l}")).collect();
            lines.join("\n")
        }
        "password" => r.pick(PW, 16),
        _ => return None,
    })
}

const URLSAFE_B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const STD_B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Replace every `{{kind:n}}` in `template` with [`sample`]`(kind, n)`.
/// Unknown kinds and malformed placeholders stay as they are.
pub fn expand(template: &str) -> String {
    let mut out = String::with_capacity(template.len() + 256);
    let mut rest = template;
    while let Some(a) = rest.find("{{") {
        out.push_str(&rest[..a]);
        let after = &rest[a + 2..];
        let got = after.find("}}").and_then(|z| {
            let inner = &after[..z];
            let (k, n) = inner.split_once(':')?;
            Some((sample(k, n.parse().ok()?)?, z))
        });
        match got {
            Some((v, z)) => {
                out.push_str(&v);
                rest = &after[z + 2..];
            }
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The `({{kind:n}}, value)` pairs of a template, each placeholder once.
pub fn pairs(template: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = Vec::new();
    let mut rest = template;
    while let Some(a) = rest.find("{{") {
        let after = &rest[a + 2..];
        let Some(z) = after.find("}}") else { break };
        let ph = &rest[a..a + 2 + z + 2];
        let val = expand(ph);
        if val != ph && !v.iter().any(|(p, _)| p == ph) {
            v.push((ph.to_string(), val));
        }
        rest = &after[z + 2..];
    }
    v
}

/// The inverse of [`expand`] on a text derived from it: every value of
/// `pairs` (longest first) turned back into its placeholder, so recorded
/// outputs hold no look-alike secret either.
pub fn templatize(text: &str, pairs: &[(String, String)]) -> String {
    let mut p: Vec<&(String, String)> = pairs.iter().collect();
    p.sort_by_key(|x| std::cmp::Reverse(x.1.len()));
    let mut t = text.to_string();
    for (ph, val) in p {
        t = t.replace(val.as_str(), ph);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Kind, Verdict, scan};

    #[test]
    fn every_sample_is_found_with_its_expected_verdict() {
        let cases: [(&str, Kind, Verdict); 17] = [
            ("github", Kind::Github, Verdict::Valid),
            ("github-bad", Kind::Github, Verdict::Invalid),
            ("github-app", Kind::Github, Verdict::Unverifiable),
            ("github-pat", Kind::Github, Verdict::Unverifiable),
            ("npm", Kind::Npm, Verdict::Valid),
            ("pypi", Kind::Pypi, Verdict::Unverifiable),
            ("slack", Kind::Slack, Verdict::Unverifiable),
            ("stripe", Kind::Stripe, Verdict::Unverifiable),
            ("openai", Kind::Openai, Verdict::Unverifiable),
            ("anthropic", Kind::Anthropic, Verdict::Unverifiable),
            ("google", Kind::Google, Verdict::Unverifiable),
            ("aws-id", Kind::AwsKeyId, Verdict::Unverifiable),
            ("jwt", Kind::Jwt, Verdict::Unverifiable),
            ("pem", Kind::PrivateKey, Verdict::Valid),
            ("pem-cut", Kind::PrivateKey, Verdict::Invalid),
            ("pem-json", Kind::PrivateKey, Verdict::Valid),
            ("password", Kind::Password, Verdict::Unverifiable),
        ];
        for (k, kind, verdict) in cases {
            // keys take a few milliseconds each in a debug build
            let count = if k.starts_with("pem") { 12 } else { 200 };
            for n in 0..count {
                let v = sample(k, n).unwrap();
                let text = match k {
                    "password" => format!("password=\"{v}\"\n"),
                    "pem-json" => format!("{{\"private_key\": \"{v}\"}}\n"),
                    _ => format!("x {v} y\n"),
                };
                let f = scan(&text);
                assert_eq!(f.len(), 1, "{k} {n}: {text} {f:?}");
                assert_eq!(
                    (f[0].kind, f[0].verdict),
                    (kind, verdict),
                    "{k} {n}: {text} {:?}",
                    f[0].why
                );
                let want = if k == "pem-json" {
                    v.trim_end_matches("\\n")
                } else {
                    v.as_str()
                };
                assert_eq!(&text[f[0].span.clone()], want, "{k} {n}");
            }
        }
    }

    #[test]
    fn expand_leaves_unknown_placeholders() {
        assert_eq!(
            expand("a {{nope:1}} {{github:x}} {{ b"),
            "a {{nope:1}} {{github:x}} {{ b"
        );
        assert!(expand("t={{github:1}}").starts_with("t=ghp_"));
        assert_eq!(expand("{{github:1}}"), expand("{{github:1}}"));
    }
}
