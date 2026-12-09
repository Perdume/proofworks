//! Deterministic look-alike secrets for fixtures, tests and the page's
//! "예시 넣어 보기" button.
//!
//! The repository never stores a string that a secret scanner (GitHub push
//! protection, gitleaks, trufflehog) would flag: fixtures are templates with
//! `{{kind:n}}` placeholders that [`expand`] turns into values here, at test
//! time. None of these values is a working credential; the GitHub and npm ones
//! carry a correct checksum, which is exactly what a checksum test needs.

use crate::engine::{base62_6, crc32};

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

fn pem(r: &mut Rng, cut: bool) -> String {
    let len = 300 + (r.next() % 900) as usize;
    let mut der = vec![0x30, 0x82, (len >> 8) as u8, len as u8];
    der.extend(r.bytes(len));
    let body = b64(&der, STD_B64, true);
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

/// One look-alike value of `kind` number `n`, or `None` for an unknown kind.
///
/// Kinds: `github` (checksum right), `github-bad` (last character changed),
/// `github-app` (`ghs_<app id>_<JWT>`), `github-pat`, `npm`, `pypi`, `slack`, `stripe`, `openai`, `anthropic`,
/// `google`, `aws-id`, `aws-secret`, `jwt`, `pem`, `pem-cut` (body cut short),
/// `pem-json` (newlines written `\n`, as in a JSON string), `password`.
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
            let mut t = checksummed("ghp_", &mut r).into_bytes();
            let last = t.len() - 1;
            let i = ALNUM.iter().position(|&c| c == t[last]).unwrap_or(0);
            t[last] = ALNUM[(i + 1) % ALNUM.len()];
            String::from_utf8(t).ok()?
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
        "pypi" => format!("pypi-AgEIcHlwaS5vcmc{}", r.urlsafe(140)),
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
            ("github", Kind::GitHub, Verdict::Valid),
            ("github-bad", Kind::GitHub, Verdict::Invalid),
            ("github-app", Kind::GitHub, Verdict::Unverifiable),
            ("github-pat", Kind::GitHubFine, Verdict::Unverifiable),
            ("npm", Kind::Npm, Verdict::Valid),
            ("pypi", Kind::PyPI, Verdict::Unverifiable),
            ("slack", Kind::Slack, Verdict::Unverifiable),
            ("stripe", Kind::Stripe, Verdict::Unverifiable),
            ("openai", Kind::OpenAI, Verdict::Unverifiable),
            ("anthropic", Kind::Anthropic, Verdict::Unverifiable),
            ("google", Kind::Google, Verdict::Unverifiable),
            ("aws-id", Kind::AwsKeyId, Verdict::Unverifiable),
            ("jwt", Kind::Jwt, Verdict::Valid),
            ("pem", Kind::PrivateKey, Verdict::Valid),
            ("pem-cut", Kind::PrivateKey, Verdict::Invalid),
            ("pem-json", Kind::PrivateKey, Verdict::Valid),
            ("password", Kind::Assignment, Verdict::Unverifiable),
        ];
        for (k, kind, verdict) in cases {
            for n in 0..200 {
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
