//! UTS #46 (Unicode IDNA Compatibility Processing), version 18.0.0.
//!
//! [`to_ascii`] and [`to_unicode`] implement sections 4.2 and 4.3 with every
//! flag of the specification. [`Config::BROWSER`] is the flag set the WHATWG
//! URL Standard's "domain parser ToASCII" uses with `beStrict = false`; the full
//! browser algorithm (which also passes ASCII input through lowercased) is
//! [`crate::whatwg::domain_to_ascii`].

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::lookup::{in_set, pool_str};
use crate::nfc::{U18, decompose_canonical, reorder_and_compose};
use crate::props::{ccc, is_mark};
use crate::punycode;
use crate::rules;
use crate::tables::{ucd, uts46 as t};

/// Processing flags of UTS #46 sections 4, 4.2 and 4.3.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Config {
    /// Only `a-z`, `0-9` and `-` are valid ASCII (validity criterion 7, code U1).
    pub use_std3_ascii_rules: bool,
    /// Reject `--` in positions 3-4 and leading/trailing `-` (V2, V3).
    pub check_hyphens: bool,
    /// Apply the RFC 5893 Bidi rule to Bidi domain names (B1-B6).
    pub check_bidi: bool,
    /// Apply the RFC 5892 CONTEXTJ rules to ZWNJ/ZWJ (C1, C2).
    pub check_joiners: bool,
    /// Transitional processing (deprecated): map the deviation characters
    /// ß, ς, ZWJ and ZWNJ the IDNA2003 way.
    pub transitional: bool,
    /// ToASCII only: 1-63 bytes per label, 1-253 per domain, no empty root (A4_1, A4_2).
    pub verify_dns_length: bool,
    /// Keep `xn--` labels whose Punycode does not decode instead of failing.
    pub ignore_invalid_punycode: bool,
}

impl Config {
    /// The WHATWG URL Standard's "domain parser ToASCII" flags with `beStrict = false`.
    pub const BROWSER: Config = Config {
        use_std3_ascii_rules: false,
        check_hyphens: false,
        check_bidi: true,
        check_joiners: true,
        transitional: false,
        verify_dns_length: false,
        ignore_invalid_punycode: false,
    };
    /// Every check on, nontransitional: the flags of the IdnaTestV2.txt status codes,
    /// and WHATWG `beStrict = true` plus CheckHyphens.
    pub const STRICT: Config = Config {
        use_std3_ascii_rules: true,
        check_hyphens: true,
        check_bidi: true,
        check_joiners: true,
        transitional: false,
        verify_dns_length: true,
        ignore_invalid_punycode: false,
    };
    /// [`Config::STRICT`] with transitional processing (IDNA2003-compatible
    /// deviation mapping; deprecated, but still the default of some libraries).
    pub const TRANSITIONAL: Config = Config {
        transitional: true,
        ..Config::STRICT
    };
}

impl Default for Config {
    fn default() -> Self {
        Config::BROWSER
    }
}

/// One failed check, named after the IdnaTestV2.txt status code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Error {
    /// P4: an `xn--` label that is not ASCII, does not decode, or decodes to ASCII or nothing.
    Punycode = 0,
    /// V1: a decoded label is not NFC.
    NotNfc,
    /// V2: `-` in both the third and fourth position (CheckHyphens).
    HyphenAt3And4,
    /// V3: label starts or ends with `-` (CheckHyphens).
    HyphenAtEdge,
    /// V4: a label starts with `xn--` after decoding.
    XnPrefix,
    /// V5: a decoded label contains U+002E FULL STOP.
    FullStop,
    /// V6: label starts with a combining mark.
    LeadingMark,
    /// V7: a code point whose status is not valid (or deviation, nontransitional).
    Disallowed,
    /// U1: ASCII other than `a-z0-9-` (UseSTD3ASCIIRules).
    Std3,
    /// A3: Punycode encoding overflow.
    PunycodeEncode,
    /// A4_1: domain longer than 253 bytes or empty (VerifyDnsLength).
    DomainLength,
    /// A4_2: label longer than 63 bytes or empty (VerifyDnsLength).
    LabelLength,
    /// B1: Bidi rule 1 (first character must be L, R or AL).
    Bidi1,
    /// B2: Bidi rule 2 (characters allowed in an RTL label).
    Bidi2,
    /// B3: Bidi rule 3 (end of an RTL label).
    Bidi3,
    /// B4: Bidi rule 4 (EN and AN mixed in an RTL label).
    Bidi4,
    /// B5: Bidi rule 5 (characters allowed in an LTR label).
    Bidi5,
    /// B6: Bidi rule 6 (end of an LTR label).
    Bidi6,
    /// C1: ZERO WIDTH NON-JOINER outside its CONTEXTJ context.
    Zwnj,
    /// C2: ZERO WIDTH JOINER outside its CONTEXTJ context.
    Zwj,
    /// X4_2: ToUnicode found an empty label (other than a trailing root label).
    EmptyLabel,
}

