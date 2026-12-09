//! Text rules of SPEC.md section 2: the white space set, the clean form of a line, rosters,
//! single-line fields, secrets and public values.

use crate::error::Error;
use crate::nfc::nfc;
use crate::sha256::sha256;
use alloc::string::String;
use alloc::vec::Vec;

/// Most entries in a roster (or a slot list).
pub const MAX_ENTRIES: usize = 1_000_000;
/// Most UTF-8 bytes in one roster entry, title, note, tier label, public value or its
/// description, after cleaning.
pub const MAX_LINE_BYTES: usize = 1000;
/// Most bytes in a secret.
pub const MAX_SECRET_BYTES: usize = 256;
/// Secrets shorter than this get a warning (SPEC.md section 4: 32 hex digits recommended).
pub const MIN_GOOD_SECRET_BYTES: usize = 16;

/// The Unicode `White_Space` characters (PropList.txt; unchanged since Unicode 6.3).
pub fn is_white(c: char) -> bool {
    matches!(c,
        '\u{9}'..='\u{D}' | ' ' | '\u{85}' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}'
        | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}')
}

/// Control characters a line may not hold: C0 and C1 controls other than white space, and DEL.
pub fn is_forbidden(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{8}' | '\u{E}'..='\u{1F}' | '\u{7F}'..='\u{84}' | '\u{86}'..='\u{9F}')
}

/// SPEC.md 2.2: NFC, every run of white space (line breaks included) becomes one U+0020,
/// then leading and trailing spaces go. May return an empty string. Fails on a forbidden
/// control character (returns it).
pub fn clean(s: &str) -> Result<String, char> {
    if let Some(c) = s.chars().find(|&c| is_forbidden(c)) {
        return Err(c);
    }
    let n = nfc(s);
    let mut out = String::with_capacity(n.len());
    let mut pending_space = false;
    for c in n.chars() {
        if is_white(c) {
            pending_space = !out.is_empty();
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(c);
        }
    }
    Ok(out)
}

/// SPEC.md 2.3: whether `s` is a well-formed record line value: not empty, no forbidden
/// control, no white space other than single U+0020 between other characters. Needs no
/// Unicode tables (NFC is not checked here; see [`crate::nfc::is_nfc`]).
pub fn is_clean_line(s: &str) -> bool {
    if s.is_empty() || s.starts_with(' ') || s.ends_with(' ') || s.len() > MAX_LINE_BYTES {
        return false;
    }
    let mut prev_space = false;
    for c in s.chars() {
        if is_forbidden(c) || (is_white(c) && c != ' ') {
            return false;
        }
        let sp = c == ' ';
        if sp && prev_space {
            return false;
        }
        prev_space = sp;
    }
    true
}

/// A single-line field (title, note, tier label, public value description): cleaned,
/// not empty, at most [`MAX_LINE_BYTES`].
pub fn field(what: &'static str, s: &str) -> Result<String, Error> {
    let c = clean(s).map_err(|ch| Error::Control { what, line: 0, ch })?;
    if c.is_empty() {
        return Err(Error::Empty { what });
    }
    if c.len() > MAX_LINE_BYTES {
        return Err(Error::TooLong { what, line: 0, bytes: c.len() });
    }
    Ok(c)
}

/// A normalized list of entries: a roster (people) or a slot list (parking spaces, flats).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roster {
    entries: Vec<String>,
}

impl Roster {
    /// SPEC.md 2.4: strip one leading byte order mark, split at LF, CR LF and CR, clean every
    /// line, drop the empty ones. `what` names the list in errors ("roster" or "slots").
    pub fn parse_as(what: &'static str, text: &str) -> Result<Roster, Error> {
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let mut entries = Vec::new();
        for (i, raw) in split_lines(text).enumerate() {
            let line = i + 1;
            let c = clean(raw).map_err(|ch| Error::Control { what, line, ch })?;
            if c.is_empty() {
                continue;
            }
            if c.len() > MAX_LINE_BYTES {
                return Err(Error::TooLong { what, line, bytes: c.len() });
            }
            if entries.len() == MAX_ENTRIES {
                return Err(Error::TooMany { what, max: MAX_ENTRIES });
            }
            entries.push(c);
        }
        if entries.is_empty() {
            return Err(Error::Empty { what });
        }
        Ok(Roster { entries })
    }

