//! Offline secret finder and masker.
//!
//! [`scan`] finds API keys, tokens, private keys and passwords in logs,
//! configuration files and error messages, and tells real-format secrets from
//! documentation examples with the checks each format allows, without any
//! network call:
//!
//! - GitHub (`ghp_`, `gho_`, `ghu_`, `ghr_`, legacy `ghs_`) and npm (`npm_`)
//!   tokens carry a CRC-32 of their 30 random characters in base62. A token
//!   whose checksum matches is [`Verdict::Valid`]; a mismatch is
//!   [`Verdict::Invalid`] (an example or an edited token), except when one
//!   changed character would make it match: that is a real token with a typo,
//!   which is as good as leaked, so it stays [`Verdict::Unverifiable`] and is
//!   masked.
//! - RSA private keys (PKCS#1, PKCS#8, OpenSSH) are checked with the key's own
//!   arithmetic: `n = p·q`, `e·dp ≡ 1 (mod p−1)`, `e·dq ≡ 1 (mod q−1)`,
//!   `dp = d mod (p−1)`, `dq = d mod (q−1)`, `qinv·q ≡ 1 (mod p)`. Every byte of
//!   the key takes part in one of them.
//! - age secret keys carry a Bech32 checksum; PGP private key blocks a CRC-24.
//! - PyPI tokens are macaroons: the binary structure must parse to the end.
//! - JWTs must have a JSON header with `alg`.
//! - Everything else (Slack, Stripe, OpenAI, Anthropic, Google, AWS, GitLab,
//!   Hugging Face, SendGrid, fine-grained GitHub tokens, passwords in URLs and
//!   assignments) has no offline check: it is [`Verdict::Unverifiable`] unless it
//!   is a placeholder (`xxxx…`, `****`, `your-api-key`, AWS's documented
//!   `…EXAMPLE` keys), which is [`Verdict::Invalid`].
//!
//! [`Verdict::Invalid`] is a verdict on that string, not on what stands inside
//! it: a secret that begins inside an Invalid finding (a token between the
//! lines of a key block that does not parse, the value after a name that
//! starts like a token's prefix) is found as it is alone. A private key is
//! the same key in the lines of a diff, of quoted mail or of a log that
//! starts each line with a time or a name, and after a BEGIN line that is not
//! its own.
//!
//! [`mask`] replaces findings with a partial preview, the kind, or a numbered
//! token (`[GITHUB_TOKEN_1]`) whose [`Map`] lets [`restore`] put the originals
//! back, also after a chat assistant rewrote the token as `[GITHUB TOKEN 1]` or
//! `\[GITHUB_TOKEN_1\]`. Invalid findings are left as they are unless
//! [`MaskOptions::mask_invalid`] is set.
//!
//! `no_std` + `alloc`, memory-safe Rust only, no dependencies, linear time.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

// the README example is compiled and run as a doctest
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;
#[cfg(feature = "std")]
extern crate std;

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

mod assign;
#[doc(hidden)]
pub mod bignum;
#[doc(hidden)]
pub mod check;
mod der;
mod jwt;
mod keys;
mod mask;
mod resolve;
mod tokens;

pub use mask::{
    Entry, Map, MaskOptions, Masked, Mode, Restored, mask, mask_opts, mask_with, partial, restore,
};

