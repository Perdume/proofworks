//! Prefixed tokens: one data table row per provider prefix.
//!
//! A token starts at a letter or digit that does not follow another letter or
//! digit. Its body is the longest run of the rule's character class after the
//! prefix; the run end is cached per class, so the scan is linear even on
//! inputs like `pypi-pypi-pypi-…`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::check::{Crc62, b64_decode, bech32_bytes, bech32_ok, crc62_check, placeholder};
use crate::jwt;
use crate::{Cand, Kind, Verdict};

/// Character classes of token bodies.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// `A-Za-z0-9`
    Alnum,
    /// `A-Za-z0-9_`
    Word,
    /// `A-Za-z0-9-`
    Dash,
    /// `A-Za-z0-9_-` (base64url)
    B64u,
    /// `A-Za-z0-9_-.` (JWT, dotted tokens)
    B64ud,
    /// `A-Za-z0-9+/=_-` (either base64)
    B64any,
    /// `A-Z0-9`
    Upper,
    /// `A-Za-z0-9/+` (AWS secret keys)
    B64s,
}

const NCLASS: usize = 8;

#[inline]
pub fn in_class(c: u8, k: Class) -> bool {
    match k {
        Class::Alnum => c.is_ascii_alphanumeric(),
        Class::Word => c.is_ascii_alphanumeric() || c == b'_',
        Class::Dash => c.is_ascii_alphanumeric() || c == b'-',
        Class::B64u => c.is_ascii_alphanumeric() || c == b'_' || c == b'-',
        Class::B64ud => c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c == b'.',
        Class::B64any => c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=' | b'_' | b'-'),
        Class::Upper => c.is_ascii_uppercase() || c.is_ascii_digit(),
        Class::B64s => c.is_ascii_alphanumeric() || c == b'/' || c == b'+',
    }
}

/// Maximal-run ends, cached per class; dot positions for JWT parts.
pub struct Runs<'a> {
    b: &'a [u8],
    cache: [(usize, usize); NCLASS],
    dots: jwt::Dots<'a>,
    /// No JWT starts before this (inside the header of a failed attempt).
    jwt_skip: usize,
}