    /// [`Roster::parse_as`] for a roster of people.
    pub fn parse(text: &str) -> Result<Roster, Error> {
        Self::parse_as("roster", text)
    }

    /// [`Roster::parse_as`] from bytes that must be UTF-8.
    pub fn parse_bytes_as(what: &'static str, bytes: &[u8]) -> Result<Roster, Error> {
        let text = core::str::from_utf8(bytes).map_err(|e| Error::Utf8 { what, offset: e.valid_up_to() })?;
        Self::parse_as(what, text)
    }

    /// Entries already in clean form (each passes [`is_clean_line`]), for example the lines
    /// of a record. Does not clean; fails on the first line that is not clean.
    pub fn from_clean(what: &'static str, lines: Vec<String>) -> Result<Roster, Error> {
        if lines.is_empty() {
            return Err(Error::Empty { what });
        }
        if lines.len() > MAX_ENTRIES {
            return Err(Error::TooMany { what, max: MAX_ENTRIES });
        }
        if let Some(i) = lines.iter().position(|l| !is_clean_line(l)) {
            return Err(Error::NotClean { what, line: i + 1 });
        }
        Ok(Roster { entries: lines })
    }

    /// The entries, in order.
    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Always false: a roster has at least one entry.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// SPEC.md 2.4: every entry followed by LF. `sha256sum` of a file with exactly these bytes
    /// prints [`Roster::sha256`].
    pub fn canonical(&self) -> String {
        let mut s = String::with_capacity(self.entries.iter().map(|e| e.len() + 1).sum());
        for e in &self.entries {
            s.push_str(e);
            s.push('\n');
        }
        s
    }

    /// SHA-256 of [`Roster::canonical`].
    pub fn sha256(&self) -> [u8; 32] {
        sha256(self.canonical().as_bytes())
    }

    /// Groups of 1-based entry numbers that hold the same text (two people with the same name
    /// are allowed, but the organizer should tell them apart).
    pub fn duplicates(&self) -> Vec<Vec<u32>> {
        let mut idx: Vec<u32> = (0..self.entries.len() as u32).collect();
        idx.sort_by(|&a, &b| self.entries[a as usize].cmp(&self.entries[b as usize]).then(a.cmp(&b)));
        let mut out = Vec::new();
        let mut i = 0;
        while i < idx.len() {
            let mut j = i + 1;
            while j < idx.len() && self.entries[idx[j] as usize] == self.entries[idx[i] as usize] {
                j += 1;
            }
            if j - i > 1 {
                out.push(idx[i..j].iter().map(|&k| k + 1).collect());
            }
            i = j;
        }
        out.sort();
        out
    }
}

/// Splits at LF, CR LF and CR. A final line break does not start another (empty) line,
/// but empty lines are dropped by the callers anyway.
pub fn split_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    core::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        match rest.find(['\n', '\r']) {
            None => {
                let l = rest;
                rest = "";
                Some(l)
            }
            Some(i) => {
                let l = &rest[..i];
                let skip = if rest[i..].starts_with("\r\n") { 2 } else { 1 };
                rest = &rest[i + skip..];
                Some(l)
            }
        }
    })
}

/// SPEC.md 4: a secret is 1 to 256 printable ASCII characters other than space
/// (U+0021..U+007E). White space around it is removed.
pub fn secret(s: &str) -> Result<String, Error> {
    let t = s.trim_matches(is_white);
    if t.is_empty() {
        return Err(Error::Empty { what: "secret" });
    }
    if t.len() > MAX_SECRET_BYTES {
        return Err(Error::TooLong { what: "secret", line: 0, bytes: t.len() });
    }
    if let Some(c) = t.chars().find(|c| !('\u{21}'..='\u{7E}').contains(c)) {
        return Err(Error::SecretChar { ch: c });
    }
    Ok(String::from(t))
}

