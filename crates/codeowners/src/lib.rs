#![no_std]
#![forbid(unsafe_code)]
//! Zero-dependency CODEOWNERS matcher with a GitHub/gitignore dialect-divergence
//! detector.
//!
//! A CODEOWNERS file maps path patterns to owners, but two widely used dialects
//! interpret the *same* file differently:
//!
//! * **GitHub** compiles each pattern with its own gitignore-*flavoured* (but not
//!   identical) algorithm. A trailing single wildcard like `apps/*` matches only
//!   the files directly inside `apps/`, never `apps/foo/bar`.
//! * **gitignore** (used by GitLab-style tooling and most CI linters, e.g. the
//!   `ignore` crate / `codeowners-utils`) treats a matched directory as owning
//!   everything beneath it, so `apps/*` *does* own `apps/foo/bar`.
//!
//! When a review gate uses the wrong dialect it silently mis-assigns ownership:
//! a file you believe is owned has no required reviewer, or vice versa. This
//! crate resolves a path under both dialects and flags the divergence.
//!
//! * [`Ruleset::parse`] parses a CODEOWNERS file.
//! * [`Ruleset::owners`] resolves the owners of a path under a [`Dialect`]
//!   (last matching rule wins, as in both GitHub and gitignore tooling).
//! * [`Ruleset::divergence`] reports whether the two dialects disagree, and how.
//!
//! `#![no_std]` (uses `alloc`), no external dependencies, `#![forbid(unsafe_code)]`.

extern crate alloc;

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

/// Which CODEOWNERS matching dialect to resolve under.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dialect {
    /// GitHub's CODEOWNERS algorithm (as implemented by github.com/hmarr/codeowners).
    GitHub,
    /// gitignore semantics (GitLab-style tooling, CI linters, the `ignore` crate).
    Gitignore,
}

/// How two dialects disagree about the ownership of a single path.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hazard {
    /// gitignore assigns an owner but GitHub leaves the path unowned
    /// (the classic `dir/*` trailing-wildcard gap).
    GithubUnowned,
    /// GitHub assigns an owner but gitignore leaves the path unowned.
    GitignoreUnowned,
    /// Both dialects assign an owner, but a different one.
    DifferentOwner,
}

/// A parse error, mirroring the strict GitHub parser.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ParseError {
    pub line: usize,
    pub message: &'static str,
}

// ----------------------------------------------------------------------------
// Pattern atoms + matcher (shared by both dialects).
// ----------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Atom {
    Slash,          // literal '/'
    Lit(char),      // a literal character
    ClassStar,      // [^/]*  (zero or more non-slash)
    ClassPlus,      // [^/]+  (one or more non-slash)
    ClassOne,       // [^/]   (exactly one non-slash)
    AnyStar,        // .*     (zero or more, slash included)
    AnyPlus,        // .+     (one or more, slash included)
    Opt(Vec<Atom>), // (?:...)?  optional sub-sequence
}

// Full (anchored) match of `seq` against the whole char slice `s`.
fn matches(seq: &[Atom], s: &[char]) -> bool {
    let (head, rest) = match seq.split_first() {
        None => return s.is_empty(),
        Some(x) => x,
    };
    match head {
        Atom::Slash => !s.is_empty() && s[0] == '/' && matches(rest, &s[1..]),
        Atom::Lit(c) => !s.is_empty() && s[0] == *c && matches(rest, &s[1..]),
        Atom::ClassOne => !s.is_empty() && s[0] != '/' && matches(rest, &s[1..]),
        Atom::ClassStar => {
            let max = nonslash_run(s);
            // try longest first; order is irrelevant for a boolean result
            for n in (0..=max).rev() {
                if matches(rest, &s[n..]) {
                    return true;
                }
            }
            false
        }
        Atom::ClassPlus => {
            let max = nonslash_run(s);
            for n in (1..=max).rev() {
                if matches(rest, &s[n..]) {
                    return true;
                }
            }
            false
        }
        Atom::AnyStar => {
            for n in (0..=s.len()).rev() {
                if matches(rest, &s[n..]) {
                    return true;
                }
            }
            false
        }
        Atom::AnyPlus => {
            for n in (1..=s.len()).rev() {
                if matches(rest, &s[n..]) {
                    return true;
                }
            }
            false
        }
        Atom::Opt(inner) => {
            // skip branch
            if matches(rest, s) {
                return true;
            }
            // take branch: inner followed by rest
            let mut combined = Vec::with_capacity(inner.len() + rest.len());
            combined.extend_from_slice(inner);
            combined.extend_from_slice(rest);
            matches(&combined, s)
        }
    }
}

