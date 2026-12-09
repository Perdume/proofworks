//! Masking (partial preview, kind, reversible numbered token) and restoring
//! numbered tokens.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;
use core::ops::Range;

use crate::{Finding, Kind, Verdict};

/// How to mask.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Keep the public prefix and the last 4 characters: `ghp_********Ab12`.
    Partial,
    /// Replace with the kind: `[GITHUB_TOKEN]`.
    Full,
    /// Reversible numbered token: `[GITHUB_TOKEN_1]`; the same value always
    /// gets the same token.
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

/// Masking options.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MaskOptions {
    /// How to mask.
    pub mode: Mode,
    /// Also mask [`Verdict::Invalid`] findings (examples, edited tokens,
    /// placeholders). Off by default: they are shown, not hidden.
    pub mask_invalid: bool,
}

impl Default for MaskOptions {
    fn default() -> MaskOptions {
        MaskOptions {
            mode: Mode::Partial,
            mask_invalid: false,
        }
    }
}

/// One token: `[LABEL_n]` stands for `value`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    /// Kind of the value.
    pub kind: Kind,
    /// Number within the kind, from 1.
    pub n: u32,
    /// The original text.
    pub value: String,
}

impl Entry {
    /// The token, e.g. `[GITHUB_TOKEN_1]`.
    pub fn token(&self) -> String {
        let mut s = String::new();
        let _ = write!(s, "[{}_{}]", self.kind.token_label(), self.n);
        s
    }
}

/// The token map. Keep it private: it undoes the masking.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Map {
    /// Entries in the order they were made.
    pub entries: Vec<Entry>,
}

const MAP_MAGIC: &str = "secretscan-map 1";

impl Map {
    /// The value for `kind` number `n`.
    pub fn lookup(&self, kind: Kind, n: u32) -> Option<&str> {
        self.entries
            .iter()
            .find(|e| e.kind == kind && e.n == n)
            .map(|e| e.value.as_str())
    }

    /// Text form: a magic line, then `kind<TAB>n<TAB>value` per line with
    /// `\\`, `\t`, `\n`, `\r` escaped.
    pub fn to_text(&self) -> String {
        let mut s = String::from(MAP_MAGIC);
        s.push('\n');
        for e in &self.entries {
            let _ = write!(s, "{}\t{}\t", e.kind.id(), e.n);
            for c in e.value.chars() {
                match c {
                    '\\' => s.push_str("\\\\"),
                    '\t' => s.push_str("\\t"),
                    '\n' => s.push_str("\\n"),
                    '\r' => s.push_str("\\r"),
                    c => s.push(c),
                }
            }
            s.push('\n');
        }
        s
    }

    /// Parse [`Map::to_text`].
    pub fn from_text(t: &str) -> Result<Map, &'static str> {
        let mut lines = t.lines();
        if lines.next().map(|l| l.trim_start_matches('\u{feff}')) != Some(MAP_MAGIC) {
            return Err("not a secretscan map (first line must be `secretscan-map 1`)");
        }
        let mut entries = Vec::new();
        for l in lines {
            if l.is_empty() {
                continue;
            }
            let mut it = l.splitn(3, '\t');
            let kind = it.next().and_then(Kind::from_id).ok_or("bad kind")?;
            let n: u32 = it.next().and_then(|x| x.parse().ok()).ok_or("bad number")?;
            let raw = it.next().ok_or("missing value")?;
            let mut o = String::with_capacity(raw.len());
            let mut cs = raw.chars();
            while let Some(c) = cs.next() {
                if c == '\\' {
                    match cs.next() {
                        Some('\\') => o.push('\\'),
                        Some('t') => o.push('\t'),
                        Some('n') => o.push('\n'),
                        Some('r') => o.push('\r'),
                        _ => return Err("bad escape"),
                    }
                } else {
                    o.push(c);
                }
            }
            entries.push(Entry { kind, n, value: o });
        }
        Ok(Map { entries })
    }
}

/// The result of [`mask`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Masked {
    /// The masked text.
    pub text: String,
    /// The token map ([`Mode::Token`]; the base map followed by new entries).
    pub map: Map,
    /// Byte ranges of the replacements in `text`, in order.
    pub spans: Vec<Range<usize>>,
    /// Indices of findings left as they are (Invalid, or overlapping).
    pub skipped: Vec<usize>,
}