const ALL: [Error; 21] = [
    Error::Punycode,
    Error::NotNfc,
    Error::HyphenAt3And4,
    Error::HyphenAtEdge,
    Error::XnPrefix,
    Error::FullStop,
    Error::LeadingMark,
    Error::Disallowed,
    Error::Std3,
    Error::PunycodeEncode,
    Error::DomainLength,
    Error::LabelLength,
    Error::Bidi1,
    Error::Bidi2,
    Error::Bidi3,
    Error::Bidi4,
    Error::Bidi5,
    Error::Bidi6,
    Error::Zwnj,
    Error::Zwj,
    Error::EmptyLabel,
];

impl Error {
    /// The IdnaTestV2.txt status code, such as `"B5"` or `"A4_2"`.
    pub const fn code(self) -> &'static str {
        match self {
            Error::Punycode => "P4",
            Error::NotNfc => "V1",
            Error::HyphenAt3And4 => "V2",
            Error::HyphenAtEdge => "V3",
            Error::XnPrefix => "V4",
            Error::FullStop => "V5",
            Error::LeadingMark => "V6",
            Error::Disallowed => "V7",
            Error::Std3 => "U1",
            Error::PunycodeEncode => "A3",
            Error::DomainLength => "A4_1",
            Error::LabelLength => "A4_2",
            Error::Bidi1 => "B1",
            Error::Bidi2 => "B2",
            Error::Bidi3 => "B3",
            Error::Bidi4 => "B4",
            Error::Bidi5 => "B5",
            Error::Bidi6 => "B6",
            Error::Zwnj => "C1",
            Error::Zwj => "C2",
            Error::EmptyLabel => "X4_2",
        }
    }

    /// Parses an IdnaTestV2.txt status code.
    pub fn from_code(code: &str) -> Option<Error> {
        ALL.iter().copied().find(|e| e.code() == code)
    }

    /// One-line description.
    pub const fn describe(self) -> &'static str {
        match self {
            Error::Punycode => "invalid xn-- label (bad Punycode, or decodes to ASCII/empty)",
            Error::NotNfc => "decoded label is not in NFC",
            Error::HyphenAt3And4 => "hyphens in positions 3 and 4",
            Error::HyphenAtEdge => "label starts or ends with a hyphen",
            Error::XnPrefix => "decoded label starts with xn--",
            Error::FullStop => "decoded label contains a full stop",
            Error::LeadingMark => "label starts with a combining mark",
            Error::Disallowed => "disallowed code point",
            Error::Std3 => "ASCII character outside a-z 0-9 - (STD3)",
            Error::PunycodeEncode => "Punycode encoding failed",
            Error::DomainLength => "domain is empty or longer than 253 bytes",
            Error::LabelLength => "label is empty or longer than 63 bytes",
            Error::Bidi1 => "Bidi rule 1: label must start with L, R or AL",
            Error::Bidi2 => "Bidi rule 2: character not allowed in an RTL label",
            Error::Bidi3 => "Bidi rule 3: RTL label must end with R, AL, EN or AN",
            Error::Bidi4 => "Bidi rule 4: EN and AN mixed in an RTL label",
            Error::Bidi5 => "Bidi rule 5: character not allowed in an LTR label",
            Error::Bidi6 => "Bidi rule 6: LTR label must end with L or EN",
            Error::Zwnj => "ZERO WIDTH NON-JOINER not allowed here (CONTEXTJ)",
            Error::Zwj => "ZERO WIDTH JOINER not allowed here (CONTEXTJ)",
            Error::EmptyLabel => "empty label",
        }
    }
}

/// A set of [`Error`]s.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Errors(u32);