fn nonslash_run(s: &[char]) -> usize {
    let mut n = 0;
    while n < s.len() && s[n] != '/' {
        n += 1;
    }
    n
}

// ----------------------------------------------------------------------------
// GitHub pattern compilation (faithful port of hmarr/codeowners match.go).
// ----------------------------------------------------------------------------

fn build_github(pattern: &str) -> Result<Vec<Atom>, &'static str> {
    if pattern.contains("***") {
        return Err("pattern cannot contain three consecutive asterisks");
    }
    if pattern.is_empty() {
        return Err("empty pattern");
    }
    if pattern == "/" {
        // "/" matches nothing (anchored empty). Empty atom list matches only "".
        return Ok(Vec::new());
    }

    let mut segs: Vec<&str> = pattern.split('/').collect();
    if segs[0].is_empty() {
        // leading slash: anchored to root
        segs.remove(0);
    } else if segs.len() == 1 || (segs.len() == 2 && segs[1].is_empty()) {
        // single-segment pattern matches at any depth (like a leading **/)
        if segs[0] != "**" {
            segs.insert(0, "**");
        }
    }
    let last = segs.len() - 1;
    if segs.len() > 1 && segs[last].is_empty() {
        // trailing slash is equivalent to "/**"
        segs[last] = "**";
    }
    let last = segs.len() - 1;

    let mut atoms = Vec::new();
    let mut need_slash = false;
    for (i, seg) in segs.iter().enumerate() {
        match *seg {
            "**" => {
                if i == 0 && i == last {
                    atoms.push(Atom::AnyPlus);
                } else if i == 0 {
                    atoms.push(Atom::Opt(alloc::vec![Atom::AnyPlus, Atom::Slash]));
                    need_slash = false;
                } else if i == last {
                    atoms.push(Atom::Slash);
                    atoms.push(Atom::AnyStar);
                } else {
                    atoms.push(Atom::Opt(alloc::vec![Atom::Slash, Atom::AnyPlus]));
                    need_slash = true;
                }
            }
            "*" => {
                if need_slash {
                    atoms.push(Atom::Slash);
                }
                atoms.push(Atom::ClassPlus);
                need_slash = true;
            }
            _ => {
                if need_slash {
                    atoms.push(Atom::Slash);
                }
                let mut escape = false;
                for ch in seg.chars() {
                    if escape {
                        escape = false;
                        atoms.push(Atom::Lit(ch));
                        continue;
                    }
                    match ch {
                        '\\' => escape = true,
                        '*' => atoms.push(Atom::ClassStar),
                        '?' => atoms.push(Atom::ClassOne),
                        _ => atoms.push(Atom::Lit(ch)),
                    }
                }
                if i == last {
                    // no trailing slash (that hits the ** case): match descendants
                    atoms.push(Atom::Opt(alloc::vec![Atom::Slash, Atom::AnyStar]));
                }
                need_slash = true;
            }
        }
    }
    Ok(atoms)
}

