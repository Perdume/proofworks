//! Masking (display-limit, full, pseudonym tokens) and restoring tokens.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::chars::decode;
use crate::{Finding, Kind};

/// How to mask.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    /// Display limit (표시제한): hide part of the value, keep its shape.
    /// `홍*동`, `010-****-5678`, `900101-1******`, `4558-12**-****-3872`,
    /// `ma******@abcd.com`, `192.168.***.10`, `서울 영등포구 영등포로3길 ****`.
    Partial,
    /// Replace the value with its kind: `[주민번호]`.
    Full,
    /// Reversible pseudonym: `[이름_1]`; the same value always gets the same token.
    Token,
}

impl Style {
    /// `partial`, `full`, `token`.
    pub fn id(self) -> &'static str {
        match self {
            Style::Partial => "partial",
            Style::Full => "full",
            Style::Token => "token",
        }
    }
    /// Parse [`Style::id`].
    pub fn from_id(s: &str) -> Option<Style> {
        match s {
            "partial" => Some(Style::Partial),
            "full" => Some(Style::Full),
            "token" => Some(Style::Token),
            _ => None,
        }
    }
}

/// One pseudonym: `[label_n]` stands for `original`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    /// Kind of the value.
    pub kind: Kind,
    /// Number within the kind, from 1.
    pub n: u32,
    /// The original text.
    pub original: String,
}

impl Entry {
    /// The token, e.g. `[이름_1]`.
    pub fn token(&self) -> String {
        let mut s = String::new();
        let _ = write!(s, "[{}_{}]", self.kind.token_label(), self.n);
        s
    }
}

/// The pseudonym table (대응표). Keep it private: it undoes the masking.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Table {
    /// Entries in the order they were made.
    pub entries: Vec<Entry>,
}

const TABLE_MAGIC: &str = "kpii-table 1";

impl Table {
    /// The original for `kind` number `n`.
    pub fn lookup(&self, kind: Kind, n: u32) -> Option<&str> {
        self.entries.iter().find(|e| e.kind == kind && e.n == n).map(|e| e.original.as_str())
    }

