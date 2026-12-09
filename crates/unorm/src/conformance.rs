//! Runs a `NormalizationTest.txt` file (UAX #15 §16, "Conformance Testing").
//!
//! For each line `c1;c2;c3;c4;c5;` the file requires
//!
//! ```text
//! NFC:  c2 == toNFC(c1) == toNFC(c2) == toNFC(c3);  c4 == toNFC(c4) == toNFC(c5)
//! NFD:  c3 == toNFD(c1) == toNFD(c2) == toNFD(c3);  c5 == toNFD(c4) == toNFD(c5)
//! NFKC: c4 == toNFKC(c1) == ... == toNFKC(c5)
//! NFKD: c5 == toNFKD(c1) == ... == toNFKD(c5)
//! ```
//!
//! and every code point not listed in Part 1 must be left unchanged by all
//! four forms (checked when the file's version is the version of the
//! built-in tables). On top of the file's own requirements, every column is
//! also run through [`is_normalized`](crate::is_normalized),
//! [`quick_check`](crate::quick_check), [`normalize_cow`](crate::normalize_cow),
//! [`explain`](crate::explain), [`chunks`](crate::chunks) and
//! [`equivalence`](crate::equivalence), which must agree with the normalized
//! strings.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::{
    Equivalence, Form, IsNormalized, chunks, equivalence, explain, is_normalized, normalize,
    normalize_cow, quick_check,
};

/// What a conformance run checked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// `(major, minor, update)` from the file's first line, if present.
    pub version: Option<(u8, u8, u8)>,
    /// Test lines (`c1;...;c5;`).
    pub lines: usize,
    /// Individual `expected == toX(cN)` comparisons made.
    pub checks: usize,
    /// Code points checked under the Part 1 "not listed means unchanged" rule
    /// (0 when the file is for another Unicode version).
    pub unlisted: usize,
    /// Failure descriptions (at most 50 are kept; `failed` counts all).
    pub failures: Vec<String>,
    pub failed: usize,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.failed == 0 && self.lines > 0
    }
    fn fail(&mut self, msg: String) {
        self.failed += 1;
        if self.failures.len() < 50 {
            self.failures.push(msg);
        }
    }
}

fn hex_seq(field: &str) -> Result<String, String> {
    let mut s = String::new();
    for h in field.split_whitespace() {
        let cp = u32::from_str_radix(h, 16).map_err(|_| format!("bad hex {h:?}"))?;
        s.push(char::from_u32(cp).ok_or_else(|| format!("bad code point {h}"))?);
    }
    Ok(s)
}

fn show(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let _ = write!(out, "{:04X}", c as u32);
    }
    out
}

fn parse_version(first: &str) -> Option<(u8, u8, u8)> {
    // "# NormalizationTest-18.0.0.txt"
    let rest = &first[first.find("NormalizationTest-")? + "NormalizationTest-".len()..];
    let v = &rest[..rest.find(".txt")?];
    let mut it = v.split('.').map(|p| p.parse::<u8>().ok());
    Some((it.next()??, it.next()??, it.next()??))
}

/// Checks the library-level invariants of `x` and returns what failed:
/// `is_normalized`, `quick_check`, `normalize_cow`, `explain` and `chunks`
/// agree with `normalize` under every form; normalization is idempotent; the
/// forms relate as UAX #15 says (NFC(NFD(x)) = NFC(x), NFD(NFC(x)) = NFD(x),
/// NFKC(x) = NFKC(NFC(x)) = NFC(NFKD(x)), NFKD(x) = NFD(NFKC(x))); and
/// `equivalence` puts `x` in the same class as its normal forms.
pub fn check_invariants(x: &str) -> Vec<String> {
    let mut errs = Vec::new();
    let mut fail = |m: String| errs.push(m);
    let mut n = [String::new(), String::new(), String::new(), String::new()];
    for (slot, form) in n.iter_mut().zip(Form::ALL) {
        *slot = normalize(form, x);
        let normalized = *slot == x;
        if crate::normalize_simple(form, x) != *slot {
            fail(format!(
                "{form}: segmented and whole-string algorithms differ on [{}]",
                show(x)
            ));
        }
        if is_normalized(form, x) != normalized {
            fail(format!(
                "is_normalized({form}, [{}]) = {}",
                show(x),
                !normalized
            ));
        }
        match quick_check(form, x) {
            IsNormalized::Yes if !normalized => {
                fail(format!("quick_check({form}, [{}]) = Yes", show(x)))
            }
            IsNormalized::No if normalized => {
                fail(format!("quick_check({form}, [{}]) = No", show(x)))
            }
            IsNormalized::Maybe if !form.is_composed() => {
                fail(format!("quick_check({form}, [{}]) = Maybe", show(x)))
            }
            _ => {}
        }
        if matches!(normalize_cow(form, x), alloc::borrow::Cow::Borrowed(_)) != normalized {
            fail(format!(
                "normalize_cow({form}, [{}]) borrowed/owned mismatch",
                show(x)
            ));
        }
        let ex = explain(form, x);
        if ex.is_empty() != normalized {
            fail(format!(
                "explain({form}, [{}]) has {} changes",
                show(x),
                ex.len()
            ));
        }
        let mut rebuilt = String::new();
        let mut last = 0;
        for c in &ex {
            rebuilt.push_str(&x[last..c.start]);
            rebuilt.push_str(&c.normalized);
            last = c.end;
        }
        rebuilt.push_str(&x[last..]);
        if rebuilt != *slot {
            fail(format!(
                "explain({form}, [{}]) does not rebuild the normal form",
                show(x)
            ));
        }
        let mut pieces = String::new();
        for (_, chunk) in chunks(form, x) {
            pieces.push_str(&normalize(form, chunk));
        }
        if pieces != *slot {
            fail(format!(
                "{form} of the chunks of [{}] is [{}], whole is [{}]",
                show(x),
                show(&pieces),
                show(slot)
            ));
        }
        if normalize(form, slot) != *slot {
            fail(format!("{form} not idempotent on [{}]", show(x)));
        }
    }
    let [nfc, nfd, nfkc, nfkd] = &n;
    let rel: [(&str, String, &String); 6] = [
        ("NFC(NFD(x)) = NFC(x)", normalize(Form::Nfc, nfd), nfc),
        ("NFD(NFC(x)) = NFD(x)", normalize(Form::Nfd, nfc), nfd),
        ("NFKC(NFC(x)) = NFKC(x)", normalize(Form::Nfkc, nfc), nfkc),
        ("NFC(NFKD(x)) = NFKC(x)", normalize(Form::Nfc, nfkd), nfkc),
        ("NFD(NFKC(x)) = NFKD(x)", normalize(Form::Nfd, nfkc), nfkd),
        ("NFKD(NFD(x)) = NFKD(x)", normalize(Form::Nfkd, nfd), nfkd),
    ];
    for (name, got, want) in rel {
        if got != *want {
            fail(format!("{name} fails for [{}]", show(x)));
        }
    }
    let e = equivalence(x, nfc);
    if !matches!(e, Equivalence::Identical | Equivalence::Canonical) {
        fail(format!("equivalence([{}], NFC) = {e}", show(x)));
    }
    let e = equivalence(x, nfkc);
    if e == Equivalence::Different || (e == Equivalence::Compatibility) == (nfc == nfkc) {
        fail(format!("equivalence([{}], NFKC) = {e}", show(x)));
    }
    errs
}

