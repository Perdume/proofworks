//! PEP 440 versions as `packaging.version.Version` (26.3) reads, prints and
//! orders them. A wheel file name is only valid when its version is, and pip
//! picks the highest version before it looks at tags.
//!
//! Numbers are kept as decimal strings without leading zeros, because PEP 440
//! numbers are unbounded.

use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use crate::pystr;

/// Pre-release label after normalization (`alpha` → `a`, `c`/`pre`/`preview` → `rc`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Pre {
    /// `a`, `alpha`
    Alpha,
    /// `b`, `beta`
    Beta,
    /// `rc`, `c`, `pre`, `preview`
    Rc,
}

impl Pre {
    fn as_str(self) -> &'static str {
        match self {
            Pre::Alpha => "a",
            Pre::Beta => "b",
            Pre::Rc => "rc",
        }
    }
}

/// One part of a local version label: numbers sort after strings.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum LocalPart {
    /// An alphanumeric part, lowercased.
    Str(String),
    /// An all-digit part, without leading zeros.
    Num(String),
}

/// A parsed PEP 440 version. `Display` is `str(Version(s))`; `Ord` is
/// `packaging`'s ordering (`1.0 == 1.0.0`, `1.0.dev0 < 1.0a0 < 1.0 <
/// 1.0+local < 1.0.post0`).
#[derive(Clone, Debug)]
pub struct Version {
    /// Epoch (`"0"` when absent).
    pub epoch: String,
    /// Release numbers.
    pub release: Vec<String>,
    /// Pre-release label and number.
    pub pre: Option<(Pre, String)>,
    /// Post-release number.
    pub post: Option<String>,
    /// Dev-release number.
    pub dev: Option<String>,
    /// Local version label.
    pub local: Option<Vec<LocalPart>>,
}

fn norm(digits: &[u8]) -> String {
    let s = core::str::from_utf8(digits).unwrap_or("0");
    let t = s.trim_start_matches('0');
    if t.is_empty() {
        String::from("0")
    } else {
        String::from(t)
    }
}

fn is_sep(b: u8) -> bool {
    b == b'.' || b == b'_' || b == b'-'
}

struct Cursor<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Cursor<'a> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn digits(&mut self) -> Option<&'a [u8]> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        if self.i > start {
            Some(&self.b[start..self.i])
        } else {
            None
        }
    }
    fn opt_sep(&mut self) {
        if self.peek().is_some_and(is_sep) {
            self.i += 1;
        }
    }
    fn word(&mut self, w: &str) -> bool {
        if self.b[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            true
        } else {
            false
        }
    }
}

impl Version {
    /// Parse like `packaging.version.Version(s)`; `None` where it raises
    /// `InvalidVersion`.
    pub fn parse(s: &str) -> Option<Version> {
        // Fast path in packaging: only digits and dots.
        if s.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            if s.split('.').any(str::is_empty) {
                return None;
            }
            return Some(Version {
                epoch: String::from("0"),
                release: s.split('.').map(|p| norm(p.as_bytes())).collect(),
                pre: None,
                post: None,
                dev: None,
                local: None,
            });
        }
        // `\s*` (str.isspace) on both sides, then `v?` (case-insensitive),
        // then an ASCII-only, case-insensitive body.
        let t = s.trim_matches(pystr::is_space);
        let t = t.strip_prefix(['v', 'V']).unwrap_or(t);
        if !t.is_ascii() {
            return None;
        }
        let lowered = t.to_ascii_lowercase();
        let mut c = Cursor {
            b: lowered.as_bytes(),
            i: 0,
        };

        // Every optional group in the pattern is possessive (`?+`): the first
        // way it matches is kept, so the parse is a single left-to-right pass.
        let mut epoch = String::from("0");
        let save = c.i;
        if let Some(d) = c.digits() {
            if c.peek() == Some(b'!') {
                epoch = norm(d);
                c.i += 1;
            } else {
                c.i = save;
            }
        }
        let mut release = Vec::new();
        release.push(norm(c.digits()?));
        while c.peek() == Some(b'.') && c.b.get(c.i + 1).is_some_and(|d| d.is_ascii_digit()) {
            c.i += 1;
            release.push(norm(c.digits()?));
        }

        let mut pre = None;
        {
            let save = c.i;
            c.opt_sep();
            let label = [
                ("alpha", Pre::Alpha),
                ("a", Pre::Alpha),
                ("beta", Pre::Beta),
                ("b", Pre::Beta),
                ("preview", Pre::Rc),
                ("pre", Pre::Rc),
                ("c", Pre::Rc),
                ("rc", Pre::Rc),
            ]
            .into_iter()
            .find(|(w, _)| c.word(w));
            match label {
                Some((_, kind)) => {
                    c.opt_sep();
                    let n = c.digits().map(norm).unwrap_or_else(|| String::from("0"));
                    pre = Some((kind, n));
                }
                None => c.i = save,
            }
        }

        let mut post = None;
        {
            let save = c.i;
            if c.peek() == Some(b'-') {
                c.i += 1;
                if let Some(d) = c.digits() {
                    post = Some(norm(d));
                } else {
                    c.i = save;
                }
            }
            if post.is_none() {
                c.opt_sep();
                if ["post", "rev", "r"].into_iter().any(|w| c.word(w)) {
                    c.opt_sep();
                    post = Some(c.digits().map(norm).unwrap_or_else(|| String::from("0")));
                } else {
                    c.i = save;
                }
            }
        }

        let mut dev = None;
        {
            let save = c.i;
            c.opt_sep();
            if c.word("dev") {
                c.opt_sep();
                dev = Some(c.digits().map(norm).unwrap_or_else(|| String::from("0")));
            } else {
                c.i = save;
            }
        }

