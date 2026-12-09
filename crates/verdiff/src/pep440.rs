//! PEP 440 versions as Python `packaging` reads them.
//!
//! [`accepts`] is a faithful matcher of `packaging`'s `VERSION_PATTERN`
//! (case-insensitive, surrounding whitespace and a leading `v` tolerated).
//! [`parse`] goes further and returns the segments `packaging.version.Version`
//! captures (epoch, release, pre, post, dev, local), normalized the way
//! `packaging` normalizes them, so a caller can tell a post-release from a
//! pre-release or a dev release. [`Pep440`]'s `Display` is `str(Version(s))`.
//! Both are checked against `packaging` in `tests/reference.rs`
//! (research/round25). Full PEP 440 ordering between two versions is out of
//! scope; [`Pep440::position`] orders a version against its own release.
//!
//! Grammar (all segments after `release` optional):
//! ```text
//! v? (epoch: [0-9]+ '!')? release: [0-9]+ ('.' [0-9]+)*
//!   pre:  [-_.]? (a|b|c|rc|alpha|beta|pre|preview) [-_.]? [0-9]*
//!   post: ('-' [0-9]+) | ([-_.]? (post|rev|r) [-_.]? [0-9]*)
//!   dev:  [-_.]? dev [-_.]? [0-9]*
//!   local:'+' [0-9a-z]+ ([-_.] [0-9a-z]+)*
//! ```

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

fn is_sep(b: u8) -> bool {
    b == b'-' || b == b'_' || b == b'.'
}

/// End positions after an optional single `[-_.]` separator (always includes
/// `pos` for "no separator").
fn opt_sep(b: &[u8], pos: usize) -> Vec<usize> {
    if pos < b.len() && is_sep(b[pos]) {
        vec![pos, pos + 1]
    } else {
        vec![pos]
    }
}

/// End positions after `[0-9]*` (every count from 0 up to the full run).
fn opt_digits(b: &[u8], pos: usize) -> Vec<usize> {
    let mut end = pos;
    while end < b.len() && b[end].is_ascii_digit() {
        end += 1;
    }
    (pos..=end).collect()
}

fn digits1(b: &[u8], pos: usize) -> Option<usize> {
    let mut end = pos;
    while end < b.len() && b[end].is_ascii_digit() {
        end += 1;
    }
    if end > pos {
        Some(end)
    } else {
        None
    }
}

fn lit(b: &[u8], pos: usize, word: &str) -> Option<usize> {
    let w = word.as_bytes();
    if pos + w.len() <= b.len() && &b[pos..pos + w.len()] == w {
        Some(pos + w.len())
    } else {
        None
    }
}

/// `[0-9]+ ('.' [0-9]+)*` — all valid end positions (after each group).
fn release_ends(b: &[u8], pos: usize) -> Vec<usize> {
    let mut ends = Vec::new();
    let Some(mut cur) = digits1(b, pos) else {
        return ends;
    };
    ends.push(cur);
    while cur < b.len() && b[cur] == b'.' {
        if let Some(n) = digits1(b, cur + 1) {
            cur = n;
            ends.push(cur);
        } else {
            break;
        }
    }
    ends
}

const PRE_LABELS: &[&str] = &["alpha", "beta", "preview", "pre", "rc", "a", "b", "c"];
const POST_LABELS: &[&str] = &["post", "rev", "r"];

/// pre = `[-_.]? (label) [-_.]? [0-9]*` — present ends (absent handled by caller).
fn pre_ends(b: &[u8], pos: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for s1 in opt_sep(b, pos) {
        for label in PRE_LABELS {
            if let Some(after_label) = lit(b, s1, label) {
                for s2 in opt_sep(b, after_label) {
                    for e in opt_digits(b, s2) {
                        out.push(e);
                    }
                }
            }
        }
    }
    out
}

/// post = `('-' [0-9]+)` | `([-_.]? (post|rev|r) [-_.]? [0-9]*)`.
fn post_ends(b: &[u8], pos: usize) -> Vec<usize> {
    let mut out = Vec::new();
    // implicit post: '-' digits
    if pos < b.len() && b[pos] == b'-' {
        if let Some(e) = digits1(b, pos + 1) {
            out.push(e);
        }
    }
    for s1 in opt_sep(b, pos) {
        for label in POST_LABELS {
            if let Some(after_label) = lit(b, s1, label) {
                for s2 in opt_sep(b, after_label) {
                    for e in opt_digits(b, s2) {
                        out.push(e);
                    }
                }
            }
        }
    }
    out
}

