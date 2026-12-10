//! PEP 440 version specifiers as `packaging.specifiers` 26.3 reads them
//! (the version pip 26.3 vendors).
//!
//! Validity follows `Specifier._regex` (including where it is looser than
//! `Version`), `Display` is `str(SpecifierSet)` (sorted, de-duplicated),
//! [`SpecifierSet::contains`] and [`SpecifierSet::filter`] reproduce
//! `contains()` / `filter()` with the three pre-release policies, and
//! [`SpecifierSet::is_unsatisfiable`] is `is_unsatisfiable()`. All of it is
//! compared with `packaging` in `tests/specifiers.rs` (research/verdiff).

use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use super::ranges::{self, Interval};
use super::{Key, LocalKey, Pep440, compare, is_py_space, parse, py_trim};

/// A specifier's comparison operator.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Operator {
    /// `~=` (compatible release).
    Compatible,
    /// `==` (also `==V.*` prefix matching).
    Equal,
    /// `!=` (also `!=V.*`).
    NotEqual,
    /// `<=`.
    LessEqual,
    /// `>=`.
    GreaterEqual,
    /// `<`.
    Less,
    /// `>`.
    Greater,
    /// `===` (arbitrary string equality).
    Arbitrary,
}

impl Operator {
    /// The operator as written: `~=`, `==`, `!=`, `<=`, `>=`, `<`, `>`, `===`.
    pub fn as_str(self) -> &'static str {
        match self {
            Operator::Compatible => "~=",
            Operator::Equal => "==",
            Operator::NotEqual => "!=",
            Operator::LessEqual => "<=",
            Operator::GreaterEqual => ">=",
            Operator::Less => "<",
            Operator::Greater => ">",
            Operator::Arbitrary => "===",
        }
    }
}

/// Why a specifier string is not valid.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpecifierError {
    /// No operator (`1.0`), or one PEP 440 does not have (`=1.0`, `=>1.0`,
    /// `^1.0`, `~1.0`).
    UnknownOperator,
    /// The version after the operator is not a PEP 440 version.
    InvalidVersion,
    /// A local label (`+cu121`) after an operator other than `==` / `!=`.
    LocalNotAllowed,
    /// `.*` after an operator other than `==` / `!=`.
    WildcardNotAllowed,
    /// `.*` after a pre, post, dev or local segment (`==1.0a1.*`).
    WildcardAfterSuffix,
    /// `~=` with a one-component release (`~=1`).
    CompatibleNeedsTwo,
    /// `===` followed by whitespace, `;` or `)` inside the version.
    ArbitraryChars,
    /// `~=` whose pre or post label uses `ı`, `İ` or `ſ`. `packaging`'s
    /// specifier regex case-folds those to `i`/`s` and accepts the string,
    /// but its `Version` does not, so `contains()` and `hash()` then raise
    /// `AssertionError` (research/verdiff/FINDINGS.md).
    NonAsciiLabel,
}

impl SpecifierError {
    /// A one-line explanation.
    pub fn message(self) -> &'static str {
        match self {
            SpecifierError::UnknownOperator => {
                "expected one of ~= == != <= >= < > === before the version"
            }
            SpecifierError::InvalidVersion => "the version is not a PEP 440 version",
            SpecifierError::LocalNotAllowed => {
                "a local version label (+...) is only allowed after == or !="
            }
            SpecifierError::WildcardNotAllowed => "a .* wildcard is only allowed after == or !=",
            SpecifierError::WildcardAfterSuffix => {
                "a .* wildcard must follow the release numbers only (==1.0.*, not ==1.0a1.*)"
            }
            SpecifierError::CompatibleNeedsTwo => {
                "~= needs at least two release numbers (~=1.4, not ~=1)"
            }
            SpecifierError::ArbitraryChars => {
                "=== cannot be followed by whitespace, ';' or ')' inside the version"
            }
            SpecifierError::NonAsciiLabel => {
                "non-ASCII letter in a ~= pre/post label (packaging accepts it, then raises AssertionError on use)"
            }
        }
    }
}

impl fmt::Display for SpecifierError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