        let mut local = None;
        if c.peek() == Some(b'+') {
            c.i += 1;
            let mut parts = Vec::new();
            let alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
            let part = |c: &mut Cursor<'_>| -> Option<LocalPart> {
                let start = c.i;
                while c.peek().is_some_and(alnum) {
                    c.i += 1;
                }
                if c.i == start {
                    return None;
                }
                let p = &c.b[start..c.i];
                Some(if p.iter().all(u8::is_ascii_digit) {
                    LocalPart::Num(norm(p))
                } else {
                    LocalPart::Str(String::from(core::str::from_utf8(p).unwrap_or("")))
                })
            };
            parts.push(part(&mut c)?);
            while c.peek().is_some_and(is_sep) && c.b.get(c.i + 1).is_some_and(|&b| alnum(b)) {
                c.i += 1;
                parts.push(part(&mut c)?);
            }
            local = Some(parts);
        }
        if c.i != c.b.len() {
            return None;
        }
        Some(Version {
            epoch,
            release,
            pre,
            post,
            dev,
            local,
        })
    }

    /// `packaging`'s `is_prerelease`: a pre-release or a dev release.
    pub fn is_prerelease(&self) -> bool {
        self.pre.is_some() || self.dev.is_some()
    }

    fn trimmed_release(&self) -> &[String] {
        let mut n = self.release.len();
        while n > 0 && self.release[n - 1] == "0" {
            n -= 1;
        }
        &self.release[..n]
    }

    /// `_cmpkey` suffix: (pre_rank, pre_n, post_rank, post_n, dev_rank, dev_n).
    fn suffix(&self) -> (i8, &str, u8, &str, u8, &str) {
        let (pre_rank, pre_n) = match (&self.pre, &self.post, &self.dev) {
            (None, None, Some(_)) => (-1, "0"),
            (None, _, _) => (3, "0"),
            (Some((kind, n)), _, _) => (*kind as i8, n.as_str()),
        };
        let (post_rank, post_n) = match &self.post {
            None => (0, "0"),
            Some(n) => (1, n.as_str()),
        };
        let (dev_rank, dev_n) = match &self.dev {
            None => (1, "0"),
            Some(n) => (0, n.as_str()),
        };
        (pre_rank, pre_n, post_rank, post_n, dev_rank, dev_n)
    }
}

fn cmp_nums(a: &[String], b: &[String]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        match pystr::cmp_decimal(x, y) {
            Ordering::Equal => {}
            o => return o,
        }
    }
    a.len().cmp(&b.len())
}

fn cmp_local(a: &[LocalPart], b: &[LocalPart]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        let o = match (x, y) {
            (LocalPart::Num(p), LocalPart::Num(q)) => pystr::cmp_decimal(p, q),
            (LocalPart::Str(p), LocalPart::Str(q)) => p.cmp(q),
            (LocalPart::Str(_), LocalPart::Num(_)) => Ordering::Less,
            (LocalPart::Num(_), LocalPart::Str(_)) => Ordering::Greater,
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    a.len().cmp(&b.len())
}

impl Ord for Version {
    fn cmp(&self, other: &Version) -> Ordering {
        let (a, b) = (self.suffix(), other.suffix());
        pystr::cmp_decimal(&self.epoch, &other.epoch)
            .then_with(|| cmp_nums(self.trimmed_release(), other.trimmed_release()))
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| pystr::cmp_decimal(a.1, b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| pystr::cmp_decimal(a.3, b.3))
            .then_with(|| a.4.cmp(&b.4))
            .then_with(|| pystr::cmp_decimal(a.5, b.5))
            .then_with(|| match (&self.local, &other.local) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Less,
                (Some(_), None) => Ordering::Greater,
                (Some(x), Some(y)) => cmp_local(x, y),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Version) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Version) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.epoch != "0" {
            write!(f, "{}!", self.epoch)?;
        }
        for (i, n) in self.release.iter().enumerate() {
            if i > 0 {
                f.write_str(".")?;
            }
            f.write_str(n)?;
        }
        if let Some((kind, n)) = &self.pre {
            write!(f, "{}{}", kind.as_str(), n)?;
        }
        if let Some(n) = &self.post {
            write!(f, ".post{n}")?;
        }
        if let Some(n) = &self.dev {
            write!(f, ".dev{n}")?;
        }
        if let Some(parts) = &self.local {
            f.write_str("+")?;
            for (i, p) in parts.iter().enumerate() {
                if i > 0 {
                    f.write_str(".")?;
                }
                match p {
                    LocalPart::Num(s) | LocalPart::Str(s) => f.write_str(s)?,
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    fn n(s: &str) -> Option<String> {
        Version::parse(s).map(|v| v.to_string())
    }

    #[test]
    fn normal_forms() {
        assert_eq!(n("1.0-1").as_deref(), Some("1.0.post1"));
        assert_eq!(n("v1.0ALPHA"), Some("1.0a0".into()));
        assert_eq!(n("1.0.dev-"), Some("1.0.dev0".into()));
        assert_eq!(n("1.0+Ubuntu-01"), Some("1.0+ubuntu.1".into()));
        assert_eq!(n("1.0+"), None);
        assert_eq!(n("1..0"), None);
        assert_eq!(n(" 1.0\u{3000}"), Some("1.0".into()));
        assert_eq!(n("1.0\u{661}"), None);
    }

    #[test]
    fn ordering() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("1.0.dev0") < v("1.0a0"));
        assert!(v("1.0a0") < v("1.0"));
        assert!(v("1.0") < v("1.0+local"));
        assert!(v("1.0+local") < v("1.0.post0"));
        assert_eq!(v("1.0"), v("1.0.0"));
        assert!(v("1.0+abc") < v("1.0+1"));
        assert!(v("1!0.1") > v("99"));
    }
}
