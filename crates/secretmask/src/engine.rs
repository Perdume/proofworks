//! Stand-in for the `secretscan` engine (R2-13), written to its API contract.
//!
//! secretmask was built before its engine merged. The contract it codes
//! against is the one in the R2-13 brief:
//!
//! - [`scan`]`(text) -> Vec<Finding { span, kind, verdict, why }>`
//! - [`mask`]`(text, findings, mode) -> (String, Map)`
//! - [`restore`]`(text, map)`
//!
//! plus two extensions in the shape `kpii` already has, which the product
//! needs: [`mask_with`] continues an earlier map (one map per session, so an
//! answer about an earlier text still restores) and returns the replacement
//! spans; [`restore`] reports how many tokens it replaced and which token-like
//! texts it did not know.
//!
//! The detectors here are deliberately few and simple. The real engine owns
//! formats, checksums, corpora and gates; when it merges this file becomes a
//! thin adapter over it and nothing else in the crate changes, because no other
//! file names a detector.

use std::fmt::Write as _;
use std::ops::Range;

/// What a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// GitHub classic token `ghp_`/`gho_`/`ghu_`/`ghs_`/`ghr_` (CRC-32 checksum).
    GitHub,
    /// GitHub fine-grained token `github_pat_`.
    GitHubFine,
    /// npm token `npm_`.
    Npm,
    /// PyPI token `pypi-` (a macaroon).
    PyPI,
    /// Slack token `xox?-`.
    Slack,
    /// Stripe live key `sk_live_` / `rk_live_`.
    Stripe,
    /// OpenAI key `sk-proj-` / `sk-`.
    OpenAI,
    /// Anthropic key `sk-ant-`.
    Anthropic,
    /// Google API key `AIza`.
    Google,
    /// AWS access key ID `AKIA` / `ASIA`.
    AwsKeyId,
    /// AWS secret access key (40 characters, named).
    AwsSecret,
    /// JSON Web Token.
    Jwt,
    /// PEM private key block.
    PrivateKey,
    /// The password in `scheme://user:password@host`.
    UrlPassword,
    /// The value of a `password` / `secret` / `token` / `api_key` setting.
    Assignment,
}

impl Kind {
    /// Every kind, in display order.
    pub const ALL: [Kind; 15] = [
        Kind::GitHub,
        Kind::GitHubFine,
        Kind::Npm,
        Kind::PyPI,
        Kind::Slack,
        Kind::Stripe,
        Kind::OpenAI,
        Kind::Anthropic,
        Kind::Google,
        Kind::AwsKeyId,
        Kind::AwsSecret,
        Kind::Jwt,
        Kind::PrivateKey,
        Kind::UrlPassword,
        Kind::Assignment,
    ];

    /// Stable id used in JSON and on the command line.
    pub fn id(self) -> &'static str {
        match self {
            Kind::GitHub => "github",
            Kind::GitHubFine => "github-pat",
            Kind::Npm => "npm",
            Kind::PyPI => "pypi",
            Kind::Slack => "slack",
            Kind::Stripe => "stripe",
            Kind::OpenAI => "openai",
            Kind::Anthropic => "anthropic",
            Kind::Google => "google",
            Kind::AwsKeyId => "aws-key-id",
            Kind::AwsSecret => "aws-secret",
            Kind::Jwt => "jwt",
            Kind::PrivateKey => "private-key",
            Kind::UrlPassword => "url-password",
            Kind::Assignment => "secret-value",
        }
    }

    /// Parse [`Kind::id`].
    pub fn from_id(s: &str) -> Option<Kind> {
        Kind::ALL.iter().copied().find(|k| k.id() == s)
    }

    /// Name shown to people (Korean).
    pub fn label(self) -> &'static str {
        match self {
            Kind::GitHub => "GitHub 토큰",
            Kind::GitHubFine => "GitHub 세분화 토큰",
            Kind::Npm => "npm 토큰",
            Kind::PyPI => "PyPI 토큰",
            Kind::Slack => "Slack 토큰",
            Kind::Stripe => "Stripe 키",
            Kind::OpenAI => "OpenAI 키",
            Kind::Anthropic => "Anthropic 키",
            Kind::Google => "Google API 키",
            Kind::AwsKeyId => "AWS 액세스 키 ID",
            Kind::AwsSecret => "AWS 비밀 액세스 키",
            Kind::Jwt => "JWT",
            Kind::PrivateKey => "개인 키(PEM)",
            Kind::UrlPassword => "주소 속 비밀번호",
            Kind::Assignment => "비밀번호·토큰 값",
        }
    }

    /// The label inside a pseudonym token: `[GITHUB_TOKEN_1]`.
    pub fn token_label(self) -> &'static str {
        match self {
            Kind::GitHub => "GITHUB_TOKEN",
            Kind::GitHubFine => "GITHUB_PAT",
            Kind::Npm => "NPM_TOKEN",
            Kind::PyPI => "PYPI_TOKEN",
            Kind::Slack => "SLACK_TOKEN",
            Kind::Stripe => "STRIPE_KEY",
            Kind::OpenAI => "OPENAI_KEY",
            Kind::Anthropic => "ANTHROPIC_KEY",
            Kind::Google => "GOOGLE_API_KEY",
            Kind::AwsKeyId => "AWS_ACCESS_KEY_ID",
            Kind::AwsSecret => "AWS_SECRET_KEY",
            Kind::Jwt => "JWT",
            Kind::PrivateKey => "PRIVATE_KEY",
            Kind::UrlPassword => "URL_PASSWORD",
            Kind::Assignment => "SECRET",
        }
    }

    fn from_token_label(s: &[u8]) -> Option<Kind> {
        Kind::ALL
            .iter()
            .copied()
            .find(|k| k.token_label().as_bytes() == s)
    }

    /// Overlap priority: a specific format beats a generic one.
    fn priority(self) -> u8 {
        match self {
            Kind::Assignment => 0,
            Kind::UrlPassword => 1,
            Kind::AwsSecret | Kind::Jwt => 2,
            _ => 3,
        }
    }
}