/// One specifier such as `>=1.0`, `==1.4.*` or `!=2.0+cu121`.
#[derive(Clone, Debug)]
pub struct Specifier {
    op: Operator,
    /// The version text as `packaging` keeps it (whitespace stripped,
    /// otherwise as written, `.*` included).
    version: String,
    /// The version parsed (without `.*`); `None` for an `===` string that is
    /// not a PEP 440 version.
    parsed: Option<Pep440>,
}

/// `v? ([0-9]+ '!')? [0-9]+ ('.' [0-9]+)*`, case-insensitive `v`.
fn plain_release(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'v' | b'V')));
    let digits = |i: &mut usize| {
        let start = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i > start
    };
    let save = i;
    if digits(&mut i) && i < b.len() && b[i] == b'!' {
        i += 1;
    } else {
        i = save;
    }
    if !digits(&mut i) {
        return false;
    }
    while i < b.len() {
        if b[i] != b'.' {
            return false;
        }
        i += 1;
        if !digits(&mut i) {
            return false;
        }
    }
    true
}

impl Specifier {
    /// Parse one specifier, as `packaging.specifiers.Specifier(s)` does.
    ///
    /// ```
    /// use verdiff::pep440::{Specifier, SpecifierError};
    /// assert_eq!(Specifier::parse(" >= 1.0 ").unwrap().to_string(), ">=1.0");
    /// assert_eq!(Specifier::parse("~=1").unwrap_err(), SpecifierError::CompatibleNeedsTwo);
    /// assert_eq!(Specifier::parse(">=1.0+cu121").unwrap_err(), SpecifierError::LocalNotAllowed);
    /// assert_eq!(Specifier::parse("=1.0").unwrap_err(), SpecifierError::UnknownOperator);
    /// ```
    pub fn parse(s: &str) -> Result<Specifier, SpecifierError> {
        let s = py_trim(s);
        let (op, rest) = if let Some(r) = s.strip_prefix("===") {
            (Operator::Arbitrary, r)
        } else {
            let two = [
                ("~=", Operator::Compatible),
                ("==", Operator::Equal),
                ("!=", Operator::NotEqual),
                ("<=", Operator::LessEqual),
                (">=", Operator::GreaterEqual),
            ];
            if let Some((r, op)) = two
                .iter()
                .find_map(|(p, op)| s.strip_prefix(p).map(|r| (r, *op)))
            {
                (op, r)
            } else if let Some(r) = s.strip_prefix('<') {
                (Operator::Less, r)
            } else if let Some(r) = s.strip_prefix('>') {
                (Operator::Greater, r)
            } else {
                return Err(SpecifierError::UnknownOperator);
            }
        };
        let version = py_trim(rest);

        if op == Operator::Arbitrary {
            if version
                .chars()
                .any(|c| is_py_space(c) || c == ';' || c == ')')
            {
                return Err(SpecifierError::ArbitraryChars);
            }
            return Ok(Specifier {
                op,
                version: version.into(),
                parsed: parse(version),
            });
        }

        if let Some(base) = version.strip_suffix(".*") {
            if !matches!(op, Operator::Equal | Operator::NotEqual) {
                return Err(if parse(base).is_some() {
                    SpecifierError::WildcardNotAllowed
                } else {
                    SpecifierError::InvalidVersion
                });
            }
            if !plain_release(base) {
                return Err(if parse(base).is_some() {
                    SpecifierError::WildcardAfterSuffix
                } else {
                    SpecifierError::InvalidVersion
                });
            }
            return Ok(Specifier {
                op,
                version: version.into(),
                parsed: parse(base),
            });
        }

        // The version must be the whole text: no whitespace inside it.
        let parsed = if version.chars().any(is_py_space) {
            None
        } else {
            parse(version)
        };
        let Some(parsed) = parsed else {
            if op == Operator::Compatible {
                let folded: String = version
                    .chars()
                    .map(|c| match c {
                        '\u{130}' | '\u{131}' => 'i',
                        '\u{17f}' => 's',
                        c => c,
                    })
                    .collect();
                if folded != version
                    && !folded.chars().any(is_py_space)
                    && parse(&folded).is_some_and(|p| p.local.is_none() && p.release.len() >= 2)
                {
                    return Err(SpecifierError::NonAsciiLabel);
                }
            }
            return Err(SpecifierError::InvalidVersion);
        };
        if parsed.local.is_some() && !matches!(op, Operator::Equal | Operator::NotEqual) {
            return Err(SpecifierError::LocalNotAllowed);
        }
        if op == Operator::Compatible && parsed.release.len() < 2 {
            return Err(SpecifierError::CompatibleNeedsTwo);
        }
        Ok(Specifier {
            op,
            version: version.into(),
            parsed: Some(parsed),
        })
    }