/// Mask `findings` (sorted, non-overlapping, as [`crate::scan`] returns them);
/// Invalid findings are left as they are.
pub fn mask(text: &str, findings: &[Finding], mode: Mode) -> Masked {
    mask_opts(
        text,
        findings,
        &MaskOptions {
            mode,
            mask_invalid: false,
        },
        &Map::default(),
    )
}

/// [`mask`] continuing an earlier map: a value already in `base` keeps its
/// token, a new value gets the next free number of its kind. One map then
/// restores every text masked with it.
///
/// `restore(mask_with(x, base).text, map) == x` whenever `x` holds no token
/// that `base` already knows. A text that does (an earlier masked answer
/// pasted back) gets that token's value on restore, which is what the token
/// stands for.
pub fn mask_with(text: &str, findings: &[Finding], mode: Mode, base: &Map) -> Masked {
    mask_opts(
        text,
        findings,
        &MaskOptions {
            mode,
            mask_invalid: false,
        },
        base,
    )
}

/// [`mask_with`] with every option.
pub fn mask_opts(text: &str, findings: &[Finding], opts: &MaskOptions, base: &Map) -> Masked {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut spans = Vec::with_capacity(findings.len());
    let mut skipped = Vec::new();
    let mut map = Map::default();
    let mut by_value: BTreeMap<(Kind, &str), u32> = BTreeMap::new();
    let mut next = [1u32; 22];
    let token = opts.mode == Mode::Token;
    if token {
        map.entries.extend(base.entries.iter().cloned());
        for e in &base.entries {
            by_value.entry((e.kind, e.value.as_str())).or_insert(e.n);
            let k = e.kind as usize;
            next[k] = next[k].max(e.n.saturating_add(1));
        }
    }
    let used = if token {
        used_numbers(text)
    } else {
        BTreeSet::new()
    };
    let mut pos = 0;
    for (idx, f) in findings.iter().enumerate() {
        let (s, e) = (f.span.start, f.span.end);
        if s < pos
            || e > text.len()
            || s >= e
            || !text.is_char_boundary(s)
            || !text.is_char_boundary(e)
            || (f.verdict == Verdict::Invalid && !opts.mask_invalid)
        {
            skipped.push(idx);
            continue;
        }
        out.push_str(&text[pos..s]);
        let v = &text[s..e];
        let s0 = out.len();
        match opts.mode {
            Mode::Partial => out.push_str(&partial(f.kind, v)),
            Mode::Full => {
                out.push('[');
                out.push_str(f.kind.token_label());
                out.push(']');
            }
            Mode::Token => {
                let n = *by_value.entry((f.kind, v)).or_insert_with(|| {
                    let k = f.kind as usize;
                    while used.contains(&(f.kind, next[k])) {
                        next[k] += 1;
                    }
                    let n = next[k];
                    next[k] += 1;
                    map.entries.push(Entry {
                        kind: f.kind,
                        n,
                        value: v.into(),
                    });
                    n
                });
                let _ = write!(out, "[{}_{}]", f.kind.token_label(), n);
            }
        }
        spans.push(s0..out.len());
        pos = e;
    }
    out.push_str(&text[pos..]);
    Masked {
        text: out,
        map,
        spans,
        skipped,
    }
}

const PREFIXES: [&str; 56] = [
    "github_pat_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "glpat-",
    "gldt-",
    "glrt-",
    "glptt-",
    "glcbt-",
    "glimt-",
    "gloas-",
    "glsoat-",
    "glft-",
    "glagent-",
    "glffct-",
    "glwt-",
    "npm_",
    "pypi-",
    "xoxe.xoxp-",
    "xoxe.xoxb-",
    "xoxe.xapp-",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xoxr-",
    "xoxs-",
    "xoxo-",
    "xoxe-",
    "xoxc-",
    "xoxd-",
    "xapp-",
    "xwfp-",
    "sk_live_",
    "rk_live_",
    "sk_test_",
    "rk_test_",
    "sk_org_",
    "sk-ant-",
    "sk-proj-",
    "sk-svcacct-",
    "sk-admin-",
    "sk-or-v1-",
    "sk-",
    "whsec_",
    "AIza",
    "AKIA",
    "ASIA",
    "ABIA",
    "ACCA",
    "AGE-SECRET-KEY-1",
    "GOCSPX-",
    "hf_",
    "SG.",
    "https://hooks.slack.com/",
];

const STARS: &str = "********";

