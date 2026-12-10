//! Multi-standard disagreement detector.
//!
//! The same domain string is resolved by different software under different
//! IDNA standards: browsers use UTS #46 nontransitional processing, Python's
//! built-in codec and Java use IDNA2003, libidn2/curl and Python's `idna`
//! package use IDNA2008. [`compare`] runs all of them and reports whether they
//! agree. The dangerous verdict is [`Verdict::Divergent`]: two standards accept
//! the input and produce *different* ASCII domains, so a check done with one
//! (an allowlist, a blocklist, a same-site test, a certificate name) is about a
//! different host than the request made with the other.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::idna2003;
use crate::idna2008::{self, Category};
use crate::lookup::in_set;
use crate::nfc;
use crate::tables::idna2003 as t32;
use crate::uts46::{self, Status};

/// A standard (and the software that follows it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Standard {
    /// The WHATWG URL Standard domain parser (UTS #46 nontransitional; ASCII
    /// input passes lowercased): Chrome, Firefox, Safari, `new URL()`.
    Browser,
    /// UTS #46 transitional (deprecated; ß -> ss): older ICU/IE-era clients and
    /// libraries that still default to it.
    Uts46Transitional,
    /// IDNA2008 after UTS #46 mapping: libidn2 (curl, wget, glibc with `AI_IDN`),
    /// Python `idna.encode(s, uts46=True)`.
    Idna2008Mapped,
    /// IDNA2008 without mapping: Python `idna.encode(s)`, registry validation.
    Idna2008Strict,
    /// IDNA2003: Python `s.encode("idna")`, Java `java.net.IDN`, GNU libidn 1.x.
    Idna2003,
}

impl Standard {
    /// All standards, in report order.
    pub const ALL: [Standard; 5] = [
        Standard::Browser,
        Standard::Uts46Transitional,
        Standard::Idna2008Mapped,
        Standard::Idna2008Strict,
        Standard::Idna2003,
    ];

    /// Short name.
    pub const fn name(self) -> &'static str {
        match self {
            Standard::Browser => "uts46-browser",
            Standard::Uts46Transitional => "uts46-transitional",
            Standard::Idna2008Mapped => "idna2008-mapped",
            Standard::Idna2008Strict => "idna2008-strict",
            Standard::Idna2003 => "idna2003",
        }
    }

    /// Who uses it.
    pub const fn used_by(self) -> &'static str {
        match self {
            Standard::Browser => "browsers, WHATWG URL, Node new URL()",
            Standard::Uts46Transitional => "legacy UTS #46 transitional clients",
            Standard::Idna2008Mapped => "libidn2 (curl, wget), Python idna uts46=True",
            Standard::Idna2008Strict => "Python idna.encode(), registries",
            Standard::Idna2003 => "Python str.encode('idna'), Java IDN, libidn 1.x",
        }
    }

    /// Converts `domain` to ASCII under this standard.
    pub fn to_ascii(self, domain: &str) -> Result<String, String> {
        match self {
            Standard::Browser => {
                crate::whatwg::domain_to_ascii(domain, false).map_err(|e| e.to_string())
            }
            Standard::Uts46Transitional => {
                let cfg = uts46::Config {
                    transitional: true,
                    ..uts46::Config::BROWSER
                };
                uts46::to_ascii(domain, &cfg).map_err(|e| e.to_string())
            }
            Standard::Idna2008Mapped => {
                idna2008::to_ascii(domain, &idna2008::Config::MAPPED).map_err(|e| e.to_string())
            }
            Standard::Idna2008Strict => {
                idna2008::to_ascii(domain, &idna2008::Config::STRICT).map_err(|e| e.to_string())
            }
            Standard::Idna2003 => idna2003::to_ascii(domain, &idna2003::Config::LOOKUP)
                .map(|s| s.to_ascii_lowercase())
                .map_err(|e| e.to_string()),
        }
    }
}

/// One standard's result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The standard.
    pub standard: Standard,
    /// The ASCII domain (lowercased), or why it was rejected.
    pub result: Result<String, String>,
}

/// Overall agreement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// Every standard gives the same ASCII domain.
    Consistent,
    /// Some standards reject the domain; the ones that accept it agree.
    PartlyRejected,
    /// Every standard rejects it.
    Rejected,
    /// At least two standards accept it and give different ASCII domains.
    Divergent,
}