fn consistency(r: &mut Report, line_no: usize, x: &str) {
    r.checks += 1;
    for e in check_invariants(x) {
        r.fail(format!("line {line_no}: {e}"));
    }
}

/// Runs the text of a NormalizationTest.txt file.
pub fn run(text: &str) -> Report {
    let mut r = Report {
        version: text.lines().next().and_then(parse_version),
        ..Report::default()
    };
    let mut part1 = false;
    let mut listed: Vec<u32> = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(p) = line.strip_prefix('@') {
            part1 = p.starts_with("Part1");
            continue;
        }
        let fields: Vec<&str> = line.split(';').collect();
        if fields.len() < 5 {
            r.fail(format!("line {line_no}: expected 5 fields"));
            continue;
        }
        let mut c: Vec<String> = Vec::with_capacity(5);
        for f in &fields[..5] {
            match hex_seq(f) {
                Ok(s) => c.push(s),
                Err(e) => {
                    r.fail(format!("line {line_no}: {e}"));
                    continue;
                }
            }
        }
        if c.len() != 5 {
            continue;
        }
        r.lines += 1;
        if part1 {
            let mut it = c[0].chars();
            if let (Some(ch), None) = (it.next(), it.next()) {
                listed.push(ch as u32);
            }
        }
        let expect: [(Form, [usize; 5]); 4] = [
            (Form::Nfc, [1, 1, 1, 3, 3]),
            (Form::Nfd, [2, 2, 2, 4, 4]),
            (Form::Nfkc, [3, 3, 3, 3, 3]),
            (Form::Nfkd, [4, 4, 4, 4, 4]),
        ];
        for (form, want) in expect {
            for (col, &w) in want.iter().enumerate() {
                let got = normalize(form, &c[col]);
                r.checks += 1;
                if got != c[w] {
                    r.fail(format!(
                        "line {line_no}: {form}(c{}) = [{}], expected c{} = [{}]",
                        col + 1,
                        show(&got),
                        w + 1,
                        show(&c[w])
                    ));
                }
            }
        }
        for x in &c {
            consistency(&mut r, line_no, x);
        }
        let pairs = [
            (0, 1, Equivalence::Canonical),
            (0, 2, Equivalence::Canonical),
            (3, 4, Equivalence::Canonical),
            (0, 4, Equivalence::Compatibility),
        ];
        for (a, b, want) in pairs {
            let got = equivalence(&c[a], &c[b]);
            r.checks += 1;
            // Identical columns are fine; a compatibility pair may also be canonical.
            let ok = got == Equivalence::Identical || got <= want;
            if !ok {
                r.fail(format!(
                    "line {line_no}: equivalence(c{}, c{}) = {got}",
                    a + 1,
                    b + 1
                ));
            }
        }
    }
    if r.version.is_some() && r.version == Some(crate::UNICODE_VERSION) {
        listed.sort_unstable();
        let mut buf = [0u8; 4];
        for cp in 0..0x11_0000u32 {
            let Some(ch) = char::from_u32(cp) else {
                continue;
            };
            if listed.binary_search(&cp).is_ok() {
                continue;
            }
            let s: &str = ch.encode_utf8(&mut buf);
            r.unlisted += 1;
            for form in Form::ALL {
                if !is_normalized(form, s) || normalize(form, s) != s {
                    r.fail(format!("U+{cp:04X} is not in Part 1 but {form} changes it"));
                }
            }
        }
    }
    r
}