/// The labels a preview of a private key block names: the types of block
/// whose content the scan checks.
const KEY_LABELS: [&str; 7] = [
    "RSA PRIVATE KEY",
    "PRIVATE KEY",
    "EC PRIVATE KEY",
    "DSA PRIVATE KEY",
    "ENCRYPTED PRIVATE KEY",
    "OPENSSH PRIVATE KEY",
    "PGP PRIVATE KEY BLOCK",
];

/// What a preview says of a private key block: the label of its BEGIN line
/// when it is one of [`KEY_LABELS`] (`PRIVATE KEY` otherwise), and whether
/// the block ends with the END line of that BEGIN line. The preview is
/// written from these two facts. Nothing is copied from the block, so no
/// layout of it (mixed line ends, the words of an END line inside a header
/// line) puts a part of the key into the preview.
fn key_lines(value: &str) -> (&'static str, bool) {
    let label = value
        .strip_prefix("-----BEGIN ")
        .and_then(|rest| rest.find("-----").map(|n| &rest[..n]))
        .unwrap_or("");
    let shown = KEY_LABELS
        .iter()
        .copied()
        .find(|known| *known == label)
        .unwrap_or("PRIVATE KEY");
    let closed = !label.is_empty()
        && value.len() >= 2 * label.len() + 30
        && value
            .strip_suffix("-----")
            .and_then(|rest| rest.strip_suffix(label))
            .is_some_and(|rest| rest.ends_with("-----END "));
    (shown, closed)
}

/// A preview that keeps what is not secret: the provider prefix and the last
/// 4 characters of a long token (as GitHub and Stripe dashboards show them),
/// the header of a JWT, the kind of a private key block as a BEGIN and an END
/// line written from its label; nothing of a password.
pub fn partial(kind: Kind, value: &str) -> String {
    let mut s = String::new();
    match kind {
        Kind::Password | Kind::Secret | Kind::DbPassword | Kind::UrlPassword | Kind::AwsSecret => {
            s.push_str(STARS)
        }
        Kind::Jwt => {
            let head = value.split('.').next().unwrap_or("");
            s.push_str(head);
            s.push('.');
            s.push_str(STARS);
        }
        Kind::PrivateKey => {
            let sep = if value.contains("\\n") { "\\n" } else { "\n" };
            let (label, closed) = key_lines(value);
            s.push_str("-----BEGIN ");
            s.push_str(label);
            s.push_str("-----");
            s.push_str(sep);
            s.push_str(STARS);
            if closed {
                s.push_str(sep);
                s.push_str("-----END ");
                s.push_str(label);
                s.push_str("-----");
            }
        }
        _ => {
            let pre = PREFIXES
                .iter()
                .filter(|p| value.starts_with(**p))
                .max_by_key(|p| p.len())
                .copied()
                .unwrap_or("");
            let rest = &value[pre.len()..];
            s.push_str(pre);
            s.push_str(STARS);
            if rest.len() >= 16 && rest.is_char_boundary(rest.len() - 4) {
                s.push_str(&rest[rest.len() - 4..]);
            }
        }
    }
    s
}

/// The result of [`restore`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Restored {
    /// The text with every known token replaced by its value.
    pub text: String,
    /// How many tokens were replaced.
    pub replaced: usize,
    /// Token-like texts not in the map (byte ranges of the output).
    pub unknown: Vec<Range<usize>>,
}

/// Openings and their closings: `[ ]`, `\[ \]` (Markdown escaping),
/// full-width `［ ］` and `【 】`.
const BRACKETS: [(&[u8], &[u8]); 4] = [
    (b"\\[", b"\\]"),
    (b"[", b"]"),
    ("［".as_bytes(), "］".as_bytes()),
    ("【".as_bytes(), "】".as_bytes()),
];

/// Match `label` at `p`: letters case-insensitively unless `exact`, `_` as
/// `_`, space, `-` or `\_` unless `exact`.
fn label_at(b: &[u8], p: usize, label: &[u8], exact: bool) -> Option<usize> {
    let mut q = p;
    for &lc in label {
        if lc == b'_' {
            q = sep_at(b, q, exact)?;
        } else {
            let c = *b.get(q)?;
            if c != lc && (exact || c.to_ascii_uppercase() != lc) {
                return None;
            }
            q += 1;
        }
    }
    Some(q)
}

fn sep_at(b: &[u8], q: usize, exact: bool) -> Option<usize> {
    match b.get(q)? {
        b'_' => Some(q + 1),
        b' ' | b'-' if !exact => Some(q + 1),
        b'\\' if !exact && b.get(q + 1) == Some(&b'_') => Some(q + 2),
        _ => None,
    }
}