impl Verdict {
    /// Short name.
    pub const fn name(self) -> &'static str {
        match self {
            Verdict::Consistent => "consistent",
            Verdict::PartlyRejected => "partly-rejected",
            Verdict::Rejected => "rejected",
            Verdict::Divergent => "DIVERGENT",
        }
    }
}

/// Why a code point is treated differently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cause {
    /// A UTS #46 deviation character (ß, ς, ZWNJ, ZWJ): kept by browsers, mapped
    /// to the string by IDNA2003 and transitional processing.
    Deviation(String),
    /// Not assigned in Unicode 3.2: IDNA2003 passes it through unmapped while
    /// UTS #46 maps it to the string (or disallows it, if `None`).
    NewerThanUnicode32(Option<String>),
    /// UTS #46 and nameprep both accept it but map it differently.
    MappedDifferently {
        /// UTS #46 (nontransitional) mapping, after NFC.
        uts46: String,
        /// Nameprep mapping, after Unicode 3.2 NFKC.
        idna2003: String,
    },
    /// Nameprep maps it to a string containing U+002E: under IDNA2003 the label
    /// splits into more labels.
    Idna2003MakesDot(String),
    /// UTS #46 accepts it, IDNA2008 does not (symbols, emoji, compatibility forms).
    Idna2008Rejects(Category),
    /// UTS #46 disallows it, IDNA2003 accepts it.
    OnlyIdna2003Accepts,
    /// A mapped form (uppercase, full-width, compatibility): IDNA2008 without
    /// mapping rejects it, the mapping standards turn it into the string.
    NeedsMapping(String),
}

/// A code point of the input and why the standards disagree on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// The code point.
    pub c: char,
    /// The difference.
    pub cause: Cause,
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "U+{:04X} ", self.c as u32)?;
        match &self.cause {
            Cause::Deviation(m) => {
                write!(
                    f,
                    "deviation: browsers keep it, IDNA2003/transitional map it to {}",
                    show(m)
                )
            }
            Cause::NewerThanUnicode32(Some(m)) => {
                write!(
                    f,
                    "not in Unicode 3.2: IDNA2003 keeps it as is, UTS #46 maps it to {}",
                    show(m)
                )
            }
            Cause::NewerThanUnicode32(None) => {
                f.write_str("not in Unicode 3.2: IDNA2003 keeps it as is, UTS #46 disallows it")
            }
            Cause::MappedDifferently { uts46, idna2003 } => {
                write!(
                    f,
                    "mapped differently: UTS #46 {} vs IDNA2003 {}",
                    show(uts46),
                    show(idna2003)
                )
            }
            Cause::Idna2003MakesDot(m) => {
                write!(f, "IDNA2003 maps it to {}, which splits the label", show(m))
            }
            Cause::Idna2008Rejects(c) => write!(f, "accepted by UTS #46, {c:?} in IDNA2008"),
            Cause::OnlyIdna2003Accepts => {
                f.write_str("disallowed by UTS #46, accepted by IDNA2003")
            }
            Cause::NeedsMapping(m) => write!(
                f,
                "mapped form: unmapped IDNA2008 rejects it, the others map it to {}",
                show(m)
            ),
        }
    }
}

fn show(s: &str) -> String {
    if s.is_empty() {
        return String::from("nothing");
    }
    let mut out = String::from("\"");
    for c in s.chars() {
        if c.is_ascii_graphic() {
            out.push(c);
        } else {
            out.push_str(&format!("\\u{{{:04X}}}", c as u32));
        }
    }
    out.push('"');
    out
}

/// The comparison of one domain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The input.
    pub input: String,
    /// One outcome per standard, in [`Standard::ALL`] order.
    pub outcomes: Vec<Outcome>,
    /// Overall agreement.
    pub verdict: Verdict,
    /// Code points that explain the disagreement.
    pub notes: Vec<Note>,
}

impl Report {
    /// The outcome of `s`.
    pub fn outcome(&self, s: Standard) -> &Outcome {
        &self.outcomes[Standard::ALL.iter().position(|&x| x == s).unwrap_or(0)]
    }

    /// Pairs of standards that accept the input with different ASCII results.
    pub fn divergent_pairs(&self) -> Vec<(Standard, Standard)> {
        let mut v = Vec::new();
        for (i, a) in self.outcomes.iter().enumerate() {
            for b in &self.outcomes[i + 1..] {
                if let (Ok(x), Ok(y)) = (&a.result, &b.result) {
                    if x != y {
                        v.push((a.standard, b.standard));
                    }
                }
            }
        }
        v
    }