/// Is it likely real?
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// The checksum or structure says it is a real-form secret.
    Valid,
    /// The checksum or structure says it is not: a documentation example, a
    /// placeholder, a truncated or edited value.
    Invalid,
    /// The format matches and nothing more can be checked offline.
    Unverifiable,
}

impl Verdict {
    /// `valid`, `invalid`, `unverifiable`.
    pub fn id(self) -> &'static str {
        match self {
            Verdict::Valid => "valid",
            Verdict::Invalid => "invalid",
            Verdict::Unverifiable => "unverifiable",
        }
    }
    /// Parse [`Verdict::id`].
    pub fn from_id(s: &str) -> Option<Verdict> {
        match s {
            "valid" => Some(Verdict::Valid),
            "invalid" => Some(Verdict::Invalid),
            "unverifiable" => Some(Verdict::Unverifiable),
            _ => None,
        }
    }
}

/// One finding: a byte range of the scanned text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Byte range (on char boundaries; secrets are ASCII).
    pub span: Range<usize>,
    /// What it is.
    pub kind: Kind,
    /// Real-form, example, or cannot tell.
    pub verdict: Verdict,
    /// Why, in a sentence (Korean).
    pub why: String,
}

// ------------------------------------------------------------------ checksums

const B62: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

const fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}
static CRC: [u32; 256] = crc_table();

