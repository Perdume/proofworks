//! Bounded exhaustive search for inputs that get past a check.
//!
//! Every string of up to `max_tokens` tokens from the alphabet is run
//! through the idiom, shortest first. A witness is an input the check
//! accepts and that lands outside the base. "No witness" is a bounded
//! statement: nothing in this space gets out (on the lexical model).

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::idiom::{Ctx, Idiom, Kind, Status, Verdict, base_name};
use crate::land::Os;

/// The tokens inputs are built from for `os` and `base`: path syntax, the
/// sibling name `<base name>2`, percent-encoded dots and separators, and on
/// Windows the base's drive, another drive and `?` (for `\\?\`).
pub fn alphabet(os: Os, base: &str) -> Vec<String> {
    let sib = format!("{}2", base_name(os, base));
    match os {
        Os::Posix => ["x", ".", "..", "/", &sib, "%2e", "%2f"].iter().map(|s| s.to_string()).collect(),
        Os::Windows => {
            let d = base.chars().next().filter(|c| c.is_ascii_alphabetic() && base[1..].starts_with(':'));
            let here = d.unwrap_or('C').to_ascii_uppercase();
            let other = if here == 'D' { 'E' } else { 'D' };
            let (here, other) = (format!("{here}:"), format!("{other}:"));
            ["x", ".", "..", "\\", "/", &here, &other, &sib, "?", "%2e", "%5c"].iter().map(|s| s.to_string()).collect()
        }
    }
}

/// An input that escapes.
#[derive(Clone, Debug)]
pub struct Witness {
    /// The input.
    pub input: String,
    /// How many alphabet tokens it took.
    pub tokens: usize,
    /// What the idiom did with it.
    pub verdict: Verdict,
}

/// The result of searching one idiom.
#[derive(Clone, Debug)]
pub struct Report {
    /// The idiom's id.
    pub idiom: &'static str,
    /// Longest token sequence tried.
    pub max_tokens: usize,
    /// Distinct inputs run.
    pub evaluated: u64,
    /// Inputs per status: escapes, inside, device, unopenable, blocked, error.
    pub counts: [u64; 6],
    /// The shortest witness of each kind, shortest first.
    pub witnesses: Vec<Witness>,
}

impl Report {
    /// Whether some input got out.
    pub fn escapes(&self) -> bool {
        !self.witnesses.is_empty()
    }
}

fn slot(s: Status) -> usize {
    match s {
        Status::Escapes => 0,
        Status::Inside => 1,
        Status::Device => 2,
        Status::Unopenable => 3,
        Status::Blocked => 4,
        Status::Error => 5,
    }
}

/// Run every input of up to `max_tokens` tokens through `idiom`.
pub fn search(idiom: &'static Idiom, ctx: Ctx<'_>, alphabet: &[String], max_tokens: usize) -> Report {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut report = Report { idiom: idiom.id, max_tokens, evaluated: 0, counts: [0; 6], witnesses: Vec::new() };
    let mut kinds: Vec<Kind> = Vec::new();
    let mut idx: Vec<usize> = Vec::new();
    let mut buf = String::new();
    for n in 0..=max_tokens {
        idx.clear();
        idx.resize(n, 0);
        loop {
            buf.clear();
            for &i in &idx {
                buf.push_str(&alphabet[i]);
            }
            if !seen.contains(&buf) {
                seen.insert(buf.clone());
                let v = idiom.verdict(ctx, &buf);
                report.evaluated += 1;
                report.counts[slot(v.status)] += 1;
                if let Some(k) = v.kind {
                    if !kinds.contains(&k) {
                        kinds.push(k);
                        report.witnesses.push(Witness { input: buf.clone(), tokens: n, verdict: v });
                    }
                }
            }
            // Odometer over n positions.
            let mut pos = n;
            loop {
                if pos == 0 {
                    break;
                }
                pos -= 1;
                idx[pos] += 1;
                if idx[pos] < alphabet.len() {
                    break;
                }
                idx[pos] = 0;
                if pos == 0 {
                    pos = usize::MAX;
                    break;
                }
            }
            if n == 0 || pos == usize::MAX {
                break;
            }
        }
    }
    report
}
