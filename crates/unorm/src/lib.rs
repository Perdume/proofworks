//! Unicode normalization (UAX #15) with the Unicode 18.0.0 tables built in:
//! NFC, NFD, NFKC, NFKD, the quick check, and "are these two strings the same
//! text after normalization?".
//!
//! ```
//! use unorm::{Equivalence, Form};
//!
//! // A Korean file name as macOS writes it (NFD: separated jamo) and as
//! // Windows / Linux / the web usually have it (NFC: precomposed syllables).
//! let mac = "\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}.txt";
//! let win = "한글.txt";
//! assert_ne!(mac, win);
//! assert_eq!(unorm::nfc(mac), win);
//! assert_eq!(unorm::equivalence(mac, win), Equivalence::Canonical);
//! assert!(!unorm::is_normalized(Form::Nfc, mac));
//!
//! // Compatibility normalization folds look-alikes, and is lossy.
//! assert_eq!(unorm::nfkc("㈜ＡＢＣ①"), "(주)ABC1");
//! ```
//!
//! No dependencies, `no_std` + `alloc`, `forbid(unsafe_code)`. Every line of
//! the official `NormalizationTest.txt` (18.0.0, and 17.0.0) passes; see the
//! crate README for the oracles it is checked against.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

pub mod conformance;
#[rustfmt::skip]
mod tables;

/// Unicode version of the built-in tables, `(major, minor, update)`.
pub const UNICODE_VERSION: (u8, u8, u8) = tables::UNICODE_VERSION;

// Flag bits in `tables::FLAGS` (research/unorm/gen_tables.py).
const NFD_NO: u8 = 1;
const NFKD_NO: u8 = 2;
const NFC_NO: u8 = 4;
const NFC_MAYBE: u8 = 8;
const NFKC_NO: u8 = 16;
const NFKC_MAYBE: u8 = 32;
const COMP_EXCL: u8 = 64;
const UNASSIGNED: u8 = 128;

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

/// A normalization form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    /// Canonical decomposition, then canonical composition. The form the web,
    /// Windows, Linux file names, and most databases expect.
    Nfc,
    /// Canonical decomposition. What macOS (HFS+, and the Finder on APFS)
    /// writes into file names.
    Nfd,
    /// Compatibility decomposition, then canonical composition. Folds
    /// full-width letters, ligatures, circled digits, `㈜`, `㎏`, ...
    /// Lossy: use it for matching and identifiers, not for storing text.
    Nfkc,
    /// Compatibility decomposition.
    Nfkd,
}

impl Form {
    /// All four forms, in the order NFC, NFD, NFKC, NFKD.
    pub const ALL: [Form; 4] = [Form::Nfc, Form::Nfd, Form::Nfkc, Form::Nfkd];

    /// `"NFC"`, `"NFD"`, `"NFKC"` or `"NFKD"`.
    pub fn name(self) -> &'static str {
        match self {
            Form::Nfc => "NFC",
            Form::Nfd => "NFD",
            Form::Nfkc => "NFKC",
            Form::Nfkd => "NFKD",
        }
    }

    /// Parses `nfc`, `NFD`, `nfkc`, `NFKD` (any case).
    pub fn from_name(s: &str) -> Option<Form> {
        Form::ALL
            .into_iter()
            .find(|f| f.name().eq_ignore_ascii_case(s))
    }

    /// True for NFKC and NFKD.
    pub fn is_compatibility(self) -> bool {
        matches!(self, Form::Nfkc | Form::Nfkd)
    }

    /// True for NFC and NFKC.
    pub fn is_composed(self) -> bool {
        matches!(self, Form::Nfc | Form::Nfkc)
    }

    fn masks(self) -> (u8, u8) {
        match self {
            Form::Nfc => (NFC_NO, NFC_MAYBE),
            Form::Nfd => (NFD_NO, 0),
            Form::Nfkc => (NFKC_NO, NFKC_MAYBE),
            Form::Nfkd => (NFKD_NO, 0),
        }
    }
}