/// 1 to 6 digits without a leading zero: `(n, end)`.
fn number_at(b: &[u8], q: usize) -> Option<(u32, usize)> {
    let mut n: u32 = 0;
    let mut e = q;
    while e < b.len() && b[e].is_ascii_digit() && e - q < 6 {
        n = n * 10 + (b[e] - b'0') as u32;
        e += 1;
    }
    if e == q || b[q] == b'0' || (e < b.len() && b[e].is_ascii_digit()) {
        return None;
    }
    Some((n, e))
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// A token at `i`: `(end, kind, n)`. Bracketed forms take any case and
/// `_`/space/`-`/`\_` separators; a bare `LABEL_n` must be exact and stand
/// alone.
fn token_at(b: &[u8], i: usize) -> Option<(usize, Kind, u32)> {
    for (open, close) in BRACKETS {
        if b[i..].starts_with(open) {
            let p = i + open.len();
            for k in Kind::ALL {
                if let Some(q) = label_at(b, p, k.token_label().as_bytes(), false) {
                    let Some(q) = sep_at(b, q, false) else {
                        continue;
                    };
                    let Some((n, e)) = number_at(b, q) else {
                        continue;
                    };
                    if b[e..].starts_with(close) {
                        return Some((e + close.len(), k, n));
                    }
                }
            }
            return None;
        }
    }
    if b[i].is_ascii_uppercase() && (i == 0 || !is_word(b[i - 1])) {
        for k in Kind::ALL
            .into_iter()
            .filter(|k| k.token_label().as_bytes()[0] == b[i])
        {
            if let Some(q) = label_at(b, i, k.token_label().as_bytes(), true) {
                let Some(q) = sep_at(b, q, true) else {
                    continue;
                };
                let Some((n, e)) = number_at(b, q) else {
                    continue;
                };
                if e >= b.len() || !is_word(b[e]) {
                    return Some((e, k, n));
                }
            }
        }
    }
    None
}

/// Every `(kind, n)` a token could be read as anywhere in `text`, with no
/// bracket or boundary requirement and every prefix of the digits: masking
/// never hands out such a number, so text around a new token can never be
/// read back as one.
fn used_numbers(text: &str) -> BTreeSet<(Kind, u32)> {
    let b = text.as_bytes();
    let mut m = BTreeSet::new();
    for i in 0..b.len() {
        if !b[i].is_ascii_alphabetic() {
            continue;
        }
        let up = b[i].to_ascii_uppercase();
        for k in Kind::ALL
            .into_iter()
            .filter(|k| k.token_label().as_bytes()[0] == up)
        {
            if let Some(q) = label_at(b, i, k.token_label().as_bytes(), false) {
                let Some(q) = sep_at(b, q, false) else {
                    continue;
                };
                let mut n: u32 = 0;
                let mut e = q;
                while e < b.len() && b[e].is_ascii_digit() && e - q < 9 {
                    n = n * 10 + (b[e] - b'0') as u32;
                    e += 1;
                    m.insert((k, n));
                }
            }
        }
    }
    m
}

/// Put the values back. Tokens may come back as `[GITHUB_TOKEN_1]`,
/// `\[GITHUB\_TOKEN\_1\]`, `[GITHUB TOKEN 1]`, `［github_token_1］`,
/// `【GITHUB-TOKEN-1】` or a bare `GITHUB_TOKEN_1`.
pub fn restore(text: &str, map: &Map) -> Restored {
    let b = text.as_bytes();
    let idx: BTreeMap<(Kind, u32), &str> = map
        .entries
        .iter()
        .map(|e| ((e.kind, e.n), e.value.as_str()))
        .collect();
    let mut out = String::with_capacity(text.len());
    let mut unknown = Vec::new();
    let mut replaced = 0;
    let mut i = 0;
    let mut copied = 0;
    while i < b.len() {
        let c = b[i];
        if matches!(c, b'[' | b'\\' | 0xEF | 0xE3) || c.is_ascii_uppercase() {
            if let Some((e, k, n)) = token_at(b, i) {
                if let Some(v) = idx.get(&(k, n)) {
                    out.push_str(&text[copied..i]);
                    out.push_str(v);
                    replaced += 1;
                } else {
                    out.push_str(&text[copied..i]);
                    let s = out.len();
                    out.push_str(&text[i..e]);
                    unknown.push(s..out.len());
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