    /// The operator.
    pub fn operator(&self) -> Operator {
        self.op
    }

    /// The version text as written (whitespace stripped, `.*` kept).
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The parsed version (for `==V.*`, `V`); `None` for an `===` string
    /// that is not a PEP 440 version.
    pub fn parsed(&self) -> Option<&Pep440> {
        self.parsed.as_ref()
    }

    /// `==V.*` or `!=V.*`.
    pub fn is_wildcard(&self) -> bool {
        self.op != Operator::Arbitrary && self.version.ends_with(".*")
    }

    /// `Specifier.prereleases` with nothing configured: `Some(false)` for
    /// `!=` and `==V.*`, otherwise whether the version is a pre-release
    /// (`None` for an `===` string that is not a version).
    pub fn prereleases(&self) -> Option<bool> {
        match self.op {
            Operator::NotEqual => Some(false),
            Operator::Equal if self.is_wildcard() => Some(false),
            _ => self.parsed.as_ref().map(Pep440::is_prerelease),
        }
    }

    /// The version ranges this specifier accepts (`packaging`'s
    /// `_to_ranges`); `===` is the full range.
    pub fn ranges(&self) -> Vec<Interval> {
        ranges::for_spec(self.op, &self.version, self.parsed.as_ref())
    }

    /// `packaging`'s `_fast_match`.
    fn fast_match(&self, v: &Pep440) -> Option<bool> {
        if self.version.ends_with(".*") || v.local.is_some() {
            return None;
        }
        let spec = self.parsed.as_ref()?;
        let c = compare(v, spec);
        match self.op {
            Operator::GreaterEqual => Some(c != Ordering::Less),
            Operator::LessEqual => Some(c != Ordering::Greater),
            Operator::Equal => Some(c == Ordering::Equal),
            Operator::NotEqual => Some(c != Ordering::Equal),
            Operator::Less if !ranges::same_release(v, spec) => Some(c == Ordering::Less),
            Operator::Greater if !ranges::same_release(v, spec) => Some(c == Ordering::Greater),
            _ => None,
        }
    }

    /// `Specifier.contains(item, prereleases)` (packaging 26.3: with
    /// `prereleases=None` a lone pre-release matches; an item that is not a
    /// version never matches a standard operator).
    pub fn contains(&self, item: &str, prereleases: Option<bool>) -> bool {
        if self.op == Operator::Arbitrary {
            let pre = prereleases.or(self.auto_prereleases());
            return item.to_lowercase() == self.version.to_lowercase()
                && !(pre == Some(false) && parse(item).is_some_and(|v| v.is_prerelease()));
        }
        match parse(item) {
            Some(v) => self.contains_version(&v, prereleases),
            None => false,
        }
    }

    /// [`contains`](Self::contains) for a candidate read once.
    fn contains_candidate(&self, c: &Candidate, prereleases: Option<bool>) -> bool {
        if self.op == Operator::Arbitrary {
            let pre = prereleases.or(self.auto_prereleases());
            return c.lower == self.version.to_lowercase()
                && !(pre == Some(false) && c.version.as_ref().is_some_and(|v| v.is_prerelease()));
        }
        match &c.version {
            Some(v) => self.contains_version(v, prereleases),
            None => false,
        }
    }

    fn auto_prereleases(&self) -> Option<bool> {
        // resolve_prereleases(None, self.prereleases): only True propagates.
        (self.prereleases() == Some(true)).then_some(true)
    }