impl fmt::Display for Form {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[inline]
fn lookup(c: char) -> (u8, u8) {
    let cp = c as u32;
    if cp >= tables::LIMIT {
        return (0, 0);
    }
    let block = tables::INDEX[(cp >> tables::SHIFT) as usize] as usize;
    let i = (block << tables::SHIFT) | (cp as usize & ((1 << tables::SHIFT) - 1));
    (tables::CCC[i], tables::FLAGS[i])
}

/// Canonical_Combining_Class of `c` (0 for starters).
#[inline]
pub fn ccc(c: char) -> u8 {
    lookup(c).0
}

fn is_unassigned(c: char) -> bool {
    let cp = c as u32;
    if cp < tables::LIMIT {
        return lookup(c).1 & UNASSIGNED != 0;
    }
    tables::UNASSIGNED_HI
        .binary_search_by(|&(lo, hi)| {
            if hi < cp {
                core::cmp::Ordering::Less
            } else if lo > cp {
                core::cmp::Ordering::Greater
            } else {
                core::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

#[inline]
fn table_decomposition(
    keys: &[u32],
    loc: &[u32],
    pool: &'static [char],
    c: char,
) -> Option<(usize, &'static [char])> {
    let i = keys.binary_search(&(c as u32)).ok()?;
    let l = loc[i];
    let off = (l >> 8) as usize;
    Some((i, &pool[off..off + (l & 0xFF) as usize]))
}

#[inline]
fn hangul_parts(cp: u32) -> Option<[u32; 3]> {
    if !(S_BASE..S_BASE + S_COUNT).contains(&cp) {
        return None;
    }
    let s = cp - S_BASE;
    let t = s % T_COUNT;
    Some([
        L_BASE + s / N_COUNT,
        V_BASE + (s % N_COUNT) / T_COUNT,
        if t == 0 { 0 } else { T_BASE + t },
    ])
}

#[inline]
fn compose_pair(a: char, b: char) -> Option<char> {
    let (a32, b32) = (a as u32, b as u32);
    if (V_BASE..V_BASE + V_COUNT).contains(&b32) {
        if (L_BASE..L_BASE + L_COUNT).contains(&a32) {
            return char::from_u32(S_BASE + ((a32 - L_BASE) * V_COUNT + (b32 - V_BASE)) * T_COUNT);
        }
    } else if (T_BASE + 1..T_BASE + T_COUNT).contains(&b32)
        && (S_BASE..S_BASE + S_COUNT).contains(&a32)
        && (a32 - S_BASE) % T_COUNT == 0
    {
        return char::from_u32(a32 + (b32 - T_BASE));
    }
    let key = ((a32 as u64) << 21) | b32 as u64;
    let i = tables::COMP_KEY.binary_search(&key).ok()?;
    Some(tables::COMP_VAL[i])
}

/// Pushes `(char, ccc)` keeping each run of non-starters stably sorted by ccc.
#[inline]
fn push_ordered(buf: &mut Vec<(char, u8)>, c: char, cc: u8) {
    buf.push((c, cc));
    if cc == 0 {
        return;
    }
    let mut i = buf.len() - 1;
    while i > 0 && buf[i - 1].1 > cc {
        buf.swap(i - 1, i);
        i -= 1;
    }
}

/// Full decomposition of `c` appended to `buf` in canonical order.
#[inline]
fn decompose_char(c: char, compat: bool, buf: &mut Vec<(char, u8)>) {
    let (cc, flags) = lookup(c);
    let no = if compat { NFKD_NO } else { NFD_NO };
    if flags & no == 0 {
        push_ordered(buf, c, cc);
        return;
    }
    if let Some([l, v, t]) = hangul_parts(c as u32) {
        for p in [l, v, t] {
            if let Some(ch) = char::from_u32(p).filter(|_| p != 0) {
                buf.push((ch, 0));
            }
        }
        return;
    }
    let d = if compat {
        table_decomposition(
            &tables::COMPAT_CP,
            &tables::COMPAT_LOC,
            &tables::COMPAT_POOL,
            c,
        )
    } else {
        table_decomposition(
            &tables::CANON_CP,
            &tables::CANON_LOC,
            &tables::CANON_POOL,
            c,
        )
    };
    match d {
        Some((_, seq)) => {
            for &d in seq {
                push_ordered(buf, d, ccc(d));
            }
        }
        None => push_ordered(buf, c, cc),
    }
}

/// Canonical composition (UAX #15 D117) of a canonically ordered sequence.
fn compose(buf: &mut Vec<(char, u8)>) {
    let mut w = 0usize;
    let mut starter: Option<usize> = None;
    // ccc of the last character kept after the starter (None: adjacent).
    let mut last_cc: Option<u8> = None;
    for r in 0..buf.len() {
        let (c, cc) = buf[r];
        if let Some(si) = starter {
            let unblocked = match last_cc {
                None => true,
                Some(l) => l < cc,
            };
            if unblocked && lookup(c).1 & NFC_MAYBE != 0 {
                if let Some(composite) = compose_pair(buf[si].0, c) {
                    buf[si].0 = composite;
                    continue;
                }
            }
        }
        if cc == 0 {
            starter = Some(w);
            last_cc = None;
        } else {
            last_cc = Some(cc);
        }
        buf[w] = (c, cc);
        w += 1;
    }
    buf.truncate(w);
}

/// Result of the quick check (UAX #15 §9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IsNormalized {
    /// The string is in the form.
    Yes,
    /// The string is not in the form.
    No,
    /// Only the full algorithm can tell (NFC and NFKC only).
    Maybe,
}

/// Quick check plus the byte offset up to which the string is known to be
/// final in this form (the start of the last stable starter before the first
/// character that is not `Yes`).
fn quick_check_prefix(form: Form, s: &str) -> (IsNormalized, usize) {
    let (no, maybe) = form.masks();
    let mut result = IsNormalized::Yes;
    let mut last_cc = 0u8;
    let mut safe = 0usize;
    let b = s.as_bytes();
    let mut rest = s.chars();
    while let Some(c) = rest.next() {
        if (c as u32) < 0x80 {
            let i = s.len() - rest.as_str().len() - 1;
            let j = ascii_run_end(b, i);
            last_cc = 0;
            if result == IsNormalized::Yes {
                safe = j - 1;
            }
            rest = s[j..].chars();
            continue;
        }
        let (cc, flags) = lookup(c);
        if cc != 0 && last_cc > cc {
            return (IsNormalized::No, safe);
        }
        if flags & no != 0 {
            return (IsNormalized::No, safe);
        }
        if flags & maybe != 0 {
            result = IsNormalized::Maybe;
        } else if cc == 0 && result == IsNormalized::Yes {
            safe = s.len() - rest.as_str().len() - c.len_utf8();
        }
        last_cc = cc;
    }
    (result, safe)
}

/// End of the run of ASCII bytes starting at `i`: byte by byte for short runs
/// (a space between words), 8 bytes at a time once the run is long.
#[inline]
fn ascii_run_end(b: &[u8], mut i: usize) -> usize {
    let start = i;
    while i < b.len() && b[i] < 0x80 {
        i += 1;
        if i - start == 16 {
            while let Some(w) = b.get(i..i + 8) {
                let mut word = [0u8; 8];
                word.copy_from_slice(w);
                if u64::from_le_bytes(word) & 0x8080_8080_8080_8080 != 0 {
                    break;
                }
                i += 8;
            }
        }
    }
    i
}

/// The UAX #15 quick check. `Maybe` happens only for NFC and NFKC.
pub fn quick_check(form: Form, s: &str) -> IsNormalized {
    quick_check_prefix(form, s).0
}

/// The whole-string algorithm of UAX #15: decompose everything, reorder, then
/// compose. Kept as the reference the segmented path is tested against.
fn normalize_simple_into(form: Form, s: &str, out: &mut String) {
    let compat = form.is_compatibility();
    let mut buf: Vec<(char, u8)> = Vec::with_capacity(s.len() + 8);
    for c in s.chars() {
        decompose_char(c, compat, &mut buf);
    }
    if form.is_composed() {
        compose(&mut buf);
    }
    out.reserve(buf.len());
    out.extend(buf.iter().map(|&(c, _)| c));
}

/// The reference algorithm (no quick check, no segmentation). For tests and
/// oracles; `normalize` gives the same result faster.
#[doc(hidden)]
pub fn normalize_simple(form: Form, s: &str) -> String {
    let mut out = String::new();
    normalize_simple_into(form, s, &mut out);
    out
}

/// Writes the composed buffer and empties it.
#[inline]
fn flush(buf: &mut Vec<(char, u8)>, composed: bool, out: &mut String) {
    match buf.len() {
        0 => return,
        1 => out.push(buf[0].0),
        _ => {
            if composed {
                compose(buf);
            }
            out.extend(buf.iter().map(|&(c, _)| c));
        }
    }
    buf.clear();
}

/// Streaming normalization. The buffer holds one segment: for NFD/NFKD a run
/// of non-starters (a starter can be written at once, nothing reorders past
/// it); for NFC/NFKC the decomposition of everything since the last
/// `boundary_before` character. Runs of ASCII are copied as they are.
fn normalize_into(form: Form, s: &str, out: &mut String) {
    let compat = form.is_compatibility();
    let composed = form.is_composed();
    let (no, _) = form.masks();
    let mut buf: Vec<(char, u8)> = Vec::new();
    let bytes = s.as_bytes();
    let mut rest = s.chars();
    while let Some(c) = rest.next() {
        if (c as u32) < 0x80 {
            // ASCII: a boundary in every form. Copy the run; in NFC/NFKC keep
            // its last character back as the possible base of what follows.
            let i = s.len() - rest.as_str().len() - 1;
            flush(&mut buf, composed, out);
            let j = ascii_run_end(bytes, i);
            if composed {
                out.push_str(&s[i..j - 1]);
                buf.push((bytes[j - 1] as char, 0));
            } else {
                out.push_str(&s[i..j]);
            }
            rest = s[j..].chars();
            continue;
        }
        let (cc, flags) = lookup(c);
        if composed {
            // Conjoining jamo L V (T), the shape of NFD Korean: compose
            // directly (they are adjacent starters, nothing can block them).
            let cp = c as u32;
            if (L_BASE..L_BASE + L_COUNT).contains(&cp) {
                let is_v = |v: &char| (V_BASE..V_BASE + V_COUNT).contains(&(*v as u32));
                if let Some(v) = rest.as_str().chars().next().filter(is_v) {
                    rest.next();
                    let mut syl =
                        S_BASE + ((cp - L_BASE) * V_COUNT + (v as u32 - V_BASE)) * T_COUNT;
                    let is_t = |t: &char| (T_BASE + 1..T_BASE + T_COUNT).contains(&(*t as u32));
                    if let Some(t) = rest.as_str().chars().next().filter(is_t) {
                        rest.next();
                        syl += t as u32 - T_BASE;
                    }
                    flush(&mut buf, true, out);
                    buf.push((char::from_u32(syl).unwrap_or('\u{FFFD}'), 0));
                    continue;
                }
            }
            if boundary_before(form, c) {
                flush(&mut buf, true, out);
            }
            if flags & no == 0 && flags & NFKD_NO == 0 && flags & NFD_NO == 0 {
                push_ordered(&mut buf, c, cc);
            } else {
                decompose_char(c, compat, &mut buf);
            }
            continue;
        }
        // NFD / NFKD.
        if flags & no == 0 {
            if cc == 0 {
                flush(&mut buf, false, out);
                out.push(c);
            } else {
                push_ordered(&mut buf, c, cc);
            }
            continue;
        }
        if let Some([l, v, t]) = hangul_parts(c as u32) {
            flush(&mut buf, false, out);
            for p in [l, v, t] {
                if let Some(ch) = char::from_u32(p).filter(|_| p != 0) {
                    out.push(ch);
                }
            }
            continue;
        }
        let d = if compat {
            table_decomposition(
                &tables::COMPAT_CP,
                &tables::COMPAT_LOC,
                &tables::COMPAT_POOL,
                c,
            )
        } else {
            table_decomposition(
                &tables::CANON_CP,
                &tables::CANON_LOC,
                &tables::CANON_POOL,
                c,
            )
        };
        for &d in d.map_or(&[][..], |(_, seq)| seq) {
            let dc = ccc(d);
            if dc == 0 {
                flush(&mut buf, false, out);
                out.push(d);
            } else {
                push_ordered(&mut buf, d, dc);
            }
        }
    }
    flush(&mut buf, composed, out);
}

/// Normalizes `s`, borrowing it when it is already in `form`.
pub fn normalize_cow(form: Form, s: &str) -> Cow<'_, str> {
    let (qc, safe) = quick_check_prefix(form, s);
    if qc == IsNormalized::Yes {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len() + 16);
    out.push_str(&s[..safe]);
    normalize_into(form, &s[safe..], &mut out);
    if out == s {
        Cow::Borrowed(s)
    } else {
        Cow::Owned(out)
    }
}

/// Normalizes `s` to `form`.
pub fn normalize(form: Form, s: &str) -> String {
    normalize_cow(form, s).into_owned()
}

/// NFC: canonical decomposition, then canonical composition.
pub fn nfc(s: &str) -> String {
    normalize(Form::Nfc, s)
}

/// NFD: canonical decomposition.
pub fn nfd(s: &str) -> String {
    normalize(Form::Nfd, s)
}

/// NFKC: compatibility decomposition, then canonical composition.
pub fn nfkc(s: &str) -> String {
    normalize(Form::Nfkc, s)
}

/// NFKD: compatibility decomposition.
pub fn nfkd(s: &str) -> String {
    normalize(Form::Nfkd, s)
}

/// True if `s` is already in `form` (quick check, then the full algorithm
/// when the quick check says `Maybe`).
pub fn is_normalized(form: Form, s: &str) -> bool {
    match quick_check_prefix(form, s) {
        (IsNormalized::Yes, _) => true,
        (IsNormalized::No, _) => false,
        (IsNormalized::Maybe, safe) => {
            let mut out = String::with_capacity(s.len() - safe);
            normalize_into(form, &s[safe..], &mut out);
            out == s[safe..]
        }
    }
}

/// How two strings relate under normalization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Equivalence {
    /// The same code points.
    Identical,
    /// Different code points, canonically equivalent: NFC (and NFD) of both
    /// are equal. They are the same text; only the encoding differs
    /// (precomposed vs. combining marks, mark order, Hangul syllables vs. jamo,
    /// singletons such as U+212B ANGSTROM SIGN).
    Canonical,
    /// Not canonically equivalent, but NFKC (and NFKD) of both are equal: they
    /// look alike or mean the same (full-width, ligature, superscript, `㈜`),
    /// but they are different text.
    Compatibility,
    /// Different even after NFKC.
    Different,
}

impl Equivalence {
    /// `"identical"`, `"canonical"`, `"compatibility"` or `"different"`.
    pub fn name(self) -> &'static str {
        match self {
            Equivalence::Identical => "identical",
            Equivalence::Canonical => "canonical",
            Equivalence::Compatibility => "compatibility",
            Equivalence::Different => "different",
        }
    }
}

impl fmt::Display for Equivalence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Classifies `a` and `b`: identical, canonically equivalent, equivalent
/// only under compatibility normalization, or different.
pub fn equivalence(a: &str, b: &str) -> Equivalence {
    if a == b {
        Equivalence::Identical
    } else if normalize_cow(Form::Nfd, a) == normalize_cow(Form::Nfd, b) {
        Equivalence::Canonical
    } else if normalize_cow(Form::Nfkd, a) == normalize_cow(Form::Nfkd, b) {
        Equivalence::Compatibility
    } else {
        Equivalence::Different
    }
}

/// `NFD(a) == NFD(b)`, which is the same as `NFC(a) == NFC(b)`.
pub fn canonically_equivalent(a: &str, b: &str) -> bool {
    a == b || normalize_cow(Form::Nfd, a) == normalize_cow(Form::Nfd, b)
}

/// `NFKD(a) == NFKD(b)`, which is the same as `NFKC(a) == NFKC(b)`.
pub fn compatibility_equivalent(a: &str, b: &str) -> bool {
    a == b || normalize_cow(Form::Nfkd, a) == normalize_cow(Form::Nfkd, b)
}

/// True if normalizing `s` gives the same result under every later Unicode
/// version: `s` has no unassigned code points (UAX #15 §11, "Stable Code
/// Points"; the normalization stability policy covers assigned characters
/// only). Unassigned code points are those of Unicode 18.0.0.
pub fn is_stable(s: &str) -> bool {
    !s.chars().any(is_unassigned)
}

/// The decomposition type of a character's own mapping in UnicodeData.txt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecompositionTag {
    /// A canonical mapping (no tag).
    Canonical,
    /// `<font>` and the other compatibility tags, in UnicodeData.txt order.
    Font,
    NoBreak,
    Initial,
    Medial,
    Final,
    Isolated,
    Circle,
    Super,
    Sub,
    Vertical,
    Wide,
    Narrow,
    Small,
    Square,
    Fraction,
    Compat,
}