// ----------------------------------------------------------------------------
// gitignore pattern matching (matches the `ignore` crate / codeowners-utils).
//
// A segment-based model, which composes cleanly for consecutive `**`:
//   * each path segment is matched by a within-segment glob (`*`, `?`, literals);
//   * `**` is a whole segment that matches zero or more path segments, except a
//     *trailing* `**` which matches one or more (so `a/**` excludes `a` itself);
//   * a pattern with no internal slash floats to any depth (leading `**/`);
//   * a trailing slash makes the pattern directory-only (never matches the file
//     itself, only paths beneath it) -- unless it already ends in `**`;
//   * a matched directory owns everything beneath it (the prefix/descendant
//     rule): the pattern may match any segment-prefix of the path.
// Differs from GitHub chiefly in the descendant rule applying to wildcard tails.
// ----------------------------------------------------------------------------

#[derive(Clone)]
enum GlobTok {
    Lit(char),
    Star, // any run within a segment
    Ques, // exactly one char within a segment
}

#[derive(Clone)]
enum SegPat {
    DoubleStar,
    Seg(Vec<GlobTok>),
}

struct GitignorePattern {
    segs: Vec<SegPat>,
    dir_only: bool,
}

fn parse_glob_seg(seg: &str) -> Vec<GlobTok> {
    let mut toks = Vec::new();
    let mut escape = false;
    for ch in seg.chars() {
        if escape {
            escape = false;
            toks.push(GlobTok::Lit(ch));
            continue;
        }
        match ch {
            '\\' => escape = true,
            '*' => toks.push(GlobTok::Star),
            '?' => toks.push(GlobTok::Ques),
            _ => toks.push(GlobTok::Lit(ch)),
        }
    }
    toks
}

fn build_gitignore(pattern: &str) -> GitignorePattern {
    let mut p = pattern;
    let mut dir_only = false;
    if p.len() > 1 && p.ends_with('/') {
        dir_only = true;
        p = &p[..p.len() - 1];
    }
    // anchored iff a slash remains anywhere (leading or middle); else floats.
    let anchored = p.contains('/');
    if p.starts_with('/') {
        p = &p[1..];
    }
    let mut raw: Vec<&str> = p.split('/').collect();
    if !anchored && raw.first() != Some(&"**") {
        raw.insert(0, "**");
    }
    let mut segs: Vec<SegPat> = Vec::with_capacity(raw.len());
    for s in raw {
        if s == "**" {
            // Collapse consecutive `**` (a degenerate construct the `ignore`
            // engine compiles irregularly) to a single multi-segment wildcard.
            if let Some(SegPat::DoubleStar) = segs.last() {
                continue;
            }
            segs.push(SegPat::DoubleStar);
        } else {
            segs.push(SegPat::Seg(parse_glob_seg(s)));
        }
    }
    GitignorePattern { segs, dir_only }
}

fn glob_seg(toks: &[GlobTok], s: &[char]) -> bool {
    match toks.split_first() {
        None => s.is_empty(),
        Some((t, rest)) => match t {
            GlobTok::Lit(c) => !s.is_empty() && s[0] == *c && glob_seg(rest, &s[1..]),
            GlobTok::Ques => !s.is_empty() && glob_seg(rest, &s[1..]),
            GlobTok::Star => (0..=s.len()).rev().any(|n| glob_seg(rest, &s[n..])),
        },
    }
}

// Full segment-wise match of `pat` against the segment list `path`.
//
// A trailing `**` matches zero or more segments when the pattern is
// directory-only (`foo/**/`, where the directory-only suppression enforces
// "must be inside"), but one or more otherwise (`foo/**` excludes `foo` itself),
// mirroring the `ignore` crate's compiled forms `a/.+` vs `a(?:/[^/]+)*/`.
fn seg_match(pat: &[SegPat], path: &[&[char]], dir_only: bool) -> bool {
    match pat.split_first() {
        None => path.is_empty(),
        Some((head, rest)) => match head {
            SegPat::DoubleStar => {
                let min = if rest.is_empty() && !dir_only { 1 } else { 0 };
                (min..=path.len()).any(|n| seg_match(rest, &path[n..], dir_only))
            }
            SegPat::Seg(g) => {
                !path.is_empty() && glob_seg(g, path[0]) && seg_match(rest, &path[1..], dir_only)
            }
        },
    }
}