    fn contains_version(&self, v: &Pep440, prereleases: Option<bool>) -> bool {
        if self.op == Operator::Arbitrary {
            return self.contains(&v.to_string(), prereleases);
        }
        let pre = prereleases.or(self.auto_prereleases());
        if pre == Some(false) && v.is_prerelease() {
            return false;
        }
        match self.fast_match(v) {
            Some(m) => m,
            None => ranges::contains(&self.ranges(), v),
        }
    }

    /// `_canonical_spec`, the identity `str(SpecifierSet)` de-duplicates on.
    fn canonical(&self) -> (Operator, String) {
        match &self.parsed {
            Some(p) if self.op != Operator::Arbitrary && !self.is_wildcard() => {
                let mut p = p.clone();
                if self.op != Operator::Compatible {
                    while p.release.len() > 1 && p.release.last().is_some_and(|x| x == "0") {
                        p.release.pop();
                    }
                }
                (self.op, p.to_string())
            }
            _ => (self.op, self.version.clone()),
        }
    }

    /// When `v` hits one of the PEP 440 rules people (and models) most often
    /// get wrong for this specifier, that rule in one sentence.
    pub fn rule(&self, v: &Pep440) -> Option<&'static str> {
        let spec = self.parsed.as_ref()?;
        let same = ranges::same_release(v, spec);
        // `compare(&v.public(), &spec.public())` without copying either.
        fn public(p: &Pep440) -> Key<'_> {
            Key {
                local: LocalKey::None,
                ..p.key()
            }
        }
        let same_public = super::cmp_key(&public(v), &public(spec)) == Ordering::Equal;
        match self.op {
            Operator::Greater
                if same
                    && v.pre == spec.pre
                    && spec.dev.is_none()
                    && spec.post.is_none()
                    && (v.post.is_some() || (v.dev.is_none() && v.local.is_some())) =>
            {
                Some(">V does not match V's post-releases or local versions (PEP 440)")
            }
            Operator::Less
                if same
                    && !spec.is_prerelease()
                    && v.is_prerelease()
                    && compare(v, spec) == Ordering::Less =>
            {
                Some("<V does not match pre-releases of V itself unless V is one (PEP 440)")
            }
            Operator::Equal if self.is_wildcard() => Some(
                "==V.* matches V and every version that starts with it, pre-, post-, dev- and local versions included",
            ),
            Operator::NotEqual if self.is_wildcard() => Some(
                "!=V.* excludes V and every version that starts with it, pre-, post-, dev- and local versions included",
            ),
            Operator::Equal if spec.local.is_none() && v.local.is_some() && same_public => {
                Some("==V without a local label matches every V+local")
            }
            Operator::Equal if spec.local.is_some() && same_public => {
                Some("==V+local matches only that exact local label")
            }
            Operator::NotEqual if spec.local.is_none() && v.local.is_some() && same_public => {
                Some("!=V without a local label also excludes every V+local")
            }
            Operator::LessEqual if v.local.is_some() && same_public => {
                Some("<=V matches every V+local")
            }
            Operator::Compatible => {
                Some("~=X.Y.Z means >=X.Y.Z and ==X.Y.* (only the last release number may grow)")
            }
            _ => None,
        }
    }
}

impl fmt::Display for Specifier {
    /// `str(Specifier)`: operator and version text, no whitespace.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.op.as_str(), self.version)
    }
}

/// A comma-separated set of specifiers (`>=1.0,!=1.3.*,<2`); a version must
/// satisfy every one. The empty set accepts every version.
#[derive(Clone, Debug)]
pub struct SpecifierSet {
    specs: Vec<Specifier>,
    has_arbitrary: bool,
    configured: Option<bool>,
    ranges: Vec<Interval>,
}

/// How [`SpecifierSet::check`] judged one version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// [`SpecifierSet::contains`].
    pub matches: bool,
    /// The candidate parsed, `None` when it is not a PEP 440 version.
    pub version: Option<Pep440>,
    /// The first specifier (index into [`SpecifierSet::specifiers`]) whose
    /// range leaves the version out, pre-release policy aside.
    pub excluded_by: Option<usize>,
    /// Inside every range, but a pre-release and pre-releases are off.
    pub prerelease_blocked: bool,
    /// Matches on its own but is a pre-release under the default policy:
    /// [`SpecifierSet::filter`] (and pip) drop it when any final release
    /// also matches.
    pub prerelease_if_no_final: bool,
}