impl DecompositionTag {
    const ALL: [DecompositionTag; 17] = [
        DecompositionTag::Canonical,
        DecompositionTag::Font,
        DecompositionTag::NoBreak,
        DecompositionTag::Initial,
        DecompositionTag::Medial,
        DecompositionTag::Final,
        DecompositionTag::Isolated,
        DecompositionTag::Circle,
        DecompositionTag::Super,
        DecompositionTag::Sub,
        DecompositionTag::Vertical,
        DecompositionTag::Wide,
        DecompositionTag::Narrow,
        DecompositionTag::Small,
        DecompositionTag::Square,
        DecompositionTag::Fraction,
        DecompositionTag::Compat,
    ];

    /// The UnicodeData.txt spelling without angle brackets (`"wide"`,
    /// `"noBreak"`, ...), and `"canonical"` for a canonical mapping.
    pub fn name(self) -> &'static str {
        match self {
            DecompositionTag::Canonical => "canonical",
            t => tables::TAG_NAMES[t as usize],
        }
    }
}

/// Normalization properties of one character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharInfo {
    pub ch: char,
    /// Canonical_Combining_Class.
    pub ccc: u8,
    /// NFD of the character (the character itself if it has none).
    pub nfd: Vec<char>,
    /// NFKD of the character.
    pub nfkd: Vec<char>,
    /// NFC of the character alone.
    pub nfc: Vec<char>,
    /// NFKC of the character alone.
    pub nfkc: Vec<char>,
    /// Type of the character's own decomposition mapping, if it has one
    /// (Hangul syllables report `Canonical`).
    pub tag: Option<DecompositionTag>,
    /// NFC_Quick_Check, NFD_Quick_Check, NFKC_Quick_Check, NFKD_Quick_Check,
    /// in `Form::ALL` order.
    pub quick_check: [IsNormalized; 4],
    /// Full_Composition_Exclusion: decomposes and never recomposes.
    pub composition_excluded: bool,
    /// General_Category = Cn in Unicode 18.0.0 (normalization of such a code
    /// point may change in a later version).
    pub unassigned: bool,
}