/// dev = `[-_.]? dev [-_.]? [0-9]*`.
fn dev_ends(b: &[u8], pos: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for s1 in opt_sep(b, pos) {
        if let Some(after) = lit(b, s1, "dev") {
            for s2 in opt_sep(b, after) {
                for e in opt_digits(b, s2) {
                    out.push(e);
                }
            }
        }
    }
    out
}

/// local = `'+' [0-9a-z]+ ([-_.] [0-9a-z]+)*`.
fn local_end(b: &[u8], pos: usize) -> Option<usize> {
    if pos >= b.len() || b[pos] != b'+' {
        return None;
    }
    let alnum = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    let mut cur = pos + 1;
    let start = cur;
    while cur < b.len() && alnum(b[cur]) {
        cur += 1;
    }
    if cur == start {
        return None;
    }
    loop {
        if cur < b.len() && is_sep(b[cur]) {
            let seg = cur + 1;
            let mut c2 = seg;
            while c2 < b.len() && alnum(b[c2]) {
                c2 += 1;
            }
            if c2 == seg {
                return None; // separator with no following segment
            }
            cur = c2;
        } else {
            break;
        }
    }
    Some(cur)
}

/// Accept `s` as a PEP 440 version.
pub fn accepts(s: &str) -> bool {
    // ^\s* ... \s*$, case-insensitive, optional leading v.
    let trimmed = s.trim_matches(|c: char| c.is_ascii_whitespace());
    let lowered = trimmed.to_ascii_lowercase();
    let body = lowered.strip_prefix('v').unwrap_or(&lowered);
    let b = body.as_bytes();

    // optional epoch
    let mut start = 0usize;
    if let Some(bang) = body.find('!') {
        if digits1(b, 0) == Some(bang) {
            start = bang + 1;
        } else {
            // '!' present but not a clean epoch -> cannot match
            return false;
        }
    }

    let len = b.len();
    for rel in release_ends(b, start) {
        // pre: present or absent
        let mut after_pre = vec![rel];
        after_pre.extend(pre_ends(b, rel));
        for p1 in after_pre {
            let mut after_post = vec![p1];
            after_post.extend(post_ends(b, p1));
            for p2 in after_post {
                let mut after_dev = vec![p2];
                after_dev.extend(dev_ends(b, p2));
                for p3 in after_dev {
                    if p3 == len {
                        return true;
                    }
                    if let Some(e) = local_end(b, p3) {
                        if e == len {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Structured parse: the groups packaging's regex captures, in the order its
// backtracking engine finds them.
// ---------------------------------------------------------------------------

/// A normalized pre-release label (`packaging` folds `alpha`→`a`, `beta`→`b`,
/// and `c`/`pre`/`preview`→`rc`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PreLabel {
    /// `a` (also spelled `alpha`).
    Alpha,
    /// `b` (also spelled `beta`).
    Beta,
    /// `rc` (also spelled `c`, `pre`, `preview`).
    Rc,
}

impl PreLabel {
    /// The normalized spelling: `a`, `b` or `rc`.
    pub fn as_str(self) -> &'static str {
        match self {
            PreLabel::Alpha => "a",
            PreLabel::Beta => "b",
            PreLabel::Rc => "rc",
        }
    }
}

/// A PEP 440 version split into the segments `packaging.version.Version`
/// keeps. Numbers are decimal strings without leading zeros (`"0"` for zero),
/// because PEP 440 numbers are unbounded.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pep440 {
    /// Epoch (`"0"` when absent).
    pub epoch: String,
    /// Release segment, e.g. `["1", "2", "3"]`.
    pub release: Vec<String>,
    /// Pre-release (`a1`, `b0`, `rc2`): label and number (`"0"` when omitted).
    pub pre: Option<(PreLabel, String)>,
    /// Post-release number, from `.post1`, `-post.1`, `-rev1`, `-r1` or the
    /// implicit `-1` form (`"0"` when the label has no number).
    pub post: Option<String>,
    /// Dev-release number (`"0"` when the label has no number).
    pub dev: Option<String>,
    /// Local version label, lowercased, separators folded to `.`, numeric
    /// parts without leading zeros.
    pub local: Option<String>,
}

impl Pep440 {
    /// `packaging`'s `is_prerelease`: a pre-release or a dev release.
    pub fn is_prerelease(&self) -> bool {
        self.pre.is_some() || self.dev.is_some()
    }

    /// `packaging`'s `is_postrelease`.
    pub fn is_postrelease(&self) -> bool {
        self.post.is_some()
    }

    /// `packaging`'s `is_devrelease`.
    pub fn is_devrelease(&self) -> bool {
        self.dev.is_some()
    }

    /// Where this version sorts relative to its own release (same epoch and
    /// release, no other segment) under PEP 440: `Less` for a pre-release or
    /// a dev release of it, `Greater` for a post-release (even `.postN.devM`)
    /// or a local version, `Equal` when it is the release itself.
    pub fn position(&self) -> Ordering {
        if self.pre.is_some() {
            Ordering::Less
        } else if self.post.is_some() {
            Ordering::Greater
        } else if self.dev.is_some() {
            Ordering::Less
        } else if self.local.is_some() {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }
}

/// `str(packaging.version.Version(s))`.
impl fmt::Display for Pep440 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.epoch != "0" {
            write!(f, "{}!", self.epoch)?;
        }
        for (i, r) in self.release.iter().enumerate() {
            if i > 0 {
                f.write_str(".")?;
            }
            f.write_str(r)?;
        }
        if let Some((l, n)) = &self.pre {
            write!(f, "{}{}", l.as_str(), n)?;
        }
        if let Some(n) = &self.post {
            write!(f, ".post{n}")?;
        }
        if let Some(n) = &self.dev {
            write!(f, ".dev{n}")?;
        }
        if let Some(l) = &self.local {
            write!(f, "+{l}")?;
        }
        Ok(())
    }
}

/// Decimal digits without leading zeros (`int(...)` in packaging).
fn norm_num(d: &[u8]) -> String {
    let mut i = 0;
    while i + 1 < d.len() && d[i] == b'0' {
        i += 1;
    }
    d[i..].iter().map(|&c| c as char).collect()
}

/// `[-_.]?` greedy: with the separator first, then without.
fn sep_greedy(b: &[u8], pos: usize) -> Vec<usize> {
    if pos < b.len() && is_sep(b[pos]) {
        vec![pos + 1, pos]
    } else {
        vec![pos]
    }
}

/// `([0-9]+)?` greedy: longest digit run first, down to one digit, then none.
/// Each entry is (end, digits-or-None).
fn num_greedy(b: &[u8], pos: usize) -> Vec<(usize, Option<(usize, usize)>)> {
    let mut end = pos;
    while end < b.len() && b[end].is_ascii_digit() {
        end += 1;
    }
    let mut out: Vec<(usize, Option<(usize, usize)>)> =
        (pos + 1..=end).rev().map(|e| (e, Some((pos, e)))).collect();
    out.push((pos, None));
    out
}

/// One way to match an optional group: where it ends and what it captured.
type Alt<T> = (usize, Option<T>);

/// `(?P<pre>[-_\.]?(?P<pre_l>alpha|a|beta|b|preview|pre|c|rc)[-_\.]?(?P<pre_n>[0-9]+)?)?`
fn pre_alts(b: &[u8], pos: usize) -> Vec<Alt<(PreLabel, String)>> {
    const LABELS: &[(&str, PreLabel)] = &[
        ("alpha", PreLabel::Alpha),
        ("a", PreLabel::Alpha),
        ("beta", PreLabel::Beta),
        ("b", PreLabel::Beta),
        ("preview", PreLabel::Rc),
        ("pre", PreLabel::Rc),
        ("c", PreLabel::Rc),
        ("rc", PreLabel::Rc),
    ];
    let mut out = Vec::new();
    for s1 in sep_greedy(b, pos) {
        for (word, label) in LABELS {
            if let Some(after) = lit(b, s1, word) {
                for s2 in sep_greedy(b, after) {
                    for (e, n) in num_greedy(b, s2) {
                        let n = n.map_or_else(|| "0".into(), |(x, y)| norm_num(&b[x..y]));
                        out.push((e, Some((*label, n))));
                    }
                }
            }
        }
    }
    out.push((pos, None));
    out
}

/// `(?P<post>(?:-(?P<post_n1>[0-9]+))|(?:[-_\.]?(?P<post_l>post|rev|r)[-_\.]?(?P<post_n2>[0-9]+)?))?`
fn post_alts(b: &[u8], pos: usize) -> Vec<Alt<String>> {
    let mut out = Vec::new();
    if pos < b.len() && b[pos] == b'-' {
        for (e, n) in num_greedy(b, pos + 1) {
            if let Some((x, y)) = n {
                out.push((e, Some(norm_num(&b[x..y]))));
            }
        }
    }
    for s1 in sep_greedy(b, pos) {
        for word in ["post", "rev", "r"] {
            if let Some(after) = lit(b, s1, word) {
                for s2 in sep_greedy(b, after) {
                    for (e, n) in num_greedy(b, s2) {
                        let n = n.map_or_else(|| "0".into(), |(x, y)| norm_num(&b[x..y]));
                        out.push((e, Some(n)));
                    }
                }
            }
        }
    }
    out.push((pos, None));
    out
}

/// `(?P<dev>[-_\.]?(?P<dev_l>dev)[-_\.]?(?P<dev_n>[0-9]+)?)?`
fn dev_alts(b: &[u8], pos: usize) -> Vec<Alt<String>> {
    let mut out = Vec::new();
    for s1 in sep_greedy(b, pos) {
        if let Some(after) = lit(b, s1, "dev") {
            for s2 in sep_greedy(b, after) {
                for (e, n) in num_greedy(b, s2) {
                    let n = n.map_or_else(|| "0".into(), |(x, y)| norm_num(&b[x..y]));
                    out.push((e, Some(n)));
                }
            }
        }
    }
    out.push((pos, None));
    out
}

/// packaging's `_parse_local_version` + `str()`: split on `[-_.]`, numeric
/// parts lose leading zeros, joined with `.`.
fn norm_local(l: &[u8]) -> String {
    let mut out = String::new();
    for (i, part) in l.split(|&c| is_sep(c)).enumerate() {
        if i > 0 {
            out.push('.');
        }
        if part.iter().all(|c| c.is_ascii_digit()) {
            out.push_str(&norm_num(part));
        } else {
            out.extend(part.iter().map(|&c| c as char));
        }
    }
    out
}

/// Parse `s` as `packaging.version.Version` does, or `None` if it is not a
/// PEP 440 version. `parse(s).is_some() == accepts(s)` for every `s`.
///
/// ```
/// use verdiff::pep440::{parse, PreLabel};
/// let v = parse("1.2.3-post.1").unwrap();
/// assert_eq!(v.post.as_deref(), Some("1"));
/// assert_eq!(v.to_string(), "1.2.3.post1");
/// assert_eq!(parse("1.0-r1").unwrap().to_string(), "1.0.post1");
/// assert_eq!(parse("1.0-1").unwrap().to_string(), "1.0.post1");
/// assert_eq!(parse("1.0-alpha").unwrap().pre, Some((PreLabel::Alpha, "0".into())));
/// assert_eq!(parse("1.0.dev").unwrap().to_string(), "1.0.dev0");
/// ```
pub fn parse(s: &str) -> Option<Pep440> {
    let trimmed = s.trim_matches(|c: char| c.is_ascii_whitespace());
    let lowered = trimmed.to_ascii_lowercase();
    let body = lowered.strip_prefix('v').unwrap_or(&lowered);
    let b = body.as_bytes();

    let mut start = 0usize;
    let mut epoch = String::from("0");
    if let Some(bang) = body.find('!') {
        if digits1(b, 0) == Some(bang) {
            epoch = norm_num(&b[..bang]);
            start = bang + 1;
        } else {
            return None;
        }
    }

    // The release segment is maximal: nothing that may follow it starts with
    // a digit, so a shorter release can never complete a match.
    let rel_end = *release_ends(b, start).last()?;
    let release: Vec<String> = b[start..rel_end].split(|&c| c == b'.').map(norm_num).collect();

    let len = b.len();
    for (p1, pre) in pre_alts(b, rel_end) {
        for (p2, post) in post_alts(b, p1) {
            for (p3, dev) in dev_alts(b, p2) {
                let local = if p3 == len {
                    None
                } else {
                    match local_end(b, p3) {
                        Some(e) if e == len => Some(norm_local(&b[p3 + 1..e])),
                        _ => continue,
                    }
                };
                return Some(Pep440 { epoch, release, pre, post, dev, local });
            }
        }
    }
    None
}