impl<'a> Runs<'a> {
    pub fn new(b: &'a [u8]) -> Runs<'a> {
        Runs {
            b,
            cache: [(usize::MAX, 0); NCLASS],
            dots: jwt::Dots::new(b),
            jwt_skip: 0,
        }
    }
    /// A JWT at `i` in the B64ud run ending at `e`.
    fn jwt(&mut self, i: usize, e: usize) -> Option<(usize, Result<String, &'static str>)> {
        if i < self.jwt_skip {
            return None;
        }
        self.dots.forget_before(i);
        let p = jwt::parse_at(self.b, i, e, &mut self.dots);
        match p.result {
            Some(Ok(alg)) => Some((p.end, Ok(alg))),
            r => {
                self.jwt_skip = self.jwt_skip.max(p.header_end);
                r.map(|r| (p.end, r))
            }
        }
    }
    /// End of the run of `k` starting at `p` (`p` itself when `b[p]` is not in `k`).
    pub fn end(&mut self, p: usize, k: Class) -> usize {
        let (s, e) = self.cache[k as usize];
        if s <= p && p <= e {
            return e;
        }
        if p < s && s != usize::MAX && s - p <= 64 && self.b[p..s].iter().all(|&c| in_class(c, k)) {
            self.cache[k as usize].0 = p;
            return e;
        }
        let mut q = p;
        while q < self.b.len() && in_class(self.b[q], k) {
            q += 1;
        }
        self.cache[k as usize] = (p, q);
        q
    }
}

type Out = (usize, Verdict, &'static str, String);

fn v(end: usize, verdict: Verdict, code: &'static str, why: &str) -> Option<Out> {
    Some((end, verdict, code, why.into()))
}

/// The placeholder verdict for `body`, if it is one.
fn ph(end: usize, body: &[u8]) -> Option<Out> {
    placeholder(body).map(|w| (end, Verdict::Invalid, "placeholder", String::from(w)))
}

/// GitHub classic and npm: 30 random base62 characters + CRC-32 in base62.
fn crc_token(b: &[u8], p: usize, e: usize, who: &str, longer_ok: bool) -> Option<Out> {
    let body = &b[p..e];
    let n = body.len();
    if n < 30 || (n > 36 && (!longer_ok || n > 255)) {
        return None;
    }
    if let Some(o) = ph(e, body) {
        return Some(o);
    }
    if n == 36 {
        return Some(match crc62_check(body) {
            Crc62::Ok => (
                e,
                Verdict::Valid,
                "crc32",
                format!("{who}: 끝 6자 CRC-32 체크섬 일치 (실제 발급 형식)"),
            ),
            Crc62::OneEdit(_, _) => (
                e,
                Verdict::Unverifiable,
                "one-edit",
                format!(
                    "{who}: 체크섬은 틀리지만 한 글자만 바꾸면 맞음. 오타 난 진짜 토큰은 쉽게 복원되므로 가림"
                ),
            ),
            Crc62::Bad => (
                e,
                Verdict::Invalid,
                "crc32-mismatch",
                format!("{who}: CRC-32 체크섬 불일치 (문서 예시이거나 바뀐 토큰)"),
            ),
        });
    }
    if n < 36 {
        return v(
            e,
            Verdict::Unverifiable,
            "truncated",
            "앞 30자가 있으면 체크섬으로 나머지를 다시 만들 수 있는 잘린 토큰",
        );
    }
    if longer_ok {
        return v(
            e,
            Verdict::Unverifiable,
            "format",
            "길이가 다른 GitHub 토큰 형식",
        );
    }
    None
}

/// `ghs_<app id>_<JWT>`: GitHub App installation tokens since 2026.
fn ghs_jwt(b: &[u8], runs: &mut Runs, p: usize) -> Option<Out> {
    let mut q = p;
    while q < b.len() && b[q].is_ascii_digit() {
        q += 1;
    }
    if q == p || q - p > 20 || b.get(q) != Some(&b'_') {
        return None;
    }
    let s = q + 1;
    let e = runs.end(s, Class::B64ud);
    let (end, j) = runs.jwt(s, e)?;
    let (verdict, code, why) = match j {
        Ok(alg) => (
            Verdict::Unverifiable,
            "jwt",
            format!(
                "GitHub 앱 설치 토큰 (앱 {}번, JWT alg={alg}): 서명은 오프라인 확인 불가",
                core::str::from_utf8(&b[p..q]).unwrap_or("?")
            ),
        ),
        Err(w) => (
            Verdict::Invalid,
            "jwt-structure",
            format!("GitHub 앱 토큰 모양이지만 {w}"),
        ),
    };
    Some((end, verdict, code, why))
}

/// Macaroon v2 binary (libmacaroons): version 2, optional location, identifier,
/// caveats, signature of 32 bytes, nothing after.
fn macaroon(raw: &[u8]) -> Result<(String, usize), &'static str> {
    fn varint(b: &[u8], p: &mut usize) -> Option<usize> {
        let mut n = 0usize;
        for k in 0..5 {
            let c = *b.get(*p)?;
            *p += 1;
            n |= ((c & 0x7F) as usize) << (7 * k);
            if c & 0x80 == 0 {
                return Some(n);
            }
        }
        None
    }
    // returns (field type, data); type 0 = end of section (no data)
    fn field<'a>(b: &'a [u8], p: &mut usize) -> Option<(u8, &'a [u8])> {
        let t = *b.get(*p)?;
        *p += 1;
        if t == 0 {
            return Some((0, &[]));
        }
        let n = varint(b, p)?;
        let d = b.get(*p..p.checked_add(n)?)?;
        *p += n;
        Some((t, d))
    }
    if raw.first() != Some(&2) {
        return Err("마카롱 버전 바이트가 2가 아님");
    }
    let mut p = 1;
    let err = "마카롱 구조가 중간에 끊기거나 어긋남";
    let mut loc = String::new();
    // root section: [location] identifier EOS
    let (mut t, mut d) = field(raw, &mut p).ok_or(err)?;
    if t == 1 {
        loc = String::from_utf8_lossy(d).into();
        (t, d) = field(raw, &mut p).ok_or(err)?;
    }
    if t != 2 || d.is_empty() {
        return Err("마카롱 식별자가 없음");
    }
    if field(raw, &mut p).ok_or(err)?.0 != 0 {
        return Err(err);
    }
    // caveats until an empty section
    let mut caveats = 0;
    loop {
        let (t, _) = field(raw, &mut p).ok_or(err)?;
        if t == 0 {
            break;
        }
        let mut t = t;
        if t == 1 {
            t = field(raw, &mut p).ok_or(err)?.0;
        }
        if t != 2 {
            return Err(err);
        }
        loop {
            match field(raw, &mut p).ok_or(err)?.0 {
                0 => break,
                4 | 1 => {}
                _ => return Err(err),
            }
        }
        caveats += 1;
        if caveats > 4096 {
            return Err(err);
        }
    }
    match field(raw, &mut p) {
        Some((6, s)) if s.len() == 32 && p == raw.len() => Ok((loc, caveats)),
        Some((6, _)) if p != raw.len() => Err("서명 뒤에 남는 바이트가 있음"),
        _ => Err("32바이트 서명이 없음"),
    }
}