/// Normalization properties of `c`.
pub fn char_info(c: char) -> CharInfo {
    let (cc, flags) = lookup(c);
    let mut one = [String::new(), String::new(), String::new(), String::new()];
    let mut buf = [0u8; 4];
    let alone: &str = c.encode_utf8(&mut buf);
    for (slot, form) in one.iter_mut().zip(Form::ALL) {
        normalize_into(form, alone, slot);
    }
    let tag = if hangul_parts(c as u32).is_some() {
        Some(DecompositionTag::Canonical)
    } else {
        // The compatibility table holds every character that decomposes at all.
        table_decomposition(
            &tables::COMPAT_CP,
            &tables::COMPAT_LOC,
            &tables::COMPAT_POOL,
            c,
        )
        .map(|(i, _)| DecompositionTag::ALL[tables::COMPAT_TAG[i] as usize])
    };
    let qc = |form: Form| {
        let (no, maybe) = form.masks();
        if flags & no != 0 {
            IsNormalized::No
        } else if flags & maybe != 0 {
            IsNormalized::Maybe
        } else {
            IsNormalized::Yes
        }
    };
    let [nfc, nfd, nfkc, nfkd] = one;
    CharInfo {
        ch: c,
        ccc: cc,
        nfd: nfd.chars().collect(),
        nfkd: nfkd.chars().collect(),
        nfc: nfc.chars().collect(),
        nfkc: nfkc.chars().collect(),
        tag,
        quick_check: [qc(Form::Nfc), qc(Form::Nfd), qc(Form::Nfkc), qc(Form::Nfkd)],
        composition_excluded: flags & COMP_EXCL != 0,
        unassigned: is_unassigned(c),
    }
}