/// How the public value is written down (SPEC.md 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeaconFormat {
    /// No public value: the organizer alone decides the seed.
    None,
    /// Only the numbers count: `03, 11 · 19 + 7` is `3 11 19 7`.
    Numbers,
    /// Text: cleaned, ASCII letters lower-cased (for hashes and similar).
    Text,
}

impl BeaconFormat {
    /// The name used in the announcement.
    pub fn name(self) -> &'static str {
        match self {
            BeaconFormat::None => "none",
            BeaconFormat::Numbers => "numbers",
            BeaconFormat::Text => "text",
        }
    }

    /// The format with this name.
    pub fn from_name(s: &str) -> Option<BeaconFormat> {
        match s {
            "none" => Some(BeaconFormat::None),
            "numbers" => Some(BeaconFormat::Numbers),
            "text" => Some(BeaconFormat::Text),
            _ => None,
        }
    }
}

/// SPEC.md 5.2: the canonical public value. `numbers`: every run of digits (ASCII or
/// full-width) as a decimal number without leading zeros, joined by one space. `text`:
/// cleaned, then ASCII A-Z lower-cased.
///
/// ```
/// use drawproof::{canonical_beacon, BeaconFormat};
/// assert_eq!(canonical_beacon(BeaconFormat::Numbers, "03, 11, 19, 27, 35, 42 + 보너스 07").unwrap(), "3 11 19 27 35 42 7");
/// assert_eq!(canonical_beacon(BeaconFormat::Text, " 00000000000000000002A7C4 ").unwrap(), "00000000000000000002a7c4");
/// ```
pub fn canonical_beacon(format: BeaconFormat, value: &str) -> Result<String, Error> {
    let out = match format {
        BeaconFormat::None => return Err(Error::UnexpectedBeaconValue),
        BeaconFormat::Numbers => {
            if let Some(c) = value.chars().find(|&c| is_forbidden(c)) {
                return Err(Error::Control { what: "public value", line: 0, ch: c });
            }
            let mut out = String::new();
            let mut run = String::new();
            let flush = |run: &mut String, out: &mut String| {
                if run.is_empty() {
                    return;
                }
                let t = run.trim_start_matches('0');
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(if t.is_empty() { "0" } else { t });
                run.clear();
            };
            for c in value.chars() {
                let d = match c {
                    '0'..='9' => Some(c),
                    '\u{FF10}'..='\u{FF19}' => char::from_u32(c as u32 - 0xFF10 + '0' as u32),
                    _ => None,
                };
                match d {
                    Some(d) => run.push(d),
                    None => flush(&mut run, &mut out),
                }
            }
            flush(&mut run, &mut out);
            if out.is_empty() {
                return Err(Error::BeaconNoNumbers);
            }
            out
        }
        BeaconFormat::Text => {
            let c = clean(value).map_err(|ch| Error::Control { what: "public value", line: 0, ch })?;
            if c.is_empty() {
                return Err(Error::Empty { what: "public value" });
            }
            c.to_ascii_lowercase()
        }
    };
    if out.len() > MAX_LINE_BYTES {
        return Err(Error::TooLong { what: "public value", line: 0, bytes: out.len() });
    }
    Ok(out)
}

/// SPEC.md 5.2 for a verifier: whether `value` is already canonical for `format`, checked
/// without Unicode tables.
pub fn is_canonical_beacon(format: BeaconFormat, value: &str) -> bool {
    match format {
        BeaconFormat::None => false,
        BeaconFormat::Numbers => {
            !value.is_empty()
                && value.len() <= MAX_LINE_BYTES
                && value.split(' ').all(|n| {
                    !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && (n == "0" || !n.starts_with('0'))
                })
        }
        BeaconFormat::Text => is_clean_line(value) && !value.bytes().any(|b| b.is_ascii_uppercase()),
    }
}