    /// A text form: a magic line, then `kind<TAB>n<TAB>original` per line with
    /// `\\`, `\t`, `\n`, `\r` escaped.
    pub fn to_text(&self) -> String {
        let mut s = String::from(TABLE_MAGIC);
        s.push('\n');
        for e in &self.entries {
            let _ = write!(s, "{}\t{}\t", e.kind.id(), e.n);
            for c in e.original.chars() {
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

    /// Parse [`Table::to_text`].
    pub fn from_text(t: &str) -> Result<Table, &'static str> {
        let mut lines = t.lines();
        if lines.next().map(|l| l.trim_start_matches('\u{feff}')) != Some(TABLE_MAGIC) {
            return Err("not a kpii table (first line must be `kpii-table 1`)");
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
            entries.push(Entry { kind, n, original: o });
        }
        Ok(Table { entries })
    }
}

/// The result of [`mask`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Masked {
    /// The masked text.
    pub text: String,
    /// Pseudonyms ([`Style::Token`] only; empty otherwise).
    pub table: Table,
    /// Byte ranges of the replacements in `text`, one per finding.
    pub spans: Vec<(usize, usize)>,
}

/// Mask `findings` (sorted, non-overlapping, as [`crate::scan`] returns them) in `text`.
pub fn mask(text: &str, findings: &[Finding], style: Style) -> Masked {
    mask_with(text, findings, style, &Table::default())
}

/// [`mask`] continuing an earlier table: a value already in `base` keeps its
/// pseudonym, a new value gets the next free number of its kind, and the
/// returned table is `base` followed by the new entries. One table then
/// restores every text masked with it, so an answer about an earlier document
/// never comes back with a later document's values.
pub fn mask_with(text: &str, findings: &[Finding], style: Style, base: &Table) -> Masked {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut spans = Vec::with_capacity(findings.len());
    let mut table = Table::default();
    let mut by_value: BTreeMap<(Kind, &str), u32> = BTreeMap::new();
    let mut next = [1u32; 13];
    if style == Style::Token {
        table.entries.extend(base.entries.iter().cloned());
        for e in &base.entries {
            by_value.entry((e.kind, e.original.as_str())).or_insert(e.n);
            let k = e.kind as usize;
            next[k] = next[k].max(e.n.saturating_add(1));
        }
    }
    let used = if style == Style::Token { used_tokens(text) } else { BTreeMap::new() };
    let mut pos = 0;
    for f in findings {
        if f.start < pos || f.end > text.len() || f.start >= f.end {
            continue; // overlapping or out of range: leave as is
        }
        out.push_str(&text[pos..f.start]);
        let v = &text[f.start..f.end];
        let s0 = out.len();
        match style {
            Style::Partial => out.push_str(&partial(f.kind, v, f.detail)),
            Style::Full => {
                out.push('[');
                out.push_str(f.kind.token_label());
                out.push(']');
            }
            Style::Token => {
                let n = *by_value.entry((f.kind, v)).or_insert_with(|| {
                    let k = f.kind as usize;
                    while used.contains_key(&(f.kind, next[k])) {
                        next[k] += 1;
                    }
                    let n = next[k];
                    next[k] += 1;
                    table.entries.push(Entry { kind: f.kind, n, original: v.into() });
                    n
                });
                let _ = write!(out, "[{}_{}]", f.kind.token_label(), n);
            }
        }
        spans.push((s0, out.len()));
        pos = f.end;
    }
    out.push_str(&text[pos..]);
    Masked { text: out, table, spans }
}

/// Mask one value of `kind` the way [`mask`] would (`detail` as in [`Finding`]).
pub fn mask_one(kind: Kind, value: &str, detail: usize, style: Style) -> String {
    match style {
        Style::Partial => partial(kind, value, detail),
        _ => {
            let mut s = String::from("[");
            s.push_str(kind.token_label());
            s.push(']');
            s
        }
    }
}

/// The value of an ASCII or a full-width digit.
fn digit(c: char) -> Option<u8> {
    match c {
        '0'..='9' => Some(c as u8 - b'0'),
        '０'..='９' => Some((c as u32 - '０' as u32) as u8),
        _ => None,
    }
}

/// Replace the digits whose index (among digits) satisfies `hide`.
fn hide_digits(v: &str, hide: impl Fn(usize, usize) -> bool) -> String {
    let n = v.chars().filter_map(digit).count();
    let mut k = 0;
    v.chars()
        .map(|c| {
            if digit(c).is_some() {
                let h = hide(k, n);
                k += 1;
                if h { '*' } else { c }
            } else {
                c
            }
        })
        .collect()
}

fn digits(v: &str) -> Vec<u8> {
    v.chars().filter_map(digit).collect()
}

/// The 국번 (middle part) of a phone number, as digit indices.
fn phone_mid(v: &str) -> (usize, usize) {
    let d = digits(v);
    let n = d.len();
    if n < 7 {
        return (0, 0);
    }
    let off = if v.trim_start().starts_with('+') { 2 } else { 0 };
    let lead = (d.get(off) == Some(&0)) as usize;
    let a = off + lead;
    let alen = match (d.get(a), d.get(a + 1)) {
        (Some(1), _) => 2,
        (Some(2), _) => 1,
        (Some(5), Some(0)) => 3,
        _ => 2,
    };
    ((a + alen).min(n - 4), n - 4)
}

fn partial(kind: Kind, v: &str, detail: usize) -> String {
    match kind {
        Kind::Rrn | Kind::Frn => hide_digits(v, |i, n| i + 6 >= n),
        Kind::Phone => {
            let (a, b) = phone_mid(v);
            hide_digits(v, |i, _| i >= a && i < b)
        }
        Kind::Card => hide_digits(v, |i, _| (6..12).contains(&i)),
        Kind::Account => hide_digits(v, |i, n| i >= 3 && i + 3 < n),
        Kind::BizNo => hide_digits(v, |i, _| i >= 5),
        Kind::License => hide_digits(v, |i, n| i + 8 >= n && i + 2 < n),
        Kind::Plate => hide_digits(v, |i, n| i + 4 >= n),
        Kind::Passport => {
            let n = v.chars().count();
            v.chars().enumerate().map(|(i, c)| if i + 4 >= n { '*' } else { c }).collect()
        }
        Kind::Ip => {
            if v.contains(':') {
                // IPv6: the last group (bits 113-128)
                let cut = v.rfind(':').map_or(0, |p| p + 1);
                let mut s = String::from(&v[..cut]);
                s.extend(v[cut..].chars().map(|c| if c.is_ascii_alphanumeric() { '*' } else { c }));
                s
            } else {
                // IPv4: the third octet (bits 17-24)
                let mut dots = 0;
                v.chars()
                    .map(|c| {
                        if c == '.' {
                            dots += 1;
                            c
                        } else if dots == 2 {
                            '*'
                        } else {
                            c
                        }
                    })
                    .collect()
            }
        }
        Kind::Email => {
            let at = v.find('@').unwrap_or(v.len());
            let local = v[..at].chars().count();
            let keep = if local <= 2 { 1 } else { 2 };
            let mut s: String = v[..at].chars().enumerate().map(|(i, c)| if i < keep { c } else { '*' }).collect();
            s.push_str(&v[at..]);
            s
        }
        Kind::Name => {
            // 홍*동, 홍*, 남궁*동: keep the surname (both syllables of a
            // two-syllable surname in a 4-syllable name) and the last syllable
            let cs: Vec<char> = v.chars().collect();
            let n = cs.iter().filter(|c| !c.is_whitespace()).count();
            let head = if n >= 4 && crate::name::two_syllable_surname(v) { 2 } else { 1 };
            let mut k = 0;
            cs.iter()
                .map(|&c| {
                    if c.is_whitespace() {
                        return c;
                    }
                    let i = k;
                    k += 1;
                    let keep = n >= 2 && (i < head || (n >= 3 && i == n - 1));
                    if keep { c } else { '*' }
                })
                .collect()
        }
        Kind::Address => {
            let cut = if detail > 0 && detail <= v.len() && v.is_char_boundary(detail) {
                detail
            } else {
                crate::addr::keep_prefix(v)
            };
            let mut s = String::from(&v[..cut]);
            s.extend(v[cut..].chars().map(|c| if c.is_alphanumeric() { '*' } else { c }));
            s
        }
    }
}

// ---------------------------------------------------------------- restore

const OPEN: &[(char, char)] =
    &[('[', ']'), ('［', '］'), ('【', '】'), ('〔', '〕'), ('〖', '〗'), ('(', ')'), ('（', '）'), ('{', '}')];

/// Labels accepted for each kind (the token label first), longest first per kind.
const LABELS: &[(Kind, &str)] = &[
    (Kind::Rrn, "주민등록번호"),
    (Kind::Rrn, "주민번호"),
    (Kind::Rrn, "rrn"),
    (Kind::Frn, "외국인등록번호"),
    (Kind::Frn, "외국인번호"),
    (Kind::Frn, "frn"),
    (Kind::Phone, "전화번호"),
    (Kind::Phone, "휴대폰"),
    (Kind::Phone, "전화"),
    (Kind::Phone, "phone"),
    (Kind::Email, "이메일"),
    (Kind::Email, "email"),
    (Kind::Card, "카드번호"),
    (Kind::Card, "card"),
    (Kind::Account, "계좌번호"),
    (Kind::Account, "계좌"),
    (Kind::Account, "account"),
    (Kind::BizNo, "사업자번호"),
    (Kind::BizNo, "bizno"),
    (Kind::Passport, "여권번호"),
    (Kind::Passport, "passport"),
    (Kind::License, "면허번호"),
    (Kind::License, "운전면허"),
    (Kind::License, "license"),
    (Kind::Plate, "차량번호"),
    (Kind::Plate, "plate"),
    (Kind::Ip, "ip"),
    (Kind::Address, "주소"),
    (Kind::Address, "address"),
    (Kind::Name, "이름"),
    (Kind::Name, "name"),
    (Kind::Name, "person"),
];

fn starts_ci(b: &[u8], i: usize, w: &str) -> bool {
    let w = w.as_bytes();
    i + w.len() <= b.len() && b[i..i + w.len()].iter().zip(w).all(|(a, c)| a.to_ascii_lowercase() == *c)
}

fn skip_spaces(b: &[u8], mut i: usize) -> usize {
    loop {
        if i < b.len() && b[i] == b' ' {
            i += 1;
        } else if b[i..].starts_with("\u{3000}".as_bytes()) {
            i += 3;
        } else {
            return i;
        }
    }
}

const LABEL_SYL: crate::chars::SylSet = crate::chars::SylSet::of("주외전휴이카계사여면운차");
const LABEL_ASCII: &[u8] = b"rfpecablin";

/// A token-like text at `i`: (end, kind, number).
fn token_at(b: &[u8], i: usize, strict: bool) -> Option<(usize, Kind, u32)> {
    let (c, l) = decode(b, i);
    let close = OPEN.iter().find(|(o, _)| *o as u32 == c).map(|(_, cl)| *cl);
    if close.is_none() && !(LABEL_SYL.has(c) || (c < 0x80 && LABEL_ASCII.contains(&(c as u8).to_ascii_lowercase()))) {
        return None;
    }
    let mut p = match close {
        Some(_) => skip_spaces(b, i + l),
        None => i,
    };
    if close.is_none() && strict {
        // bare `이름_1`: not glued to a word before it (collision checks skip
        // this test, so a bare token in the original is always avoided)
        if i > 0 {
            let ps = crate::chars::prev_start(b, 0, i);
            let (pc, _) = decode(b, ps);
            if crate::chars::is_hangul(pc) || (pc < 0x80 && crate::chars::is_word(pc as u8)) {
                return None;
            }
        }
    }
    let (kind, w) = LABELS.iter().find(|(_, w)| starts_ci(b, p, w))?;
    p += w.len();
    // separator
    let s0 = p;
    if p < b.len() && b"_ -#".contains(&b[p]) {
        p += 1;
    } else if b[p..].starts_with("＿".as_bytes()) || b[p..].starts_with("－".as_bytes()) {
        p += 3;
    }
    if close.is_none() && (p == s0 || b[s0] != b'_') {
        return None;
    }
    if close.is_some() {
        p = skip_spaces(b, p);
    }
    // number: ASCII or full-width digits
    let mut n: u32 = 0;
    let mut nd = 0;
    while p < b.len() && nd < 6 {
        if b[p].is_ascii_digit() {
            n = n * 10 + (b[p] - b'0') as u32;
            p += 1;
        } else if p + 3 <= b.len() && b[p] == 0xEF && b[p + 1] == 0xBC && (0x90..=0x99).contains(&b[p + 2]) {
            n = n * 10 + (b[p + 2] - 0x90) as u32;
            p += 3;
        } else {
            break;
        }
        nd += 1;
    }
    if nd == 0 || n == 0 {
        return None;
    }
    match close {
        Some(_) => {
            p = skip_spaces(b, p);
            if p >= b.len() {
                return None;
            }
            let (c2, l2) = decode(b, p);
            if OPEN.iter().any(|(_, cl)| *cl as u32 == c2) {
                Some((p + l2, *kind, n))
            } else {
                None
            }
        }
        None => {
            if p < b.len() && (b[p].is_ascii_digit() || b[p] == 0xEF) {
                return None;
            }
            Some((p, *kind, n))
        }
    }
}

fn used_tokens(text: &str) -> BTreeMap<(Kind, u32), ()> {
    let b = text.as_bytes();
    let mut m = BTreeMap::new();
    let mut i = 0;
    while i < b.len() {
        if let Some((_, k, n)) = token_at(b, i, false) {
            m.insert((k, n), ());
        }
        i += decode(b, i).1;
    }
    m
}

/// The result of [`restore`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Restored {
    /// The text with every known token replaced by its original.
    pub text: String,
    /// How many tokens were replaced.
    pub replaced: usize,
    /// Token-like texts that are not in the table (byte ranges of the output).
    pub unknown: Vec<(usize, usize)>,
}