/// True if no character before `c` can interact with `c` or anything after it
/// under `form` (ICU's "boundary before"): `c` is a starter, its decomposition
/// starts with a starter, and in NFC/NFKC that starter cannot combine with a
/// preceding character.
fn boundary_before(form: Form, c: char) -> bool {
    let (cc, flags) = lookup(c);
    if cc != 0 {
        return false;
    }
    let (no, _) = form.masks();
    let first = if flags & no == 0 {
        c
    } else if let Some([l, _, _]) = hangul_parts(c as u32) {
        return char::from_u32(l).is_some();
    } else {
        let d = if form.is_compatibility() {
            table_decomposition(
                &tables::COMPAT_CP,
                &tables::COMPAT_LOC,
                &tables::COMPAT_POOL,
                c,
            )
        } else {
            table_decomposition(
                &tables::CANON_CP,
                &tables::CANON_LOC,
                &tables::CANON_POOL,
                c,
            )
        };
        match d {
            Some((_, seq)) if !seq.is_empty() => seq[0],
            _ => c,
        }
    };
    let (fcc, fflags) = lookup(first);
    fcc == 0 && !(form.is_composed() && fflags & NFC_MAYBE != 0)
}

/// Splits `s` into chunks that normalize independently: the normalization
/// of `s` is the concatenation of the normalizations of its chunks.
pub fn chunks(form: Form, s: &str) -> impl Iterator<Item = (usize, &str)> + '_ {
    let mut start = 0usize;
    let mut iter = s.char_indices().peekable();
    core::iter::from_fn(move || {
        if start >= s.len() {
            return None;
        }
        // The first character always belongs to the current chunk.
        iter.next();
        while let Some(&(i, c)) = iter.peek() {
            if boundary_before(form, c) {
                let chunk = (start, &s[start..i]);
                start = i;
                return Some(chunk);
            }
            iter.next();
        }
        let chunk = (start, &s[start..]);
        start = s.len();
        Some(chunk)
    })
}