/// What a finding is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Kind {
    /// GitHub tokens: `ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`, `github_pat_`.
    Github,
    /// GitLab tokens: `glpat-`, `gldt-`, `glrt-`, ….
    Gitlab,
    /// npm access tokens: `npm_`.
    Npm,
    /// PyPI API tokens: `pypi-`.
    Pypi,
    /// Slack tokens: `xoxb-`, `xoxp-`, `xapp-`, `xoxe.xapp-`, `xwfp-`, ….
    Slack,
    /// Slack incoming webhook URLs.
    SlackWebhook,
    /// Stripe secret and restricted keys, webhook secrets.
    Stripe,
    /// OpenAI API keys: `sk-proj-`, `sk-svcacct-`, `sk-admin-`, legacy `sk-…T3BlbkFJ…`.
    Openai,
    /// Anthropic API keys: `sk-ant-`.
    Anthropic,
    /// Google API keys (`AIza`) and OAuth client secrets (`GOCSPX-`).
    Google,
    /// AWS access key IDs: `AKIA`, `ASIA`, `ABIA`, `ACCA`.
    AwsKeyId,
    /// AWS secret access keys (40 characters next to a key ID or a name).
    AwsSecret,
    /// Hugging Face tokens: `hf_`.
    Huggingface,
    /// SendGrid API keys: `SG.`.
    Sendgrid,
    /// age secret keys: `AGE-SECRET-KEY-1`.
    Age,
    /// Other `sk-` style API keys.
    ApiKey,
    /// JSON Web Tokens.
    Jwt,
    /// PEM, OpenSSH and PGP private key blocks.
    PrivateKey,
    /// The password in a database connection URL.
    DbPassword,
    /// The password in any other URL (`https://user:pass@host`).
    UrlPassword,
    /// A value assigned to a password-like name.
    Password,
    /// A high-entropy value assigned to a secret-like name, or an
    /// `Authorization` header credential.
    Secret,
}

/// `(kind, id, Korean label, token label)`. The token label is what
/// [`Mode::Token`] writes: `[GITHUB_TOKEN_1]`.
const KINDS: [(Kind, &str, &str, &str); 22] = [
    (Kind::Github, "github", "GitHub 토큰", "GITHUB_TOKEN"),
    (Kind::Gitlab, "gitlab", "GitLab 토큰", "GITLAB_TOKEN"),
    (Kind::Npm, "npm", "npm 토큰", "NPM_TOKEN"),
    (Kind::Pypi, "pypi", "PyPI 토큰", "PYPI_TOKEN"),
    (Kind::Slack, "slack", "Slack 토큰", "SLACK_TOKEN"),
    (
        Kind::SlackWebhook,
        "slack_webhook",
        "Slack 웹훅 주소",
        "SLACK_WEBHOOK",
    ),
    (Kind::Stripe, "stripe", "Stripe 키", "STRIPE_KEY"),
    (Kind::Openai, "openai", "OpenAI 키", "OPENAI_KEY"),
    (
        Kind::Anthropic,
        "anthropic",
        "Anthropic 키",
        "ANTHROPIC_KEY",
    ),
    (Kind::Google, "google", "Google 키", "GOOGLE_KEY"),
    (
        Kind::AwsKeyId,
        "aws_key_id",
        "AWS 액세스 키 ID",
        "AWS_KEY_ID",
    ),
    (
        Kind::AwsSecret,
        "aws_secret",
        "AWS 비밀 액세스 키",
        "AWS_SECRET",
    ),
    (
        Kind::Huggingface,
        "huggingface",
        "Hugging Face 토큰",
        "HF_TOKEN",
    ),
    (Kind::Sendgrid, "sendgrid", "SendGrid 키", "SENDGRID_KEY"),
    (Kind::Age, "age", "age 비밀 키", "AGE_KEY"),
    (Kind::ApiKey, "api_key", "API 키", "API_KEY"),
    (Kind::Jwt, "jwt", "JWT 토큰", "JWT"),
    (Kind::PrivateKey, "private_key", "개인 키", "PRIVATE_KEY"),
    (
        Kind::DbPassword,
        "db_password",
        "DB 접속 비밀번호",
        "DB_PASSWORD",
    ),
    (
        Kind::UrlPassword,
        "url_password",
        "주소 속 비밀번호",
        "URL_PASSWORD",
    ),
    (Kind::Password, "password", "비밀번호", "PASSWORD"),
    (Kind::Secret, "secret", "비밀 값", "SECRET"),
];