/// CRC-32 (IEEE 802.3, the one in zlib and zip).
pub fn crc32(b: &[u8]) -> u32 {
    let mut c = !0u32;
    for &x in b {
        c = CRC[((c ^ x as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// `n` in base 62 (`0-9A-Za-z`), six digits, zero-padded.
pub fn base62_6(mut n: u32) -> [u8; 6] {
    let mut out = [b'0'; 6];
    for o in out.iter_mut().rev() {
        *o = B62[(n % 62) as usize];
        n /= 62;
    }
    out
}

/// The 30-character body + 6-character CRC-32 checksum of GitHub classic tokens.
fn checksum_ok(body36: &[u8]) -> bool {
    body36.len() == 36 && base62_6(crc32(&body36[..30])) == body36[30..]
}

// ------------------------------------------------------------------ helpers

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-'
}
fn alnum(s: &[u8]) -> bool {
    s.iter().all(u8::is_ascii_alphanumeric)
}
fn contains_ci(hay: &[u8], needle: &str) -> bool {
    let n = needle.as_bytes();
    hay.len() >= n.len() && hay.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

/// A documentation example or a placeholder rather than a value. Words are six
/// letters or more so that a random key almost never contains one by chance
/// (31 positions x (2/62)^6 is about 3.5e-8 per word).
fn placeholder(v: &[u8]) -> Option<&'static str> {
    const WORDS: [&str; 9] = [
        "example",
        "xxxxxx",
        "placeholder",
        "redacted",
        "changeme",
        "replace",
        "dummy_",
        "<your",
        "your_",
    ];
    if WORDS.iter().any(|w| contains_ci(v, w)) {
        return Some("문서 예시나 자리 표시 값이에요");
    }
    if v.windows(3).any(|w| w == b"..." || w == b"***") {
        return Some("줄였거나 가린 예시 값이에요");
    }
    let mut seen = [false; 256];
    let mut distinct = 0;
    for &c in v {
        if !seen[c as usize] {
            seen[c as usize] = true;
            distinct += 1;
        }
    }
    if v.len() >= 8 && distinct <= 3 {
        return Some("같은 글자만 되풀이한 예시 값이에요");
    }
    None
}

fn finding(span: Range<usize>, kind: Kind, verdict: Verdict, why: impl Into<String>) -> Finding {
    Finding {
        span,
        kind,
        verdict,
        why: why.into(),
    }
}

/// Unverifiable, or Invalid when the value is a placeholder.
fn format_only(span: Range<usize>, kind: Kind, value: &[u8], why: &str) -> Finding {
    match placeholder(value) {
        Some(p) => finding(span, kind, Verdict::Invalid, p),
        None => finding(span, kind, Verdict::Unverifiable, why),
    }
}

const FORMAT_ONLY: &str = "형식이 맞아요 (오프라인으로 더 확인할 방법이 없어요)";

// ------------------------------------------------------------------ detectors

/// A maximal run of `[A-Za-z0-9_-]` at `s..e`.
fn word(b: &[u8], s: usize, e: usize, out: &mut Vec<Finding>) {
    let w = &b[s..e];
    let has = |p: &str| w.starts_with(p.as_bytes());
    if w.len() >= 4
        && w[0] == b'g'
        && w[1] == b'h'
        && matches!(w[2], b'p' | b'o' | b'u' | b's' | b'r')
        && w[3] == b'_'
    {
        let body = &w[4..];
        if body.len() == 36 && alnum(body) {
            out.push(if checksum_ok(body) {
                finding(
                    s..e,
                    Kind::GitHub,
                    Verdict::Valid,
                    "검증 숫자(CRC-32)가 맞아요",
                )
            } else if let Some(p) = placeholder(body) {
                finding(s..e, Kind::GitHub, Verdict::Invalid, p)
            } else {
                finding(
                    s..e,
                    Kind::GitHub,
                    Verdict::Invalid,
                    "검증 숫자가 맞지 않아요: 예시이거나 바뀐 값이에요",
                )
            });
        } else if (16..=64).contains(&body.len()) && alnum(body) {
            out.push(finding(
                s..e,
                Kind::GitHub,
                Verdict::Invalid,
                "길이가 맞지 않아요 (36자여야 해요): 예시이거나 잘린 값이에요",
            ));
        }
        return;
    }
    if has("github_pat_") {
        let r = &w[11..];
        if r.len() == 82 && r[22] == b'_' && alnum(&r[..22]) && alnum(&r[23..]) {
            out.push(format_only(s..e, Kind::GitHubFine, r, FORMAT_ONLY));
        }
        return;
    }
    if has("npm_") {
        let body = &w[4..];
        if body.len() == 36 && alnum(body) {
            out.push(if checksum_ok(body) {
                finding(
                    s..e,
                    Kind::Npm,
                    Verdict::Valid,
                    "검증 숫자(CRC-32)가 맞아요",
                )
            } else {
                format_only(s..e, Kind::Npm, body, FORMAT_ONLY)
            });
        }
        return;
    }
    if has("pypi-AgEIcHlwaS5vcmc") && w.len() >= 80 {
        out.push(format_only(
            s..e,
            Kind::PyPI,
            &w[5..],
            "PyPI 토큰 구조(pypi.org 매크로)예요",
        ));
        return;
    }
    if w.len() >= 15
        && has("xox")
        && matches!(w[3], b'a' | b'b' | b'p' | b'o' | b'r' | b's')
        && w[4] == b'-'
    {
        out.push(format_only(s..e, Kind::Slack, &w[5..], FORMAT_ONLY));
        return;
    }
    if (has("sk_live_") || has("rk_live_")) && w.len() >= 28 && alnum(&w[8..]) {
        out.push(format_only(s..e, Kind::Stripe, &w[8..], FORMAT_ONLY));
        return;
    }
    if has("sk-ant-") && w.len() >= 40 {
        out.push(format_only(s..e, Kind::Anthropic, &w[7..], FORMAT_ONLY));
        return;
    }
    if has("sk-") && w.len() >= 35 && !has("sk-ant-") {
        let r = &w[3..];
        if r.iter().any(u8::is_ascii_digit) && r.iter().any(u8::is_ascii_alphabetic) {
            out.push(format_only(s..e, Kind::OpenAI, r, FORMAT_ONLY));
        }
        return;
    }
    if has("AIza") && w.len() == 39 {
        out.push(format_only(s..e, Kind::Google, &w[4..], FORMAT_ONLY));
        return;
    }
    if (has("AKIA") || has("ASIA"))
        && w.len() == 20
        && w[4..]
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        out.push(format_only(
            s..e,
            Kind::AwsKeyId,
            &w[4..],
            "AWS 키 ID 형식이에요 (비밀 키와 짝이면 위험해요)",
        ));
    }
}

/// GitHub App installation token in its newer form, `ghs_<app id>_<JWT>`
/// (hundreds of characters; the dots of the JWT end a word, so the token is
/// followed here through its three parts). Returns where it ends.
fn github_app(b: &[u8], s: usize, e: usize, out: &mut Vec<Finding>) -> Option<usize> {
    let w = &b[s..e];
    let rest = w.strip_prefix(b"ghs_")?;
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || !rest[digits..].starts_with(b"_eyJ") {
        return None;
    }
    // the JWT part: word `.` word `.` word
    let run = |mut i: usize| {
        while i < b.len() && is_word(b[i]) {
            i += 1;
        }
        i
    };
    let mut end = e;
    for _ in 0..2 {
        if b.get(end) != Some(&b'.') {
            return None;
        }
        end = run(end + 1);
    }
    if end - s < 100 {
        return None;
    }
    let token = &b[s..end];
    out.push(format_only(
        s..end,
        Kind::GitHub,
        token,
        "GitHub 앱 설치 토큰 형식(ghs_앱번호_JWT)이에요",
    ));
    Some(end)
}

/// Standard or URL-safe base64, whitespace and `\n` escapes skipped. `None` on
/// any other character.
fn base64_decode(s: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        i += 1;
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b' ' | b'\t' | b'\r' | b'\n' => continue,
            b'\\' if matches!(s.get(i), Some(b'n' | b'r')) => {
                i += 1;
                continue;
            }
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// `eyJ…` `.` payload `.` signature, starting at the word `s..e`.
fn jwt(b: &[u8], s: usize, e: usize, out: &mut Vec<Finding>) -> usize {
    let run = |mut i: usize| {
        let st = i;
        while i < b.len() && is_word(b[i]) {
            i += 1;
        }
        (st, i)
    };
    if b.get(e) != Some(&b'.') {
        return e;
    }
    let (ps, pe) = run(e + 1);
    if b.get(pe) != Some(&b'.') || pe - ps < 10 {
        return e;
    }
    let (ss, se) = run(pe + 1);
    let header = &b[s..e];
    let Some(h) = base64_decode(header) else {
        return e;
    };
    let h = String::from_utf8_lossy(&h);
    if !(h.starts_with('{') && h.contains("\"alg\"")) || e - s < 10 {
        return e;
    }
    let alg = h
        .split("\"alg\"")
        .nth(1)
        .and_then(|r| r.split('"').nth(1))
        .unwrap_or("?")
        .to_string();
    let sig = &b[ss..se];
    let f = if sig == b"SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c" {
        finding(
            s..se,
            Kind::Jwt,
            Verdict::Invalid,
            "jwt.io 문서에 나오는 예시 토큰이에요",
        )
    } else if sig.len() < 16 && alg != "none" {
        finding(
            s..se,
            Kind::Jwt,
            Verdict::Invalid,
            "서명 부분이 너무 짧아요: 잘린 예시예요",
        )
    } else {
        let mut why = String::from("헤더가 올바른 JWT예요 (alg=");
        why.extend(alg.chars().filter(|c| c.is_ascii_alphanumeric()).take(16));
        why.push(')');
        finding(s..se, Kind::Jwt, Verdict::Valid, why)
    };
    out.push(f);
    se
}

/// PEM private key blocks.
fn pem(text: &str, out: &mut Vec<Finding>) {
    let b = text.as_bytes();
    let mut from = 0;
    while let Some(p) = text[from..].find("-----BEGIN ") {
        let s = from + p;
        let lab_s = s + 11;
        let Some(q) = text[lab_s..].find("-----") else {
            return;
        };
        let label = &text[lab_s..lab_s + q];
        from = lab_s + q + 5;
        if label.len() > 40
            || !label
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b' ')
            || !(label.ends_with("PRIVATE KEY") || label == "PGP PRIVATE KEY BLOCK")
        {
            continue;
        }
        let end_marker = format!("-----END {label}-----");
        let body_s = from;
        let (body_e, e, ended) = match text[body_s..].find(&end_marker) {
            Some(x) if x < 65536 => (body_s + x, body_s + x + end_marker.len(), true),
            _ => {
                // no END line: the body runs while lines look like base64
                let mut i = body_s;
                while i < b.len()
                    && (b[i].is_ascii_alphanumeric()
                        || matches!(b[i], b'+' | b'/' | b'=' | b'\r' | b'\n' | b'\\'))
                {
                    i += 1;
                }
                (i, i, false)
            }
        };
        if !ended && body_e - body_s < 64 {
            continue; // a BEGIN line in prose, not a key
        }
        // legacy encrypted PEM has "Proc-Type:" / "DEK-Info:" header lines
        let body: Vec<u8> = text[body_s..body_e]
            .split('\n')
            .filter(|l| !l.contains(':'))
            .flat_map(|l| l.bytes().chain(*b"\n"))
            .collect();
        let decoded = base64_decode(&body);
        let (verdict, why) = if !ended {
            (Verdict::Unverifiable, "끝 줄(-----END)이 없는 개인 키예요")
        } else if label == "PGP PRIVATE KEY BLOCK" {
            (Verdict::Unverifiable, FORMAT_ONLY)
        } else {
            match decoded {
                None => (
                    Verdict::Invalid,
                    "본문이 줄였거나 꾸민 예시예요 (base64가 아니에요)",
                ),
                Some(d) if label == "OPENSSH PRIVATE KEY" => {
                    if d.starts_with(b"openssh-key-v1\0") {
                        (Verdict::Valid, "OpenSSH 개인 키 구조가 맞아요")
                    } else {
                        (
                            Verdict::Invalid,
                            "OpenSSH 키 머리말이 없어요: 예시이거나 잘린 키예요",
                        )
                    }
                }
                Some(d) => {
                    if der_whole(&d) {
                        (Verdict::Valid, "개인 키 구조(DER 길이)가 맞아요")
                    } else {
                        (
                            Verdict::Invalid,
                            "본문 길이가 구조와 맞지 않아요: 잘렸거나 바뀐 키예요",
                        )
                    }
                }
            }
        };
        out.push(finding(s..e, Kind::PrivateKey, verdict, why));
        from = e.max(from);
    }
}

/// A DER SEQUENCE whose length field covers exactly the bytes.
fn der_whole(d: &[u8]) -> bool {
    if d.len() < 2 || d[0] != 0x30 {
        return false;
    }
    let (hdr, len) = match d[1] {
        n if n < 0x80 => (2, n as usize),
        0x81 if d.len() > 2 => (3, d[2] as usize),
        0x82 if d.len() > 3 => (4, (d[2] as usize) << 8 | d[3] as usize),
        0x83 if d.len() > 4 => (
            5,
            (d[2] as usize) << 16 | (d[3] as usize) << 8 | d[4] as usize,
        ),
        _ => return false,
    };
    hdr + len == d.len()
}

const WEAK_PASSWORDS: [&str; 12] = [
    "password", "pass", "passwd", "pwd", "secret", "changeme", "admin", "root", "test", "user",
    "username", "example",
];

/// `scheme://user:password@host` passwords.
fn url_password(text: &str, out: &mut Vec<Finding>) {
    let b = text.as_bytes();
    let mut from = 0;
    while let Some(p) = text[from..].find("://") {
        let at = from + p;
        from = at + 3;
        let mut s = at;
        while s > 0 && (b[s - 1].is_ascii_alphanumeric() || matches!(b[s - 1], b'+' | b'.' | b'-'))
        {
            s -= 1;
        }
        if at - s < 2 || !b[s].is_ascii_alphabetic() {
            continue;
        }
        let a = at + 3;
        let mut e = a;
        while e < b.len()
            && !matches!(
                b[e],
                b'/' | b'?'
                    | b'#'
                    | b' '
                    | b'\t'
                    | b'\r'
                    | b'\n'
                    | b'"'
                    | b'\''
                    | b'<'
                    | b'>'
                    | b'`'
                    | b')'
                    | b']'
                    | b'\\'
            )
        {
            e += 1;
        }
        let Some(rel) = b[a..e].iter().rposition(|&c| c == b'@') else {
            continue;
        };
        let ui = a..a + rel;
        let Some(colon) = b[ui.clone()].iter().position(|&c| c == b':') else {
            continue;
        };
        let ps = ui.start + colon + 1;
        let pe = ui.end;
        if pe <= ps || !text.is_char_boundary(ps) || !text.is_char_boundary(pe) {
            continue;
        }
        let pw = &b[ps..pe];
        let f = if WEAK_PASSWORDS
            .iter()
            .any(|w| pw.eq_ignore_ascii_case(w.as_bytes()))
            || pw[0] == b'$'
            || pw[0] == b'<'
            || pw[0] == b'{'
            || pw[0] == b'%'
        {
            finding(
                ps..pe,
                Kind::UrlPassword,
                Verdict::Invalid,
                "자리 표시 비밀번호예요",
            )
        } else {
            format_only(
                ps..pe,
                Kind::UrlPassword,
                pw,
                "주소에 들어 있는 비밀번호예요",
            )
        };
        out.push(f);
        from = e;
    }
}

/// Setting names whose value is a secret, compared without `_`, `-`, `.` and case.
const SECRET_KEYS: [&str; 12] = [
    "password",
    "passwd",
    "secret",
    "token",
    "apikey",
    "secretkey",
    "accesskey",
    "privatekey",
    "clientsecret",
    "authorization",
    "credential",
    "credentials",
];

/// `name = value`, `name: value`, `"name": "value"` where the name ends in
/// one of [`SECRET_KEYS`].
fn assignments(text: &str, out: &mut Vec<Finding>) {
    let b = text.as_bytes();
    let key_char = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.');
    let mut i = 0;
    let mut norm = Vec::with_capacity(64);
    while i < b.len() {
        if !key_char(b[i]) {
            i += 1;
            continue;
        }
        let ks = i;
        while i < b.len() && key_char(b[i]) {
            i += 1;
        }
        let ke = i;
        if ke - ks > 64 {
            continue;
        }
        norm.clear();
        norm.extend(
            b[ks..ke]
                .iter()
                .filter(|c| c.is_ascii_alphanumeric())
                .map(u8::to_ascii_lowercase),
        );
        if !SECRET_KEYS.iter().any(|k| norm.ends_with(k.as_bytes())) {
            continue;
        }
        let aws = norm.ends_with(b"secretaccesskey");
        // separator
        let mut j = ke;
        if matches!(b.get(j), Some(b'"' | b'\'')) {
            j += 1;
        }
        while matches!(b.get(j), Some(b' ' | b'\t')) {
            j += 1;
        }
        match (b.get(j), b.get(j + 1)) {
            (Some(b':'), Some(b'=')) | (Some(b'='), Some(b'>')) => j += 2,
            (Some(b'=' | b':'), _) => j += 1,
            _ => continue,
        }
        while matches!(b.get(j), Some(b' ' | b'\t')) {
            j += 1;
        }
        // Authorization: Bearer <token>
        for scheme in ["bearer ", "basic ", "token ", "bot "] {
            if b.len() >= j + scheme.len()
                && b[j..j + scheme.len()].eq_ignore_ascii_case(scheme.as_bytes())
            {
                j += scheme.len();
                break;
            }
        }
        let quote = match b.get(j) {
            Some(&q @ (b'"' | b'\'' | b'`')) => {
                j += 1;
                Some(q)
            }
            _ => None,
        };
        // 'Authorization': 'Bearer <token>'
        if quote.is_some() {
            for scheme in ["bearer ", "basic ", "token ", "bot "] {
                if b.len() >= j + scheme.len()
                    && b[j..j + scheme.len()].eq_ignore_ascii_case(scheme.as_bytes())
                {
                    j += scheme.len();
                    break;
                }
            }
        }
        let vs = j;
        let mut ve = j;
        match quote {
            Some(q) => {
                while ve < b.len() && ve - vs < 512 && b[ve] != q && b[ve] != b'\n' {
                    ve += 1;
                }
                if b.get(ve) != Some(&q) {
                    continue;
                }
            }
            None => {
                while ve < b.len()
                    && ve - vs < 512
                    && !matches!(
                        b[ve],
                        b' ' | b'\t'
                            | b'\r'
                            | b'\n'
                            | b','
                            | b';'
                            | b'}'
                            | b']'
                            | b')'
                            | b'&'
                            | b'"'
                            | b'\''
                            | b'<'
                    )
                {
                    ve += 1;
                }
            }
        }
        while ve > vs && !text.is_char_boundary(ve) {
            ve -= 1;
        }
        let v = &b[vs..ve];
        i = ve.max(i);
        if v.len() < 6 {
            continue;
        }
        // references and code, not values
        if matches!(v[0], b'$' | b'%' | b'{' | b'(' | b'[')
            || v.starts_with(b"process.env")
            || v.starts_with(b"os.environ")
            || (quote.is_none() && (v.contains(&b'(') || is_code_path(v)))
        {
            continue;
        }
        let classes = [
            v.iter().any(u8::is_ascii_lowercase),
            v.iter().any(u8::is_ascii_uppercase),
            v.iter().any(u8::is_ascii_digit),
            v.iter().any(|c| !c.is_ascii_alphanumeric()),
        ]
        .iter()
        .filter(|&&x| x)
        .count();
        let weak = WEAK_PASSWORDS
            .iter()
            .any(|w| v.eq_ignore_ascii_case(w.as_bytes()));
        if let (None, false) = (placeholder(v), weak) {
            if classes < 2 && v.len() < 16 {
                continue; // `password: required`, `token: string`
            }
        }
        let kind = if aws || (v.len() == 40 && norm.starts_with(b"aws")) {
            Kind::AwsSecret
        } else {
            Kind::Assignment
        };
        let f = if weak {
            finding(vs..ve, kind, Verdict::Invalid, "자리 표시 값이에요")
        } else {
            let mut why = String::from("'");
            why.push_str(&text[ks..ke]);
            why.push_str("' 항목의 값이에요");
            format_only(vs..ve, kind, v, &why)
        };
        out.push(f);
    }
}

/// `a.b.c` identifiers: code (`self.token`, `config.password`), not a value.
fn is_code_path(v: &[u8]) -> bool {
    v.contains(&b'.')
        && v.split(|&c| c == b'.').all(|p| {
            !p.is_empty()
                && (p[0].is_ascii_alphabetic() || p[0] == b'_')
                && p.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'_')
        })
}

/// Find secrets. Findings are sorted by start and never overlap; where two
/// detectors claim the same bytes the more specific format wins.
pub fn scan(text: &str) -> Vec<Finding> {
    let b = text.as_bytes();
    let mut all = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !is_word(b[i]) {
            i += 1;
            continue;
        }
        let s = i;
        while i < b.len() && is_word(b[i]) {
            i += 1;
        }
        if b[s..i].starts_with(b"eyJ") {
            i = jwt(b, s, i, &mut all);
        } else if let Some(end) = github_app(b, s, i, &mut all) {
            i = end;
        } else {
            word(b, s, i, &mut all);
        }
    }
    pem(text, &mut all);
    url_password(text, &mut all);
    assignments(text, &mut all);
    resolve(all)
}

fn resolve(mut all: Vec<Finding>) -> Vec<Finding> {
    // by start; at one start the more specific, then the longer, first
    all.sort_by(|a, b| {
        a.span
            .start
            .cmp(&b.span.start)
            .then(b.kind.priority().cmp(&a.kind.priority()))
            .then(b.span.end.cmp(&a.span.end))
    });
    let mut kept: Vec<Finding> = Vec::with_capacity(all.len());
    for f in all {
        if f.span.start >= f.span.end {
            continue;
        }
        // f overlaps the findings at the end of `kept` that end after it starts;
        // it replaces them only if it is more specific than every one of them
        let mut k = kept.len();
        while k > 0 && kept[k - 1].span.end > f.span.start {
            k -= 1;
        }
        if kept[k..]
            .iter()
            .all(|x| f.kind.priority() > x.kind.priority())
        {
            kept.truncate(k);
            kept.push(f);
        }
    }
    kept
}

// ------------------------------------------------------------------ masking

/// How to mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Keep the provider prefix and the last four characters: `ghp_********Ab12`.
    Partial,
    /// Replace with the kind: `[GITHUB_TOKEN]`.
    Full,
    /// Reversible pseudonym: `[GITHUB_TOKEN_1]`; the same value gets the same token.
    Token,
}