/// A candidate read once for all the specifiers of a set: its version and
/// its lowercase text (what `===` compares). Reading it again for every
/// specifier cost the set's length times the candidate's.
struct Candidate {
    version: Option<Pep440>,
    lower: String,
}

impl Candidate {
    fn new(item: &str) -> Candidate {
        Candidate {
            version: parse(item),
            lower: item.to_lowercase(),
        }
    }
}

/// `_pep440_filter_prereleases` / `_apply_prereleases_filter`.
fn apply_prereleases<'a>(items: Vec<&'a str>, pre: Option<bool>) -> Vec<&'a str> {
    match pre {
        Some(true) => items,
        Some(false) => items
            .into_iter()
            .filter(|it| parse(it).is_none_or(|v| !v.is_prerelease()))
            .collect(),
        None => {
            let (mut out, mut nonfinal, mut arbitrary) = (Vec::new(), Vec::new(), Vec::new());
            let mut found_final = false;
            for it in items {
                match parse(it) {
                    None if found_final => out.push(it),
                    None => {
                        arbitrary.push(it);
                        nonfinal.push(it);
                    }
                    Some(v) if !v.is_prerelease() => {
                        if !found_final {
                            out.append(&mut arbitrary);
                            found_final = true;
                        }
                        out.push(it);
                    }
                    Some(_) if !found_final => nonfinal.push(it),
                    Some(_) => {}
                }
            }
            if found_final { out } else { nonfinal }
        }
    }
}

/// `filter_by_ranges`.
fn filter_by_ranges<'a>(ranges: &[Interval], items: &[&'a str], pre: Option<bool>) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut buffer = Vec::new();
    let mut found_final = false;
    for &it in items {
        let Some(v) = parse(it) else { continue };
        if pre == Some(false) && v.is_prerelease() {
            continue;
        }
        if !ranges::contains(ranges, &v) {
            continue;
        }
        if pre.is_some() || !v.is_prerelease() {
            found_final |= !v.is_prerelease();
            out.push(it);
        } else if !found_final {
            buffer.push(it);
        }
    }
    if pre.is_none() && !found_final {
        buffer
    } else {
        out
    }
}

impl SpecifierSet {
    /// Parse a comma-separated specifier set, as
    /// `packaging.specifiers.SpecifierSet(s)` does: empty items are ignored,
    /// the first invalid item is the error.
    ///
    /// ```
    /// use verdiff::pep440::SpecifierSet;
    /// let s = SpecifierSet::parse(">=1.0, !=1.3.*, <2").unwrap();
    /// assert_eq!(s.to_string(), "!=1.3.*,<2,>=1.0");      // packaging's str()
    /// assert!(s.contains("1.2.9", None));
    /// assert!(!s.contains("1.3.0rc1", None));             // !=1.3.* covers it
    /// assert!(!s.contains("2.0rc1", None));               // <2 excludes 2's pre-releases
    /// assert!(SpecifierSet::parse("~=1.4").unwrap().contains("1.9", None));  // >=1.4,<2
    /// assert!(SpecifierSet::parse("==1.0").unwrap().contains("1.0+cu121", None));
    /// assert!(!SpecifierSet::parse(">1.0").unwrap().contains("1.0.post1", None));
    /// ```
    pub fn parse(s: &str) -> Result<SpecifierSet, SpecifierError> {
        let specs = s
            .split(',')
            .map(py_trim)
            .filter(|x| !x.is_empty())
            .map(Specifier::parse)
            .collect::<Result<Vec<_>, _>>()?;
        let ranges = ranges::intersect_all(specs.iter().map(Specifier::ranges));
        Ok(SpecifierSet {
            specs,
            has_arbitrary: s.contains("==="),
            configured: None,
            ranges,
        })
    }

    /// Set the `prereleases=` constructor argument: `Some(true)` admits
    /// pre-releases, `Some(false)` refuses them, `None` (default) follows
    /// PEP 440.
    pub fn with_prereleases(mut self, prereleases: Option<bool>) -> SpecifierSet {
        self.configured = prereleases;
        self
    }

    /// The specifiers in input order.
    pub fn specifiers(&self) -> &[Specifier] {
        &self.specs
    }