impl Kind {
    /// Every kind.
    pub const ALL: [Kind; 22] = {
        let mut a = [Kind::Github; 22];
        let mut i = 0;
        while i < 22 {
            a[i] = KINDS[i].0;
            i += 1;
        }
        a
    };
    /// Stable id: `github`, `aws_key_id`, ….
    pub fn id(self) -> &'static str {
        KINDS[self as usize].1
    }
    /// Parse [`Kind::id`].
    pub fn from_id(id: &str) -> Option<Kind> {
        KINDS.iter().find(|k| k.1 == id).map(|k| k.0)
    }
    /// Korean label: `GitHub 토큰`.
    pub fn label(self) -> &'static str {
        KINDS[self as usize].2
    }
    /// ASCII token label: `GITHUB_TOKEN`.
    pub fn token_label(self) -> &'static str {
        KINDS[self as usize].3
    }
    /// Kinds found from a name and a value (assignments, URLs) rather than
    /// from the value's own format.
    pub fn is_contextual(self) -> bool {
        matches!(
            self,
            Kind::DbPassword | Kind::UrlPassword | Kind::Password | Kind::Secret
        )
    }
}

/// How sure the format check is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Verdict {
    /// A checksum or the key's own arithmetic holds: this is how real
    /// secrets of the kind look. A random or edited string passes with
    /// probability at most 2⁻²⁴ (most checks: 2⁻³²).
    Valid,
    /// The checksum or structure is broken, or the value is a placeholder or a
    /// documented example. Not masked by default.
    Invalid,
    /// The format matches but has no offline check.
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
    /// Korean label.
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Valid => "진짜 형식 확인",
            Verdict::Invalid => "예시·변조",
            Verdict::Unverifiable => "확인 불가",
        }
    }
}

/// One secret.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Finding {
    /// Byte range in the scanned text (on `char` boundaries).
    pub span: Range<usize>,
    /// What it is.
    pub kind: Kind,
    /// How sure the format check is.
    pub verdict: Verdict,
    /// Short machine-readable reason: `crc32`, `crc32-mismatch`, `one-edit`,
    /// `rsa-math`, `placeholder`, `format`, ….
    pub code: &'static str,
    /// Why, in plain Korean.
    pub why: String,
}

/// A set of kinds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct KindSet(pub u32);

impl KindSet {
    /// No kind.
    pub const EMPTY: KindSet = KindSet(0);
    /// Every kind.
    pub fn all() -> KindSet {
        KindSet((1u32 << Kind::ALL.len()) - 1)
    }
    /// Is `k` in the set?
    pub fn has(self, k: Kind) -> bool {
        self.0 & (1 << k as u32) != 0
    }
    /// The set with `k`.
    pub fn with(self, k: Kind) -> KindSet {
        KindSet(self.0 | 1 << k as u32)
    }
    /// The set without `k`.
    pub fn without(self, k: Kind) -> KindSet {
        KindSet(self.0 & !(1 << k as u32))
    }
}

/// Scan options.
#[derive(Clone, Debug)]
pub struct Options {
    /// Kinds to report (default: all).
    pub kinds: KindSet,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            kinds: KindSet::all(),
        }
    }
}

/// A candidate before overlaps are resolved.
#[derive(Clone, Debug)]
pub(crate) struct Cand {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
    pub verdict: Verdict,
    pub code: &'static str,
    pub why: String,
    /// Higher wins an overlap.
    pub prio: u8,
}

/// Find the secrets in `text`: sorted by position, not overlapping.
pub fn scan(text: &str, opts: &Options) -> Vec<Finding> {
    let mut c = Vec::new();
    tokens::scan(text, &mut c);
    keys::scan(text, &mut c);
    assign::scan(text, &mut c);
    c.retain(|x| opts.kinds.has(x.kind));
    resolve::resolve(text, c)
}