impl Mode {
    /// `partial`, `full`, `token`.
    pub fn id(self) -> &'static str {
        match self {
            Mode::Partial => "partial",
            Mode::Full => "full",
            Mode::Token => "token",
        }
    }
    /// Parse [`Mode::id`].
    pub fn from_id(s: &str) -> Option<Mode> {
        match s {
            "partial" => Some(Mode::Partial),
            "full" => Some(Mode::Full),
            "token" => Some(Mode::Token),
            _ => None,
        }
    }
}

/// One pseudonym: `[label_n]` stands for `value`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Kind of the value.
    pub kind: Kind,
    /// Number within the kind, from 1.
    pub n: u32,
    /// The original secret.
    pub value: String,
}

impl Entry {
    /// `[GITHUB_TOKEN_1]`.
    pub fn token(&self) -> String {
        format!("[{}_{}]", self.kind.token_label(), self.n)
    }
}

/// The token map. Keep it private: it holds the secrets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Map {
    /// Entries in the order they were made.
    pub entries: Vec<Entry>,
}

/// The result of [`mask_with`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Masked {
    /// The masked text.
    pub text: String,
    /// `base` followed by the new entries ([`Mode::Token`]; `base` otherwise).
    pub map: Map,
    /// Byte ranges of the replacements in `text`, one per finding.
    pub spans: Vec<Range<usize>>,
}