impl Errors {
    /// No errors.
    pub const NONE: Errors = Errors(0);
    /// Whether there are no errors.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
    /// Whether `e` is in the set.
    pub const fn contains(self, e: Error) -> bool {
        self.0 & (1 << e as u32) != 0
    }
    /// Adds `e`.
    pub fn insert(&mut self, e: Error) {
        self.0 |= 1 << e as u32;
    }
    /// Removes `e`.
    pub fn remove(&mut self, e: Error) {
        self.0 &= !(1 << e as u32);
    }
    /// The errors, in status-code order.
    pub fn iter(self) -> impl Iterator<Item = Error> {
        ALL.into_iter().filter(move |&e| self.contains(e))
    }
    /// Raw bits (bit `n` is the `Error` with discriminant `n`).
    pub const fn bits(self) -> u32 {
        self.0
    }
    /// Set union.
    pub const fn union(self, other: Errors) -> Errors {
        Errors(self.0 | other.0)
    }
}

impl fmt::Debug for Errors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Errors {
    /// Formats like IdnaTestV2.txt: `[B5, B6]`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[")?;
        for (i, e) in self.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            f.write_str(e.code())?;
        }
        f.write_str("]")
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Errors {}

/// Status of a code point in the IDNA mapping table (UTS #46 section 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Kept as is.
    Valid,
    /// Removed.
    Ignored,
    /// Replaced by the string.
    Mapped(&'static str),
    /// Replaced by one code point.
    MappedChar(char),
    /// Kept (nontransitional) or replaced by the string (transitional).
    Deviation(&'static str),
    /// Not allowed.
    Disallowed,
}

/// Looks up `c` in the UTS #46 18.0.0 IDNA mapping table.
#[inline]
pub fn status(c: char) -> Status {
    let cp = c as u32;
    if cp < 0x80 {
        return if c.is_ascii_uppercase() {
            Status::MappedChar(c.to_ascii_lowercase())
        } else {
            Status::Valid
        };
    }
    let b = (cp >> 8) as usize;
    let (lo, hi) = (t::BLOCK[b] as usize, t::BLOCK[b + 1] as usize);
    let i = lo + t::STARTS[lo..=hi].partition_point(|&s| s <= cp) - 1;
    let data = t::DATA[i];
    match data & 7 {
        0 => Status::Valid,
        1 => Status::Ignored,
        2 => Status::Deviation(pool_str(
            t::POOL,
            (data >> 11) as usize,
            ((data >> 3) & 0xFF) as usize,
        )),
        3 => Status::Disallowed,
        4 => Status::Mapped(pool_str(
            t::POOL,
            (data >> 11) as usize,
            ((data >> 3) & 0xFF) as usize,
        )),
        _ => {
            // sign-extend the 29-bit delta
            let delta = ((data as i32) >> 3) << 3 >> 3;
            match char::from_u32((cp as i32 + delta) as u32) {
                Some(m) => Status::MappedChar(m),
                None => Status::Disallowed,
            }
        }
    }
}

#[inline]
fn map_char(c: char, transitional: bool, out: &mut Vec<char>) {
    match status(c) {
        Status::Valid | Status::Disallowed => out.push(c),
        Status::Ignored => {}
        Status::MappedChar(m) => {
            if transitional && c == '\u{1E9E}' {
                out.extend(['s', 's']);
            } else {
                out.push(m);
            }
        }
        Status::Mapped(s) => out.extend(s.chars()),
        Status::Deviation(s) => {
            if transitional {
                out.extend(s.chars());
            } else {
                out.push(c);
            }
        }
    }
}

#[inline]
fn status_ok(c: char, transitional: bool) -> bool {
    match status(c) {
        Status::Valid => true,
        Status::Deviation(_) => !transitional,
        _ => false,
    }
}

fn nfc_in_place(buf: &mut Vec<char>) {
    // quick check (UAX #15 section 9)
    let mut last = 0u8;
    let mut ok = true;
    for &c in buf.iter() {
        let cp = c as u32;
        if cp < 0x300 || !in_set(&ucd::NFC_UNSAFE, cp) {
            last = 0;
            continue;
        }
        let cc = ccc(c);
        if (cc != 0 && last > cc) || in_set(&ucd::NFC_QC_NOT_YES, cp) {
            ok = false;
            break;
        }
        last = cc;
    }
    if ok {
        return;
    }
    let mut d = Vec::with_capacity(buf.len() + 8);
    for &c in buf.iter() {
        decompose_canonical(c, &mut d);
    }
    reorder_and_compose::<U18>(&mut d);
    *buf = d;
}

/// Result of the main processing steps (section 4).
pub(crate) struct Processed {
    /// The processed domain, labels joined by U+002E.
    pub chars: Vec<char>,
    /// Label boundaries in `chars` (start, end).
    pub labels: Vec<(usize, usize)>,
    pub errors: Errors,
}

#[inline]
fn starts_with_xn(l: &[char]) -> bool {
    l.len() >= 4 && l[0] == 'x' && l[1] == 'n' && l[2] == '-' && l[3] == '-'
}

/// Section 4 Processing: map, normalize, break, convert/validate.
pub(crate) fn process(domain: &str, cfg: &Config) -> Processed {
    let mut errors = Errors::NONE;
    // 1. Map
    let mut mapped: Vec<char> = Vec::with_capacity(domain.len() + 8);
    for c in domain.chars() {
        map_char(c, cfg.transitional, &mut mapped);
    }
    // 2. Normalize
    nfc_in_place(&mut mapped);
    // 3. Break, 4. Convert/Validate
    let mut out: Vec<char> = Vec::with_capacity(mapped.len());
    let mut labels: Vec<(usize, usize, LabelKind)> = Vec::with_capacity(4);
    let mut scratch: Vec<char> = Vec::new();
    for (i, label) in mapped.split(|&c| c == '.').enumerate() {
        if i > 0 {
            out.push('.');
        }
        let start = out.len();
        let mut kind = LabelKind::Plain;
        if starts_with_xn(label) {
            if label.iter().any(|&c| !c.is_ascii()) {
                errors.insert(Error::Punycode);
                kind = LabelKind::Failed;
            } else {
                scratch.clear();
                match punycode::decode_chars(&label[4..], &mut scratch) {
                    Ok(()) => {
                        if scratch.is_empty() || scratch.iter().all(|c| c.is_ascii()) {
                            errors.insert(Error::Punycode);
                        }
                        kind = LabelKind::Decoded;
                    }
                    Err(_) if cfg.ignore_invalid_punycode => {}
                    Err(_) => {
                        errors.insert(Error::Punycode);
                        kind = LabelKind::Failed;
                    }
                }
            }
        }
        if kind == LabelKind::Decoded {
            out.extend_from_slice(&scratch);
        } else {
            out.extend_from_slice(label);
        }
        labels.push((start, out.len(), kind));
    }
    // Bidi domain name: any R, AL or AN anywhere in the processed domain.
    let bidi_domain = cfg.check_bidi && out.iter().any(|&c| rules::is_bidi_char(c));
    for &(s, e, kind) in &labels {
        // empty labels have no criteria; labels that failed to decode were
        // already recorded as an error and are left as they are
        if s == e || kind == LabelKind::Failed {
            continue;
        }
        let decoded = kind == LabelKind::Decoded;
        validate(
            &out[s..e],
            decoded,
            cfg.transitional && !decoded,
            cfg,
            bidi_domain,
            &mut errors,
        );
    }
    Processed {
        chars: out,
        labels: labels.into_iter().map(|(s, e, _)| (s, e)).collect(),
        errors,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LabelKind {
    Plain,
    Decoded,
    Failed,
}

/// Validity criteria (section 4.1) for one non-empty label.
fn validate(
    label: &[char],
    decoded: bool,
    transitional: bool,
    cfg: &Config,
    bidi_domain: bool,
    errors: &mut Errors,
) {
    // V1
    if decoded {
        let mut tmp: Vec<char> = label.to_vec();
        nfc_in_place(&mut tmp);
        if tmp != label {
            errors.insert(Error::NotNfc);
        }
    }
    let n = label.len();
    // V2, V3
    if cfg.check_hyphens {
        if n >= 4 && label[2] == '-' && label[3] == '-' {
            errors.insert(Error::HyphenAt3And4);
        }
        if label[0] == '-' || label[n - 1] == '-' {
            errors.insert(Error::HyphenAtEdge);
        }
    }
    // V4 (always: with CheckHyphens on, V2 covers it too)
    if starts_with_xn(label) {
        errors.insert(Error::XnPrefix);
    }
    // V5
    if label.contains(&'.') {
        errors.insert(Error::FullStop);
    }
    // V6
    if is_mark(label[0]) {
        errors.insert(Error::LeadingMark);
    }
    // V7, U1
    for &c in label {
        if c.is_ascii() {
            if cfg.use_std3_ascii_rules
                && !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            {
                errors.insert(Error::Std3);
            }
            if c.is_ascii_uppercase() {
                errors.insert(Error::Disallowed);
            }
        } else if !status_ok(c, transitional) {
            errors.insert(Error::Disallowed);
        }
    }
    // C1, C2
    if cfg.check_joiners {
        for (i, &c) in label.iter().enumerate() {
            if c == '\u{200C}' && !rules::zwnj_ok(label, i) {
                errors.insert(Error::Zwnj);
            } else if c == '\u{200D}' && !rules::zwj_ok(label, i) {
                errors.insert(Error::Zwj);
            }
        }
    }
    // B1-B6
    if bidi_domain {
        let b = rules::bidi_rule(label);
        const B: [Error; 6] = [
            Error::Bidi1,
            Error::Bidi2,
            Error::Bidi3,
            Error::Bidi4,
            Error::Bidi5,
            Error::Bidi6,
        ];
        for (k, e) in B.iter().enumerate() {
            if b & (1 << k) != 0 {
                errors.insert(*e);
            }
        }
    }
}

/// UTS #46 ToUnicode (section 4.3). Always returns the converted string, plus
/// the errors (empty if processing succeeded).
pub fn to_unicode(domain: &str, cfg: &Config) -> (String, Errors) {
    let p = process(domain, cfg);
    let mut errors = p.errors;
    let n = p.labels.len();
    for (i, &(s, e)) in p.labels.iter().enumerate() {
        if s == e && (i + 1 < n || n == 1) {
            errors.insert(Error::EmptyLabel);
        }
    }
    (p.chars.into_iter().collect(), errors)
}

/// UTS #46 ToASCII (section 4.2), returning the converted string even when
/// there are errors (the conversion is carried as far as possible).
pub fn to_ascii_lossy(domain: &str, cfg: &Config) -> (String, Errors) {
    // Fast path: lowercase ASCII without xn-- labels, nothing to map or decode.
    if let Some(s) = ascii_fast_path(domain, cfg) {
        return s;
    }
    let p = process(domain, cfg);
    let mut errors = p.errors;
    let mut out = String::with_capacity(2 * p.chars.len() + 16);
    let n = p.labels.len();
    for (i, &(s, e)) in p.labels.iter().enumerate() {
        if i > 0 {
            out.push('.');
        }
        let label = &p.chars[s..e];
        let before = out.len();
        if label.iter().all(|c| c.is_ascii()) {
            out.extend(label.iter());
        } else {
            out.push_str("xn--");
            if punycode::encode_slice(label, &mut out).is_err() {
                errors.insert(Error::PunycodeEncode);
            }
        }
        let len = out.len() - before;
        if cfg.verify_dns_length && (len == 0 || len > 63) {
            errors.insert(Error::LabelLength);
        }
    }
    if cfg.verify_dns_length {
        // domain length, excluding a trailing root label and its dot
        let mut total = out.len();
        if n > 1 && p.labels[n - 1].0 == p.labels[n - 1].1 {
            total -= 1;
        }
        if total == 0 || total > 253 {
            errors.insert(Error::DomainLength);
        }
    }
    (out, errors)
}

/// ASCII-only input with no `xn--` label, under flags that cannot flag it,
/// is just lowercased.
fn ascii_fast_path(domain: &str, cfg: &Config) -> Option<(String, Errors)> {
    let b = domain.as_bytes();
    if b.is_empty() || cfg.check_hyphens || cfg.use_std3_ascii_rules || cfg.verify_dns_length {
        return None;
    }
    // Only letters, digits, '-' and '.' : no Bidi characters, no joiners, no
    // marks, nothing to map but case.
    let mut label_start = 0usize;
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' => {}
            b'.' => label_start = i + 1,
            _ => return None,
        }
        if i == label_start + 3 && b[label_start..=i].eq_ignore_ascii_case(b"xn--") {
            return None;
        }
    }
    Some((domain.to_ascii_lowercase(), Errors::NONE))
}

/// UTS #46 ToASCII (section 4.2).
pub fn to_ascii(domain: &str, cfg: &Config) -> Result<String, Errors> {
    let (s, e) = to_ascii_lossy(domain, cfg);
    if e.is_empty() { Ok(s) } else { Err(e) }
}