fn pypi(b: &[u8], p: usize, e: usize) -> Option<Out> {
    let body = &b[p..e];
    if body.len() < 16 || body.len() > 64 << 10 {
        return None;
    }
    if let Some(o) = ph(e, body) {
        return Some(o);
    }
    if !body.starts_with(b"Ag") {
        return v(
            e,
            Verdict::Invalid,
            "structure",
            "PyPI 토큰은 마카롱 v2(AgE…)로 시작해야 함",
        );
    }
    let Some(raw) = b64_decode(body) else {
        return v(
            e,
            Verdict::Invalid,
            "base64",
            "PyPI 토큰 본문이 올바른 base64가 아님 (잘렸거나 바뀜)",
        );
    };
    Some(match macaroon(&raw) {
        Ok((loc, cav)) => (
            e,
            Verdict::Unverifiable,
            "macaroon",
            format!(
                "PyPI 토큰: 마카롱 구조 정상 (발급처 {loc}, 제한 조건 {cav}개). 서명은 오프라인 확인 불가"
            ),
        ),
        Err(w) => (
            e,
            Verdict::Invalid,
            "macaroon",
            format!("PyPI 토큰 모양이지만 {w} (잘렸거나 바뀜)"),
        ),
    })
}

fn age(b: &[u8], p: usize, e: usize) -> Option<Out> {
    let body = &b[p..e];
    if body.len() != 58 {
        return None;
    }
    if !body
        .iter()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return None;
    }
    let ok = bech32_ok(b"age-secret-key-", body);
    let bytes = bech32_bytes(&body[..52]);
    match (ok, bytes) {
        (Some(true), Some(k)) if k.len() == 32 => v(
            e,
            Verdict::Valid,
            "bech32",
            "age 비밀 키: Bech32 체크섬 일치",
        ),
        (Some(_), _) => v(
            e,
            Verdict::Invalid,
            "bech32-mismatch",
            "age 비밀 키 모양이지만 Bech32 체크섬 불일치 (예시이거나 바뀜)",
        ),
        (None, _) => None,
    }
}

/// Generic shape check for tokens without a checksum.
fn plain(b: &[u8], p: usize, e: usize, min: usize, max: usize, why: &str) -> Option<Out> {
    let body = &b[p..e];
    if body.len() < min || body.len() > max {
        return None;
    }
    if let Some(o) = ph(e, body) {
        return Some(o);
    }
    v(e, Verdict::Unverifiable, "format", why)
}

fn has_digit_and_letter(s: &[u8]) -> bool {
    s.iter().any(u8::is_ascii_digit) && s.iter().any(u8::is_ascii_alphabetic)
}

fn starts(b: &[u8], i: usize, pre: &[u8]) -> bool {
    b[i..].starts_with(pre)
}