    /// The intersection of every specifier's ranges (`===` contributes the
    /// full range); empty when no version can match.
    pub fn ranges(&self) -> &[Interval] {
        &self.ranges
    }

    /// `SpecifierSet.prereleases`: the configured value, otherwise
    /// `Some(true)` when any specifier names a pre-release (`>=1.0b1`), else
    /// `None`, the PEP 440 default.
    pub fn prereleases(&self) -> Option<bool> {
        if self.configured.is_some() {
            return self.configured;
        }
        if self.specs.iter().any(|s| s.prereleases() == Some(true)) {
            Some(true)
        } else {
            None
        }
    }

    /// `SpecifierSet.contains(item, prereleases)`.
    ///
    /// `prereleases: None` (the default) admits a pre-release that satisfies
    /// every specifier, because a single candidate has no final release to
    /// prefer (packaging >= 26.0; earlier versions refused it). Use
    /// [`filter`](Self::filter) to pick among several candidates the way an
    /// installer does.
    pub fn contains(&self, item: &str, prereleases: Option<bool>) -> bool {
        let version = parse(item);
        if let Some(v) = &version {
            if !self.has_arbitrary && v.local.is_none() && !self.specs.is_empty() {
                if v.is_prerelease()
                    && (prereleases == Some(false)
                        || (prereleases.is_none() && self.configured == Some(false)))
                {
                    return false;
                }
                for s in &self.specs {
                    match s.fast_match(v) {
                        Some(true) => {}
                        Some(false) => return false,
                        None => return ranges::contains(&self.ranges, v),
                    }
                }
                return true;
            }
        }
        !self.filter([item], prereleases).is_empty()
    }

    /// `SpecifierSet.filter(items, prereleases)`: the items that match, in
    /// order. With `prereleases: None` and no specifier naming a
    /// pre-release, pre-releases come out only when no final release
    /// matches. Items that are not versions are dropped (kept by an empty
    /// set or `===`).
    ///
    /// ```
    /// use verdiff::pep440::SpecifierSet;
    /// let s = SpecifierSet::parse(">=1.0").unwrap();
    /// assert_eq!(s.filter(["0.9", "1.0", "1.1a1", "1.2"], None), ["1.0", "1.2"]);
    /// assert_eq!(s.filter(["0.9", "1.1a1"], None), ["1.1a1"]);
    /// assert_eq!(s.filter(["1.0", "1.1a1"], Some(true)), ["1.0", "1.1a1"]);
    /// ```
    pub fn filter<'a, I: IntoIterator<Item = &'a str>>(
        &self,
        items: I,
        prereleases: Option<bool>,
    ) -> Vec<&'a str> {
        let items: Vec<&'a str> = items.into_iter().collect();
        let pre = prereleases.or(self.prereleases());
        if self.specs.is_empty() {
            return apply_prereleases(items, pre);
        }
        if self.has_arbitrary {
            let m = items
                .into_iter()
                .filter(|it| {
                    let c = Candidate::new(it);
                    self.specs
                        .iter()
                        .all(|s| s.contains_candidate(&c, Some(true)))
                })
                .collect();
            return apply_prereleases(m, pre);
        }
        filter_by_ranges(&self.ranges, &items, pre)
    }

    /// `SpecifierSet.is_unsatisfiable()`: no version can match
    /// (`>=2,<1`, `==1.0,!=1.0`, `===a,===b`, or only pre-releases with
    /// pre-releases off).
    pub fn is_unsatisfiable(&self) -> bool {
        if self.specs.is_empty() {
            return false;
        }
        self.ranges.is_empty()
            || self.arbitrary_unsatisfiable()
            || (self.prereleases() == Some(false) && ranges::prerelease_only(&self.ranges))
    }

    fn arbitrary_unsatisfiable(&self) -> bool {
        let mut arbitrary = self.specs.iter().filter(|s| s.op == Operator::Arbitrary);
        let Some(first) = arbitrary.next() else {
            return false;
        };
        let lower = first.version.to_lowercase();
        if arbitrary.any(|s| s.version.to_lowercase() != lower) {
            return true;
        }
        let candidate = parse(&first.version);
        if self.prereleases() == Some(false)
            && candidate.as_ref().is_some_and(Pep440::is_prerelease)
        {
            return true;
        }
        let mut standard = self
            .specs
            .iter()
            .filter(|s| s.op != Operator::Arbitrary)
            .peekable();
        if standard.peek().is_none() {
            return false;
        }
        match candidate {
            None => true,
            Some(c) => !standard.all(|s| s.contains_version(&c, None)),
        }
    }

    /// [`contains`](Self::contains) plus why: which specifier excludes the
    /// version, or whether only the pre-release policy decides.
    ///
    /// ```
    /// use verdiff::pep440::SpecifierSet;
    /// let s = SpecifierSet::parse(">=1.0,!=1.5").unwrap();
    /// let v = s.check("1.5+cu121", None);
    /// assert!(!v.matches);
    /// assert_eq!(v.excluded_by, Some(1));   // !=1.5 also excludes 1.5+cu121
    /// assert!(s.check("2.0b1", None).prerelease_if_no_final);
    /// assert!(s.check("2.0b1", Some(false)).prerelease_blocked);
    /// ```
    pub fn check(&self, item: &str, prereleases: Option<bool>) -> Verdict {
        let matches = self.contains(item, prereleases);
        let candidate = Candidate::new(item);
        let excluded_by = self
            .specs
            .iter()
            .position(|s| !s.contains_candidate(&candidate, Some(true)));
        let version = candidate.version;
        let pre = version.as_ref().is_some_and(Pep440::is_prerelease);
        Verdict {
            matches,
            prerelease_blocked: !matches && excluded_by.is_none() && pre,
            prerelease_if_no_final: matches
                && pre
                && prereleases.is_none()
                && self.prereleases().is_none(),
            excluded_by,
            version,
        }
    }
}