fn gitignore_match(pat: &GitignorePattern, path_segs: &[&[char]]) -> bool {
    // Mirror the `ignore` driver: a pattern owns a path if it matches any
    // ancestor directory (tested with a trailing slash) or the leaf itself.
    // A directory-only pattern matches only the ancestors, never the leaf.
    let n = path_segs.len();
    for k in 1..=n {
        let is_full = k == n;
        if seg_match(&pat.segs, &path_segs[..k], pat.dir_only) && !(pat.dir_only && is_full) {
            return true;
        }
    }
    false
}

// ----------------------------------------------------------------------------
// Parsing (strict pattern extraction mirroring hmarr/codeowners parse.go).
// ----------------------------------------------------------------------------

/// A single CODEOWNERS rule: a pattern and its owners.
pub struct Rule {
    pattern: String,
    owners: Vec<String>,
    github: Vec<Atom>,
    gitignore: GitignorePattern,
    line: usize,
}

impl Rule {
    /// The raw pattern text.
    pub fn pattern(&self) -> &str {
        &self.pattern
    }
    /// The owners, as written in the file.
    pub fn owners(&self) -> &[String] {
        &self.owners
    }
    /// The 1-based line number in the source file.
    pub fn line(&self) -> usize {
        self.line
    }
    fn matches(&self, dialect: Dialect, path_chars: &[char], path_segs: &[&[char]]) -> bool {
        match dialect {
            Dialect::GitHub => matches(&self.github, path_chars),
            Dialect::Gitignore => gitignore_match(&self.gitignore, path_segs),
        }
    }
}

/// A parsed CODEOWNERS file.
pub struct Ruleset {
    rules: Vec<Rule>,
}

fn is_whitespace(ch: char) -> bool {
    ch == ' ' || ch == '\t' || ch == '\n'
}

fn is_alphanumeric(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
}

fn is_pattern_char(ch: char) -> bool {
    matches!(
        ch,
        '*' | '?' | '.' | '/' | '@' | '_' | '+' | '-' | '\\' | '(' | ')'
    ) || is_alphanumeric(ch)
}

fn is_owners_char(ch: char) -> bool {
    matches!(ch, '.' | '@' | '/' | '_' | '%' | '+' | '-') || is_alphanumeric(ch)
}

impl Ruleset {
    /// Parse a CODEOWNERS file. Blank lines and `#` comments are ignored. Errors
    /// mirror the strict GitHub parser (invalid characters, bad patterns).
    pub fn parse(text: &str) -> Result<Ruleset, ParseError> {
        let mut rules = Vec::new();
        for (idx, raw) in text.split('\n').enumerate() {
            let line_no = idx + 1;
            let line = raw.trim_matches(|c: char| c == ' ' || c == '\t' || c == '\r');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            match parse_rule(line, line_no)? {
                Some(rule) => rules.push(rule),
                None => {}
            }
        }
        Ok(Ruleset { rules })
    }

    /// The parsed rules, in file order.
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    // Index of the last rule matching `path` under `dialect` (last-match-wins,
    // as in both GitHub and gitignore tooling), or None.
    fn resolve(&self, dialect: Dialect, path: &str) -> Option<usize> {
        let path_chars: Vec<char> = path.chars().collect();
        let path_segs = split_segments(&path_chars);
        for i in (0..self.rules.len()).rev() {
            if self.rules[i].matches(dialect, &path_chars, &path_segs) {
                return Some(i);
            }
        }
        None
    }

    /// The owners of `path` under `dialect`, or an empty slice if unowned.
    pub fn owners(&self, dialect: Dialect, path: &str) -> &[String] {
        match self.resolve(dialect, path) {
            Some(i) => &self.rules[i].owners,
            None => &[],
        }
    }

    /// The owners of `path` under `dialect`, comma-joined (empty if unowned).
    pub fn owners_string(&self, dialect: Dialect, path: &str) -> String {
        join_owners(self.owners(dialect, path))
    }