/// Put the originals back. Tokens may come back from a chat assistant as
/// `[이름 1]`, `［이름_1］`, `【이름-1】`, `[NAME_1]`, `(이름_1)`, or bare `이름_1`.
pub fn restore(text: &str, table: &Table) -> Restored {
    let b = text.as_bytes();
    let idx: BTreeMap<(Kind, u32), &str> = table.entries.iter().map(|e| ((e.kind, e.n), e.original.as_str())).collect();
    let mut out = String::with_capacity(text.len());
    let mut unknown = Vec::new();
    let mut replaced = 0;
    let mut i = 0;
    let mut copied = 0;
    while i < b.len() {
        if let Some((e, k, n)) = token_at(b, i, true) {
            if let Some(o) = idx.get(&(k, n)) {
                out.push_str(&text[copied..i]);
                out.push_str(o);
                replaced += 1;
                i = e;
                copied = e;
                continue;
            }
            let s = out.len() + (i - copied);
            unknown.push((s, s + (e - i)));
            // no inserted token can sit inside a token-like text (labels,
            // separators and digits never contain an opening bracket)
            i = e;
            continue;
        }
        i += decode(b, i).1;
    }
    out.push_str(&text[copied..]);
    Restored { text: out, replaced, unknown }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn label_first_chars_cover_the_labels() {
        for (_, w) in LABELS {
            let c = w.chars().next().unwrap();
            assert!(LABEL_SYL.has(c as u32) || LABEL_ASCII.contains(&(c as u8)), "{w}");
        }
    }
}