impl fmt::Display for SpecifierSet {
    /// `str(SpecifierSet)`: specifiers sorted as strings, duplicates
    /// (`>=1.0` and `>=1.0.0`) dropped, joined with `,`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut sorted: Vec<(String, &Specifier)> =
            self.specs.iter().map(|s| (s.to_string(), s)).collect();
        if sorted.len() > 1 {
            sorted.sort_by(|a, b| a.0.cmp(&b.0));
        }
        // A set, not a list: looking each one up in a list of the ones before
        // it cost the square of the number of specifiers.
        let mut seen: BTreeSet<(u8, String)> = BTreeSet::new();
        let mut first = true;
        for (text, s) in sorted {
            if self.specs.len() > 1 {
                let (op, version) = s.canonical();
                if !seen.insert((op as u8, version)) {
                    continue;
                }
            }
            if !first {
                f.write_str(",")?;
            }
            first = false;
            f.write_str(&text)?;
        }
        Ok(())
    }
}

impl core::str::FromStr for SpecifierSet {
    type Err = SpecifierError;
    fn from_str(s: &str) -> Result<SpecifierSet, SpecifierError> {
        SpecifierSet::parse(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn display_dedups_like_dict_fromkeys() {
        let s = SpecifierSet::parse("==1.00,==1.0+a,==1.0").unwrap();
        assert_eq!(s.to_string(), "==1.0,==1.0+a");
        assert_eq!(
            SpecifierSet::parse(">=1.0,>=1.0.0").unwrap().to_string(),
            ">=1.0"
        );
        assert_eq!(
            SpecifierSet::parse("~=1.0,~=1.0.0").unwrap().to_string(),
            "~=1.0,~=1.0.0"
        );
    }

    #[test]
    fn ranges_text() {
        let r = |s: &str| ranges::format(SpecifierSet::parse(s).unwrap().ranges());
        assert_eq!(r(">=1.0,<2.0"), "[1.0, 2.0.dev0)");
        assert_eq!(r("~=1.4.5"), "[1.4.5, 1.5.dev0)");
        assert_eq!(r(">1.0"), "(1.0[AFTER_POSTS], +inf)");
        assert_eq!(r("!=1.0"), "(-inf, 1.0) | (1.0[AFTER_LOCALS], +inf)");
        assert_eq!(r("<0"), "");
        let _ = vec![0];
    }
}