/// How many leading characters identify the provider (kept by [`Mode::Partial`]).
fn visible_prefix(kind: Kind, v: &str) -> usize {
    let starts = |p: &str| v.starts_with(p);
    match kind {
        Kind::GitHub | Kind::Npm | Kind::AwsKeyId | Kind::Google => 4,
        Kind::GitHubFine => 11,
        Kind::PyPI | Kind::Slack => 5,
        Kind::Stripe => 8,
        Kind::Anthropic => 7,
        Kind::OpenAI if starts("sk-proj-") => 8,
        Kind::OpenAI => 3,
        _ => 0,
    }
}

/// The [`Mode::Partial`] form of one value.
pub fn partial(kind: Kind, v: &str) -> String {
    match kind {
        Kind::PrivateKey => {
            // keep the BEGIN and END lines, in the value's own line style
            let head = v
                .find("-----")
                .and_then(|a| v[a + 5..].find("-----").map(|b| a + 5 + b + 5))
                .unwrap_or(0);
            let tail = v.rfind("-----END ").unwrap_or(v.len());
            if head == 0 || tail < head {
                return "[PRIVATE_KEY]".into();
            }
            let nl = if v[head..].starts_with("\\n") {
                "\\n"
            } else if v[head..].starts_with("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            format!("{}{nl}****{nl}{}", &v[..head], &v[tail..])
        }
        Kind::Jwt => match v.find('.') {
            Some(d) => format!("{}.****.****", &v[..d]),
            None => "****".into(),
        },
        Kind::UrlPassword | Kind::Assignment | Kind::AwsSecret => "********".into(),
        _ => {
            // prefix + 8 stars + the last four: `ghp_********Ab12` (the length
            // of the value is not kept, it says nothing useful)
            let p = visible_prefix(kind, v);
            let mut s = String::from(&v[..p]);
            s.push_str("********");
            if v.len() - p >= 16 {
                s.push_str(&v[v.len() - 4..]);
            }
            s
        }
    }
}

/// Mask `findings` (sorted, non-overlapping) in `text`: the contract form.
pub fn mask(text: &str, findings: &[Finding], mode: Mode) -> (String, Map) {
    let m = mask_with(text, findings, mode, &Map::default());
    (m.text, m.map)
}

/// [`mask`] continuing an earlier map: a value already in `base` keeps its
/// token, a new value gets the next free number of its kind.
pub fn mask_with(text: &str, findings: &[Finding], mode: Mode, base: &Map) -> Masked {
    let mut out = String::with_capacity(text.len());
    let mut map = base.clone();
    let mut spans = Vec::with_capacity(findings.len());
    let mut next = [0u32; Kind::ALL.len()];
    for e in &map.entries {
        let k = e.kind as usize;
        next[k] = next[k].max(e.n);
    }
    let mut pos = 0;
    for f in findings {
        let r = f.span.clone();
        if r.start < pos || r.end > text.len() || r.start >= r.end {
            continue;
        }
        out.push_str(&text[pos..r.start]);
        let v = &text[r.clone()];
        let s = out.len();
        match mode {
            Mode::Full => {
                let _ = write!(out, "[{}]", f.kind.token_label());
            }
            Mode::Partial => out.push_str(&partial(f.kind, v)),
            Mode::Token => {
                let e = match map
                    .entries
                    .iter()
                    .find(|e| e.kind == f.kind && e.value == v)
                {
                    Some(e) => e.token(),
                    None => {
                        let k = f.kind as usize;
                        next[k] += 1;
                        let e = Entry {
                            kind: f.kind,
                            n: next[k],
                            value: v.to_string(),
                        };
                        let t = e.token();
                        map.entries.push(e);
                        t
                    }
                };
                out.push_str(&e);
            }
        }
        spans.push(s..out.len());
        pos = r.end;
    }
    out.push_str(&text[pos..]);
    Masked {
        text: out,
        map,
        spans,
    }
}

/// The result of [`restore`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restored {
    /// The text with every known token replaced by its original.
    pub text: String,
    /// How many tokens were replaced.
    pub replaced: usize,
    /// Token-like texts not in the map (byte ranges of the output).
    pub unknown: Vec<Range<usize>>,
}