/// A run of `s` that a normalization form changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Byte range in the input.
    pub start: usize,
    pub end: usize,
    /// What the form turns the run into.
    pub normalized: String,
    /// The main reason (`Decomposes` over `Composes` over `Reordered`).
    pub reason: ChangeReason,
}

/// Why a run is not in a normalization form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChangeReason {
    /// A character in it decomposes (canonically, or under compatibility for
    /// NFKC/NFKD) and does not come back as itself.
    Decomposes,
    /// Characters combine into a precomposed one (NFC/NFKC), like jamo into
    /// a Hangul syllable or a base letter and a combining accent.
    Composes,
    /// Combining marks are out of canonical order.
    Reordered,
}

impl ChangeReason {
    /// `"decomposes"`, `"composes"` or `"reordered"`.
    pub fn name(self) -> &'static str {
        match self {
            ChangeReason::Decomposes => "decomposes",
            ChangeReason::Composes => "composes",
            ChangeReason::Reordered => "reordered",
        }
    }
}

/// The runs of `s` that `form` changes, in input order. Empty if and only if
/// `s` is already in `form`.
pub fn explain(form: Form, s: &str) -> Vec<Change> {
    let mut changes = Vec::new();
    let (qc, safe) = quick_check_prefix(form, s);
    if qc == IsNormalized::Yes {
        return changes;
    }
    let (no, _) = form.masks();
    for (off, chunk) in chunks(form, &s[safe..]) {
        let mut out = String::new();
        normalize_into(form, chunk, &mut out);
        if out == chunk {
            continue;
        }
        // Characters flagged No for the form never appear in its output.
        let reason = if chunk.chars().any(|c| lookup(c).1 & no != 0) {
            ChangeReason::Decomposes
        } else if out.chars().count() < chunk.chars().count() {
            ChangeReason::Composes
        } else {
            ChangeReason::Reordered
        };
        changes.push(Change {
            start: safe + off,
            end: safe + off + chunk.len(),
            normalized: out,
            reason,
        });
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn hangul() {
        assert_eq!(nfd("한"), "\u{1112}\u{1161}\u{11AB}");
        assert_eq!(nfc("\u{1112}\u{1161}\u{11AB}"), "한");
        assert_eq!(nfc("\u{1112}\u{1161}"), "하");
        // A jongseong never attaches to a syllable that already has one.
        assert_eq!(nfc("한\u{11AB}"), "한\u{11AB}");
        // Compatibility jamo become conjoining jamo under NFKC, which then compose.
        assert_eq!(nfkc("\u{314E}\u{314F}"), "하");
    }

    #[test]
    fn chained_composites() {
        // U+113C5 = U+113C2 U+113C2: a precomposed character that can still
        // combine with the character before it.
        let s = "\u{113C2}\u{113C5}";
        assert_eq!(quick_check(Form::Nfc, s), IsNormalized::Maybe);
        assert!(!is_normalized(Form::Nfc, s));
        assert_eq!(nfc(s), "\u{113C5}\u{113C2}");
    }

    #[test]
    fn forms() {
        assert_eq!(Form::from_name("nfkc"), Some(Form::Nfkc));
        assert_eq!(Form::Nfkd.to_string(), "NFKD");
        assert_eq!(nfc("\u{212B}"), "\u{C5}");
        assert_eq!(nfkc("ﬁ"), "fi");
        assert_eq!(equivalence("ﬁ", "fi"), Equivalence::Compatibility);
        assert_eq!(equivalence("a", "b"), Equivalence::Different);
    }
}