/// One candidate starting at `i`, if a rule matches: `(kind, end, verdict, code, why, priority)`.
fn at(b: &[u8], i: usize, runs: &mut Runs) -> Option<(Kind, Out)> {
    let c = b[i];
    macro_rules! rule {
        ($pre:expr, $class:expr, $kind:expr, |$p:ident, $e:ident| $body:expr) => {
            if starts(b, i, $pre) {
                let $p = i + $pre.len();
                let $e = runs.end($p, $class);
                if let Some(o) = $body {
                    return Some(($kind, o));
                }
            }
        };
    }
    match c {
        b'g' => {
            rule!(b"github_pat_", Class::Word, Kind::Github, |p, e| {
                let body = &b[p..e];
                if body.len() < 40 || body.len() > 255 {
                    None
                } else if let Some(o) = ph(e, body) {
                    Some(o)
                } else if body.len() == 82 && body[22] == b'_' {
                    v(
                        e,
                        Verdict::Unverifiable,
                        "format",
                        "GitHub 세분화 토큰 (22+59자 형식 일치, 체크섬 공개 안 됨)",
                    )
                } else {
                    v(
                        e,
                        Verdict::Unverifiable,
                        "format",
                        "GitHub 세분화 토큰 (길이가 다름)",
                    )
                }
            });
            if starts(b, i, b"ghs_") {
                if let Some(o) = ghs_jwt(b, runs, i + 4) {
                    return Some((Kind::Github, o));
                }
            }
            for (pre, who) in [
                (&b"ghp_"[..], "GitHub 개인 토큰"),
                (b"gho_", "GitHub OAuth 토큰"),
                (b"ghu_", "GitHub 앱 사용자 토큰"),
                (b"ghs_", "GitHub 앱 설치 토큰(옛 형식)"),
                (b"ghr_", "GitHub 갱신 토큰"),
            ] {
                rule!(pre, Class::Alnum, Kind::Github, |p, e| {
                    if b.get(e) == Some(&b'_') && pre == b"ghs_" {
                        None
                    } else {
                        crc_token(b, p, e, who, pre == b"ghr_")
                    }
                });
            }
            for pre in [
                &b"glpat-"[..],
                b"gldt-",
                b"glrt-",
                b"glptt-",
                b"glcbt-",
                b"glimt-",
                b"gloas-",
                b"glsoat-",
                b"glft-",
                b"glagent-",
                b"glffct-",
                b"glwt-",
            ] {
                rule!(pre, Class::B64ud, Kind::Gitlab, |p, e| plain(
                    b,
                    p,
                    e,
                    20,
                    512,
                    "GitLab 토큰 (형식만 확인)"
                ));
            }
        }
        b'n' => rule!(b"npm_", Class::Alnum, Kind::Npm, |p, e| crc_token(
            b,
            p,
            e,
            "npm 토큰",
            false
        )),
        b'p' => rule!(b"pypi-", Class::B64any, Kind::Pypi, |p, e| pypi(b, p, e)),
        b'x' => {
            for pre in [
                &b"xoxe.xoxp-"[..],
                b"xoxe.xoxb-",
                b"xoxe.xapp-",
                b"xoxb-",
                b"xoxp-",
                b"xoxa-",
                b"xoxr-",
                b"xoxs-",
                b"xoxo-",
                b"xoxe-",
                b"xoxc-",
                b"xoxd-",
                b"xapp-",
                b"xwfp-",
            ] {
                rule!(pre, Class::Dash, Kind::Slack, |p, e| {
                    let body = &b[p..e];
                    if body.len() < 10 || body.len() > 512 {
                        None
                    } else if let Some(o) = ph(e, body) {
                        Some(o)
                    } else if !body.iter().any(u8::is_ascii_digit) {
                        None
                    } else {
                        v(
                            e,
                            Verdict::Unverifiable,
                            "format",
                            "Slack 토큰 (형식만 확인)",
                        )
                    }
                });
            }
        }
        b's' | b'r' => {
            for (pre, why) in [
                (&b"sk_live_"[..], "Stripe 비밀 키 (실거래)"),
                (b"rk_live_", "Stripe 제한 키 (실거래)"),
                (b"sk_test_", "Stripe 비밀 키 (테스트 환경)"),
                (b"rk_test_", "Stripe 제한 키 (테스트 환경)"),
            ] {
                rule!(pre, Class::Alnum, Kind::Stripe, |p, e| plain(
                    b, p, e, 20, 255, why
                ));
            }
            rule!(b"sk_org_", Class::Word, Kind::Stripe, |p, e| plain(
                b,
                p,
                e,
                20,
                255,
                "Stripe 조직 키"
            ));
            rule!(b"sk-ant-", Class::B64u, Kind::Anthropic, |p, e| {
                let body = &b[p..e];
                let full =
                    body.len() == 101 && body.starts_with(b"api03-") && body.ends_with(b"AA");
                plain(
                    b,
                    p,
                    e,
                    32,
                    512,
                    if full {
                        "Anthropic API 키 (api03 형식 일치)"
                    } else {
                        "Anthropic 키 (형식만 확인)"
                    },
                )
            });
            for pre in [&b"sk-proj-"[..], b"sk-svcacct-", b"sk-admin-", b"sk-None-"] {
                rule!(pre, Class::B64u, Kind::Openai, |p, e| {
                    let marker = e - p <= 512 && b[p..e].windows(8).any(|w| w == b"T3BlbkFJ");
                    plain(
                        b,
                        p,
                        e,
                        20,
                        512,
                        if marker {
                            "OpenAI 키 (T3BlbkFJ 표지 있음)"
                        } else {
                            "OpenAI 키 (형식만 확인)"
                        },
                    )
                });
            }
            rule!(b"sk-or-v1-", Class::Alnum, Kind::ApiKey, |p, e| plain(
                b,
                p,
                e,
                64,
                64,
                "OpenRouter API 키"
            ));
            // other `sk-` keys (DeepSeek, Moonshot, …): letters and digits only,
            // so slugs like `sk-hynix-…` and `task-…` are not keys
            rule!(b"sk-", Class::B64u, Kind::ApiKey, |p, e| {
                let body = &b[p..e];
                if body.len() < 32 || body.len() > 256 {
                    None
                } else if body.windows(8).any(|w| w == b"T3BlbkFJ") {
                    plain(b, p, e, 32, 256, "OpenAI 키 (옛 형식, T3BlbkFJ 표지)")
                } else if body.iter().all(u8::is_ascii_alphanumeric) && has_digit_and_letter(body) {
                    plain(
                        b,
                        p,
                        e,
                        32,
                        256,
                        "sk- 형식 API 키 (공급자 불명, 형식만 확인)",
                    )
                } else {
                    None
                }
            });
        }
        b'w' => rule!(b"whsec_", Class::Alnum, Kind::Stripe, |p, e| plain(
            b,
            p,
            e,
            24,
            128,
            "Stripe 웹훅 서명 비밀"
        )),
        b'A' => {
            rule!(b"AIza", Class::B64u, Kind::Google, |p, e| plain(
                b,
                p,
                e,
                35,
                35,
                "Google API 키 (형식만 확인)"
            ));
            for pre in [&b"AKIA"[..], b"ASIA", b"ABIA", b"ACCA"] {
                rule!(pre, Class::Upper, Kind::AwsKeyId, |p, e| {
                    let body = &b[p..e];
                    if body.len() != 16 {
                        None
                    } else if body.ends_with(b"EXAMPLE") {
                        v(
                            e,
                            Verdict::Invalid,
                            "example",
                            "AWS 문서의 예시 키 (…EXAMPLE)",
                        )
                    } else if let Some(o) = ph(e, body) {
                        Some(o)
                    } else {
                        v(
                            e,
                            Verdict::Unverifiable,
                            "format",
                            if pre == b"ASIA" {
                                "AWS 임시 액세스 키 ID"
                            } else {
                                "AWS 액세스 키 ID"
                            },
                        )
                    }
                });
            }
            rule!(b"AGE-SECRET-KEY-1", Class::Upper, Kind::Age, |p, e| age(
                b, p, e
            ));
        }
        b'G' => rule!(b"GOCSPX-", Class::B64u, Kind::Google, |p, e| plain(
            b,
            p,
            e,
            24,
            64,
            "Google OAuth 클라이언트 비밀"
        )),
        b'h' => {
            rule!(b"hf_", Class::Alnum, Kind::Huggingface, |p, e| {
                if e - p >= 30 && e - p <= 64 {
                    plain(b, p, e, 30, 64, "Hugging Face 토큰")
                } else {
                    None
                }
            });
            if starts(b, i, b"https://hooks.slack.com/") {
                let mut q = i + 24;
                for seg in [&b"services/"[..], b"workflows/", b"triggers/"] {
                    if starts(b, q, seg) {
                        q += seg.len();
                        let mut e = q;
                        while e < b.len()
                            && (b[e].is_ascii_alphanumeric() || b[e] == b'/')
                            && e - q < 256
                        {
                            e += 1;
                        }
                        while e > q && b[e - 1] == b'/' {
                            e -= 1;
                        }
                        let parts = b[q..e]
                            .split(|&c| c == b'/')
                            .filter(|s| !s.is_empty())
                            .count();
                        if parts >= 2 && e - q >= 20 {
                            let o = ph(e, &b[q..e]).unwrap_or((
                                e,
                                Verdict::Unverifiable,
                                "format",
                                "Slack 웹훅 주소 (아는 사람은 누구나 메시지를 보낼 수 있음)".into(),
                            ));
                            return Some((Kind::SlackWebhook, o));
                        }
                    }
                }
            }
        }
        b'S' => rule!(b"SG.", Class::B64ud, Kind::Sendgrid, |p, e| {
            let body = &b[p..e];
            if body.len() == 66
                && body[22] == b'.'
                && body.iter().filter(|&&c| c == b'.').count() == 1
            {
                plain(b, p, e, 66, 66, "SendGrid API 키 (형식 일치)")
            } else {
                None
            }
        }),
        b'e' if starts(b, i, b"eyJ") => {
            let e = runs.end(i, Class::B64ud);
            if let Some((end, j)) = runs.jwt(i, e) {
                return Some((
                    Kind::Jwt,
                    match j {
                        Ok(alg) => (
                            end,
                            Verdict::Unverifiable,
                            "jwt",
                            format!("JWT (alg={alg}): 구조 정상, 서명은 오프라인 확인 불가"),
                        ),
                        Err(w) => (
                            end,
                            Verdict::Invalid,
                            "jwt-structure",
                            format!("JWT 모양이지만 {w}"),
                        ),
                    },
                ));
            }
        }
        _ => {}
    }
    None
}