    /// Whether some non-browser standard accepts the input with a different
    /// ASCII domain than the browser: the case where a server-side check and the
    /// browser talk about different hosts.
    pub fn browser_mismatch(&self) -> bool {
        let Ok(b) = &self.outcome(Standard::Browser).result else {
            return false;
        };
        self.outcomes
            .iter()
            .any(|o| matches!(&o.result, Ok(x) if x != b))
    }
}

fn single_uts46(c: char, transitional: bool) -> Option<String> {
    let mut s = String::new();
    match uts46::status(c) {
        Status::Valid => s.push(c),
        Status::Ignored => {}
        Status::Mapped(m) => s.push_str(m),
        Status::MappedChar(m) => {
            if transitional && c == '\u{1E9E}' {
                s.push_str("ss");
            } else {
                s.push(m);
            }
        }
        Status::Deviation(m) => {
            if transitional {
                s.push_str(m);
            } else {
                s.push(c);
            }
        }
        Status::Disallowed => return None,
    }
    Some(nfc::nfc(&s))
}

fn notes_for(input: &str) -> Vec<Note> {
    let mut notes = Vec::new();
    let mut seen: BTreeSet<char> = BTreeSet::new();
    for c in input.chars() {
        if c.is_ascii() || !seen.insert(c) {
            continue;
        }
        let u = single_uts46(c, false);
        if let Status::Deviation(m) = uts46::status(c) {
            notes.push(Note {
                c,
                cause: Cause::Deviation(String::from(m)),
            });
            continue;
        }
        let mut one = String::new();
        one.push(c);
        let np = idna2003::nameprep(&one, &idna2003::Config::LOOKUP);
        if in_set(&t32::UNASSIGNED32, c as u32) {
            if u.as_deref() != Some(one.as_str()) {
                notes.push(Note {
                    c,
                    cause: Cause::NewerThanUnicode32(u.clone()),
                });
            }
            continue;
        }
        if let Ok(n) = &np {
            if n.contains('.') && !u.as_deref().is_some_and(|u| u.contains('.')) {
                notes.push(Note {
                    c,
                    cause: Cause::Idna2003MakesDot(n.clone()),
                });
                continue;
            }
        }
        match (&u, &np) {
            (Some(u), Ok(n)) if u != n => {
                notes.push(Note {
                    c,
                    cause: Cause::MappedDifferently {
                        uts46: u.clone(),
                        idna2003: n.clone(),
                    },
                });
            }
            (None, Ok(_)) => notes.push(Note {
                c,
                cause: Cause::OnlyIdna2003Accepts,
            }),
            _ => {}
        }
        if let Some(u) = &u {
            let bad = u
                .chars()
                .filter(|&x| x != '.')
                .map(idna2008::category)
                .find(|k| matches!(k, Category::Disallowed | Category::Unassigned));
            if let Some(cat) = bad {
                notes.push(Note {
                    c,
                    cause: Cause::Idna2008Rejects(cat),
                });
            } else if matches!(uts46::status(c), Status::Mapped(_) | Status::MappedChar(_))
                && idna2008::category(c) != Category::Pvalid
                // RFC 3490 label separators: every standard here splits on them.
                && !matches!(c, '\u{3002}' | '\u{FF0E}' | '\u{FF61}')
            {
                notes.push(Note {
                    c,
                    cause: Cause::NeedsMapping(u.clone()),
                });
            }
        }
    }
    notes
}

/// Runs every standard on `domain` and compares the results.
pub fn compare(domain: &str) -> Report {
    let outcomes: Vec<Outcome> = Standard::ALL
        .iter()
        .map(|&s| Outcome {
            standard: s,
            result: s.to_ascii(domain),
        })
        .collect();
    let oks: Vec<&String> = outcomes
        .iter()
        .filter_map(|o| o.result.as_ref().ok())
        .collect();
    let verdict = if oks.is_empty() {
        Verdict::Rejected
    } else if oks.iter().any(|x| *x != oks[0]) {
        Verdict::Divergent
    } else if oks.len() == outcomes.len() {
        Verdict::Consistent
    } else {
        Verdict::PartlyRejected
    };
    let notes = if verdict == Verdict::Consistent || verdict == Verdict::Rejected {
        Vec::new()
    } else {
        notes_for(domain)
    };
    Report {
        input: String::from(domain),
        outcomes,
        verdict,
        notes,
    }
}