/// A token at `i`: `[LABEL_n]`, also `[LABEL n]`, `[LABEL-n]` and the
/// Markdown-escaped `\[LABEL_n\]`. Returns (end, kind, n).
fn token_at(b: &[u8], i: usize) -> Option<(usize, Kind, u32)> {
    let mut j = i;
    let esc = b.get(j) == Some(&b'\\');
    if esc {
        j += 1;
    }
    if b.get(j) != Some(&b'[') {
        return None;
    }
    j += 1;
    let ls = j;
    while j < b.len()
        && (b[j].is_ascii_uppercase() || b[j] == b'_' || b[j].is_ascii_digit())
        && j - ls < 24
    {
        j += 1;
    }
    // the label is followed by a separator and digits; back up over a `_n` the loop ate
    let mut le = j;
    while le > ls && b[le - 1].is_ascii_digit() {
        le -= 1;
    }
    let (label_end, num_start) = if le > ls && le < j && b[le - 1] == b'_' {
        (le - 1, le)
    } else if matches!(b.get(j), Some(b' ' | b'-')) {
        (j, j + 1)
    } else {
        return None;
    };
    let kind = Kind::from_token_label(&b[ls..label_end])?;
    let mut k = num_start;
    let mut n: u32 = 0;
    while k < b.len() && b[k].is_ascii_digit() && k - num_start < 9 {
        n = n * 10 + (b[k] - b'0') as u32;
        k += 1;
    }
    if k == num_start {
        return None;
    }
    if esc && b.get(k) == Some(&b'\\') {
        k += 1;
    }
    if b.get(k) != Some(&b']') {
        return None;
    }
    Some((k + 1, kind, n))
}