/// An AWS secret access key near a key ID: the first run of exactly 40
/// base64 characters (mixed case) within 320 bytes after it.
fn aws_secret_after(b: &[u8], from: usize, runs: &mut Runs) -> Option<(usize, usize)> {
    let lim = (from + 320).min(b.len());
    let mut i = from;
    while i < lim {
        if in_class(b[i], Class::B64s) && (i == 0 || !in_class(b[i - 1], Class::B64s)) {
            let e = runs.end(i, Class::B64s);
            if e - i == 40 && b.get(e) != Some(&b'=') {
                let s = &b[i..e];
                if s.iter().any(u8::is_ascii_lowercase) && s.iter().any(u8::is_ascii_uppercase) {
                    return Some((i, e));
                }
            }
            i = e.max(i + 1);
        } else {
            i += 1;
        }
    }
    None
}

/// Values published in official documentation as examples. Written split
/// with `concat!` so secret scanners reading this source do not flag them.
const EXAMPLES: [&str; 3] = [
    // Stripe API reference, test-mode secret key shown to every reader
    concat!("sk_test_", "4eC39HqLyjWDarjtT1zdp7dc"),
    // jwt.io default token (secret `your-256-bit-secret`)
    concat!(
        "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.",
        "eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiaWF0IjoxNTE2MjM5MDIyfQ.",
        "SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c"
    ),
    // GitHub docs example fine-grained token shape
    concat!(
        "github_pat_",
        "11ABCDEFG0123456789_abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789ab"
    ),
];