    /// The rule that owns `path` under `dialect`, if any.
    pub fn matching_rule(&self, dialect: Dialect, path: &str) -> Option<&Rule> {
        self.resolve(dialect, path).map(|i| &self.rules[i])
    }

    /// How the GitHub and gitignore dialects disagree about `path`, or `None`
    /// if they agree (including both leaving it unowned).
    pub fn divergence(&self, path: &str) -> Option<Hazard> {
        let path_chars: Vec<char> = path.chars().collect();
        let path_segs = split_segments(&path_chars);
        let gh = self.resolve_chars(Dialect::GitHub, &path_chars, &path_segs);
        let gi = self.resolve_chars(Dialect::Gitignore, &path_chars, &path_segs);
        match (gh, gi) {
            (None, None) => None,
            (Some(_), None) => Some(Hazard::GitignoreUnowned),
            (None, Some(_)) => Some(Hazard::GithubUnowned),
            (Some(a), Some(b)) => {
                if self.rules[a].owners == self.rules[b].owners {
                    None
                } else {
                    Some(Hazard::DifferentOwner)
                }
            }
        }
    }

    /// True iff the two dialects assign different owners to `path`.
    pub fn is_divergent(&self, path: &str) -> bool {
        self.divergence(path).is_some()
    }

    fn resolve_chars(
        &self,
        dialect: Dialect,
        path_chars: &[char],
        path_segs: &[&[char]],
    ) -> Option<usize> {
        for i in (0..self.rules.len()).rev() {
            if self.rules[i].matches(dialect, path_chars, path_segs) {
                return Some(i);
            }
        }
        None
    }
}

// Split a path into its '/'-separated segments.
fn split_segments<'a>(path_chars: &'a [char]) -> Vec<&'a [char]> {
    let mut segs = Vec::new();
    let mut start = 0usize;
    for i in 0..path_chars.len() {
        if path_chars[i] == '/' {
            segs.push(&path_chars[start..i]);
            start = i + 1;
        }
    }
    segs.push(&path_chars[start..]);
    segs
}

fn join_owners(owners: &[String]) -> String {
    let mut out = String::new();
    for (i, o) in owners.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(o);
    }
    out
}

fn parse_rule(line: &str, line_no: usize) -> Result<Option<Rule>, ParseError> {
    // State machine mirroring hmarr/codeowners parseRule: a pattern followed by
    // whitespace-separated owners; '#' starts a comment; '\' escapes in pattern.
    let mut pattern = String::new();
    let mut owners: Vec<String> = Vec::new();
    let mut buf = String::new();
    let mut state_pattern = true;
    let mut escaped = false;

    for ch in line.chars() {
        if ch == '#' {
            break;
        }
        if state_pattern {
            if ch == '\\' {
                escaped = true;
                buf.push(ch);
                continue;
            } else if is_whitespace(ch) && !escaped {
                pattern = buf.clone();
                buf.clear();
                state_pattern = false;
            } else if is_pattern_char(ch) || (is_whitespace(ch) && escaped) {
                buf.push(ch);
            } else {
                return Err(ParseError {
                    line: line_no,
                    message: "unexpected character in pattern",
                });
            }
            escaped = false;
        } else {
            if is_whitespace(ch) {
                if !buf.is_empty() {
                    owners.push(buf.clone());
                    buf.clear();
                }
            } else if is_owners_char(ch) {
                buf.push(ch);
            } else {
                return Err(ParseError {
                    line: line_no,
                    message: "unexpected character in owner",
                });
            }
        }
    }

    if state_pattern {
        if buf.is_empty() {
            return Err(ParseError {
                line: line_no,
                message: "unexpected end of rule",
            });
        }
        pattern = buf.clone();
    } else if !buf.is_empty() {
        owners.push(buf.clone());
    }

    let github = build_github(&pattern).map_err(|m| ParseError {
        line: line_no,
        message: m,
    })?;
    let gitignore = build_gitignore(&pattern);
    Ok(Some(Rule {
        pattern: pattern.to_owned(),
        owners,
        github,
        gitignore,
        line: line_no,
    }))
}