/// Put the originals back.
pub fn restore(text: &str, map: &Map) -> Restored {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut unknown = Vec::new();
    let mut replaced = 0;
    let mut copied = 0;
    let mut i = 0;
    while i < b.len() {
        if matches!(b[i], b'[' | b'\\') {
            if let Some((e, k, n)) = token_at(b, i) {
                out.push_str(&text[copied..i]);
                match map.entries.iter().find(|x| x.kind == k && x.n == n) {
                    Some(x) => {
                        out.push_str(&x.value);
                        replaced += 1;
                    }
                    None => {
                        let s = out.len();
                        out.push_str(&text[i..e]);
                        unknown.push(s..out.len());
                    }
                }
                i = e;
                copied = e;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&text[copied..]);
    Restored {
        text: out,
        replaced,
        unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ghp(body30: &str) -> String {
        let c = base62_6(crc32(body30.as_bytes()));
        format!("ghp_{body30}{}", std::str::from_utf8(&c).unwrap())
    }

    #[test]
    fn crc32_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn github_checksum_separates_real_from_edited() {
        let t = ghp("aB3dE5gH7jK9mN1pQ3sT5vW7yZ0bC2");
        let f = scan(&format!("token={t}\n"));
        assert_eq!(f.len(), 1);
        assert_eq!((f[0].kind, f[0].verdict), (Kind::GitHub, Verdict::Valid));
        let mut bad = t.clone().into_bytes();
        let last = bad.len() - 1;
        bad[last] = if bad[last] == b'a' { b'b' } else { b'a' };
        let bad = String::from_utf8(bad).unwrap();
        let f = scan(&bad);
        assert_eq!((f[0].kind, f[0].verdict), (Kind::GitHub, Verdict::Invalid));
    }

    #[test]
    fn examples_are_invalid() {
        let f = scan(
            "aws_access_key_id = AKIAIOSFODNN7EXAMPLE\naws_secret_access_key = wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY\n",
        );
        assert_eq!(f.len(), 2, "{f:?}");
        assert!(f.iter().all(|x| x.verdict == Verdict::Invalid), "{f:?}");
        assert_eq!(f[1].kind, Kind::AwsSecret);
    }

    #[test]
    fn references_and_words_are_not_values() {
        for s in [
            "password: ${DB_PASSWORD}",
            "token = getToken()",
            "password: required",
            "api_key=self.api_key",
            "max_tokens=1000",
        ] {
            assert!(scan(s).is_empty(), "{s}: {:?}", scan(s));
        }
    }

    #[test]
    fn prose_about_keys_is_not_a_key() {
        for s in [
            "Paste the -----BEGIN … PRIVATE KEY----- block here.",
            "-----BEGIN PRIVATE KEY-----\npassword=token:\n",
        ] {
            assert!(
                scan(s).iter().all(|f| f.kind != Kind::PrivateKey),
                "{s}: {:?}",
                scan(s)
            );
        }
        let f = scan("headers = {'Authorization': 'Bearer abc123DEF456ghi'}");
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].span.len(), "abc123DEF456ghi".len());
    }

    #[test]
    fn url_password_and_mask_restore() {
        let text = "DATABASE_URL=postgres://app:S3cr3t-pw@db.internal:5432/app\n";
        let f = scan(text);
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(&text[f[0].span.clone()], "S3cr3t-pw");
        let (masked, map) = mask(text, &f, Mode::Token);
        assert_eq!(
            masked,
            "DATABASE_URL=postgres://app:[URL_PASSWORD_1]@db.internal:5432/app\n"
        );
        assert_eq!(restore(&masked, &map).text, text);
        assert_eq!(
            restore(
                "\\[URL_PASSWORD_1\\] and [URL_PASSWORD 1] and [URL_PASSWORD_7]",
                &map
            )
            .replaced,
            2
        );
    }

    #[test]
    fn partial_keeps_prefix_and_last_four() {
        let t = ghp("aB3dE5gH7jK9mN1pQ3sT5vW7yZ0bC2");
        let p = partial(Kind::GitHub, &t);
        assert_eq!(p, format!("ghp_********{}", &t[t.len() - 4..]));
    }
}