/// After a run came out Invalid as a PyPI token, how many of the `pypi-Ag…`
/// starts inside it are checked in full. The body of a PyPI token is read to
/// the end of its run, so checking every start of a run built for it would be
/// quadratic; the start after the last checked one is reported Unverifiable
/// instead: hidden, not passed unchecked.
const PYPI_TRIES: u8 = 4;

/// Find every prefixed token and JWT.
pub fn scan(text: &str, out: &mut Vec<Cand>) {
    let b = text.as_bytes();
    let mut runs = Runs::new(b);
    // a second cache for the AWS look-ahead, which runs ahead of the main scan
    let mut ahead = Runs::new(b);
    let mut i = 0;
    let mut aws_done = 0usize;
    // the end of a run that came out Invalid as a PyPI token, and the full
    // checks left for the starts inside it
    let mut pypi_until = 0usize;
    let mut pypi_tries = 0u8;
    while i < b.len() {
        let c = b[i];
        if !c.is_ascii_alphanumeric() || (i > 0 && b[i - 1].is_ascii_alphanumeric()) {
            i += 1;
            continue;
        }
        if i < pypi_until && starts(b, i, b"pypi-") {
            // Inside a run that is no PyPI token from its start, as in
            // `pypi-token=pypi-Ag…`: only what begins as a macaroon can be
            // one from here.
            if !starts(b, i + 5, b"Ag") {
                i += 1;
                continue;
            }
            if pypi_tries == 0 {
                out.push(Cand {
                    start: i,
                    end: pypi_until,
                    kind: Kind::Pypi,
                    verdict: Verdict::Unverifiable,
                    code: "format",
                    why: String::from(
                        "PyPI 토큰 모양이 한 덩어리에 여러 번 겹쳐 있어 끝까지 확인하지 않음 (그래도 가림)",
                    ),
                    prio: 90,
                });
                i = pypi_until;
                continue;
            }
            pypi_tries -= 1;
        }
        if let Some((kind, (end, mut verdict, mut code, mut why))) = at(b, i, &mut runs) {
            if EXAMPLES.iter().any(|e| e.as_bytes() == &b[i..end]) {
                (verdict, code, why) = (
                    Verdict::Invalid,
                    "example",
                    String::from("공식 문서에 실린 예시 값"),
                );
            }
            out.push(Cand {
                start: i,
                end,
                kind,
                verdict,
                code,
                why,
                prio: if kind == Kind::Jwt {
                    95
                } else if kind == Kind::ApiKey {
                    80
                } else {
                    90
                },
            });
            if kind == Kind::AwsKeyId && end >= aws_done {
                if let Some((s, e)) = aws_secret_after(b, end, &mut ahead) {
                    let body = &b[s..e];
                    let (verdict, code, why) = if body.ends_with(b"EXAMPLEKEY") {
                        (
                            Verdict::Invalid,
                            "example",
                            String::from("AWS 문서의 예시 비밀 키 (…EXAMPLEKEY)"),
                        )
                    } else if let Some(w) = placeholder(body) {
                        (Verdict::Invalid, "placeholder", String::from(w))
                    } else {
                        (
                            Verdict::Unverifiable,
                            "near-key-id",
                            String::from("AWS 액세스 키 ID 가까이에 있는 40자 비밀 키"),
                        )
                    };
                    out.push(Cand {
                        start: s,
                        end: e,
                        kind: Kind::AwsSecret,
                        verdict,
                        code,
                        why,
                        prio: 70,
                    });
                    aws_done = e;
                }
            }
            if verdict == Verdict::Invalid {
                // An Invalid candidate says that its own text is no secret,
                // not that nothing inside it is one: `pypi-upload-token=ghp_…`
                // is no PyPI token and holds a GitHub token. The scan goes on
                // inside it; a secret that begins there is kept (see
                // `resolve`).
                if kind == Kind::Pypi && i >= pypi_until {
                    pypi_until = end;
                    pypi_tries = PYPI_TRIES;
                }
                i += 1;
            } else {
                i = end.max(i + 1);
            }
        } else {
            i += 1;
        }
    }
}
