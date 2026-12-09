//! Repairs for lint findings that have one clear fix, written into the
//! file without touching anything else.
//!
//! [`fixes`] proposes, for each finding it can repair, the bytes to
//! replace; [`apply`] writes them. Only these are repaired:
//!
//! - [`Hazard::UnknownKey`]: a misspelt variable name, when the key it
//!   most likely means is in the same section (`[user] mail` becomes
//!   `email`).
//! - [`Hazard::BadValue`]: a misspelt word (`push.default = currnet`
//!   becomes `current`, `gpg.format = SSH` becomes `ssh`) or a refspec git
//!   refuses that has one repair (`+refs/heads/*:refs/remotes/origin`
//!   gains its `/*`).
//! - [`Hazard::ShortHexColor`]: `#rgb` becomes `#rrggbb`, which every git
//!   release reads.
//! - [`Hazard::CommentedHexColor`]: `meta = #ff0000`, where git takes the
//!   color for a comment, becomes `meta = "#ff0000"`.
//! - [`Hazard::BadAlias`]: an alias that starts with an option that
//!   changes git's environment (`lg = --no-pager log`) becomes a shell
//!   alias (`!git --no-pager log`), when its value holds nothing a shell
//!   would read differently.
//!
//! A value is rewritten the way `git config set` writes it, and an inline
//! comment after it is kept. Values continued over several lines are left
//! alone. Every repair is checked: after it, lint must no longer report
//! the finding, and must report nothing new on that line but portability
//! notes (a value that now needs quotes); repairs that fail the check are
//! dropped.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use core::ops::Range;

use crate::lint::{self, AliasFailure, Hazard, Severity};
use crate::{Entry, Error};

/// One repair: replace `range` of the input with `replacement`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    /// The line of the finding (from 1).
    pub line: usize,
    /// The finding repaired.
    pub hazard: Hazard,
    /// The bytes replaced, all on that line.
    pub range: Range<usize>,
    /// What goes there instead.
    pub replacement: Vec<u8>,
}

/// The repairs for `input`'s findings, in file order, none overlapping.
/// `Err` when git cannot read the file.
///
/// ```
/// let input = b"[user]\n\tmail = me@example.com\n[push]\n\tdefault = currnet # see docs\n";
/// let fixes = gitconfig::fix::fixes(input).unwrap();
/// assert_eq!(
///     gitconfig::fix::apply(input, &fixes),
///     b"[user]\n\temail = me@example.com\n[push]\n\tdefault = current # see docs\n"
/// );
/// ```
pub fn fixes(input: &[u8]) -> Result<Vec<Fix>, Error> {
    let before = lint::lint(input)?;
    let cfg = crate::parse(input)?;
    let entries = cfg.entries();
    let lines = Lines::new(input);
    let start_line: Vec<usize> = entries
        .iter()
        .map(|e| lines.line_of(e.span().start))
        .collect();
    let keys: BTreeSet<&[u8]> = entries.iter().map(|e| e.key()).collect();
    let mut aliases: BTreeMap<Vec<u8>, &[u8]> = BTreeMap::new();
    for e in entries {
        if let ((b"alias", None), Some(v)) = ((e.section(), e.subsection()), e.value()) {
            aliases.insert(e.name().to_ascii_lowercase(), v);
        }
    }
    let alias = |name: &[u8]| aliases.get(&name.to_ascii_lowercase()).copied();
    // What git does with each alias, worked out at once (chains share
    // their walks) when the first BadAlias comes.
    let mut runs: Option<BTreeMap<&[u8], Option<lint::AliasRun>>> = None;
    let mut out: Vec<Fix> = Vec::new();
    for f in &before {
        // The entries that start on the finding's line.
        let first = start_line.partition_point(|&l| l < f.line);
        let on_line = (first..entries.len()).take_while(|&j| start_line[j] == f.line);
        for e in on_line.map(|j| &entries[j]) {
            let Some(raw) = Raw::scan(input, e) else {
                continue;
            };
            let fix = match f.hazard {
                Hazard::UnknownKey => rename(e, &raw, &keys),
                Hazard::BadValue => e.value().and_then(|v| {
                    let word = lint::suggest_value(e.key(), v).map(|w| w.as_bytes().to_vec());
                    let new = word.or_else(|| lint::suggest_refspec(e.key(), v))?;
                    raw.set_value(input, &new)
                }),
                Hazard::ShortHexColor => e.value().and_then(|v| {
                    let new = long_colors(v)?;
                    raw.set_value(input, &new)
                }),
                Hazard::CommentedHexColor => raw.uncomment_color(input, e.value()),
                Hazard::BadAlias if (e.section(), e.subsection()) == (b"alias", None) => {
                    let runs = runs.get_or_insert_with(|| {
                        let names: Vec<&[u8]> = aliases.keys().map(Vec::as_slice).collect();
                        let found = lint::alias_runs(alias, &names, false);
                        names.into_iter().zip(found).collect()
                    });
                    let run = runs.get(&e.name()).and_then(Option::as_ref);
                    shell_alias(run, e).and_then(|v| raw.set_value(input, &v))
                }
                _ => None,
            };
            if let Some((range, replacement)) = fix {
                let mut same_line = out.iter().rev().take_while(|o| o.line == f.line);
                if !same_line.any(|o| overlaps(&o.range, &range)) {
                    out.push(Fix {
                        line: f.line,
                        hazard: f.hazard,
                        range,
                        replacement,
                    });
                }
                break;
            }
        }
    }
    out.sort_by_key(|f| f.range.start);
    // Keep only repairs that lint confirms. Each round lints once: drop the
    // repairs on lines lint objects to; a new finding on a line no repair
    // touched comes from a repair that reaches other lines (an alias
    // another runs, a key renamed): drop those kinds, then everything.
    for round in 0..8 {
        let Ok(after) = lint::lint(&apply(input, &out)) else {
            out.clear();
            break;
        };
        let lines: BTreeSet<usize> = out.iter().map(|f| f.line).collect();
        let repaired: BTreeSet<(usize, Hazard)> = out.iter().map(|f| (f.line, f.hazard)).collect();
        let (mut bad, mut stray) = (BTreeSet::new(), false);
        for a in &after {
            if repaired.contains(&(a.line, a.hazard)) {
                bad.insert(a.line);
            } else if before.binary_search(a).is_err() {
                if !lines.contains(&a.line) {
                    stray = true;
                } else if a.hazard.severity() != Severity::Portability {
                    bad.insert(a.line);
                }
            }
        }
        if bad.is_empty() && !stray {
            return Ok(out);
        }
        if !bad.is_empty() {
            out.retain(|f| !bad.contains(&f.line));
        } else if round < 2 {
            out.retain(|f| !matches!(f.hazard, Hazard::BadAlias | Hazard::UnknownKey));
        } else {
            out.clear();
        }
    }
    out.clear();
    Ok(out)
}

/// `input` with the repairs made. `fixes` must be in order and not
/// overlap, as [`fixes`] returns them.
pub fn apply(input: &[u8], fixes: &[Fix]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut at = 0;
    for f in fixes {
        out.extend_from_slice(&input[at..f.range.start]);
        out.extend_from_slice(&f.replacement);
        at = f.range.end;
    }
    out.extend_from_slice(&input[at..]);
    out
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end || a.start == b.start
}

/// Where each line starts.
struct Lines(Vec<usize>);

impl Lines {
    fn new(input: &[u8]) -> Self {
        let mut starts = Vec::new();
        starts.push(0);
        starts.extend(
            input
                .iter()
                .enumerate()
                .filter(|&(_, &c)| c == b'\n')
                .map(|(i, _)| i + 1),
        );
        Lines(starts)
    }

    fn line_of(&self, offset: usize) -> usize {
        self.0.partition_point(|&s| s <= offset)
    }
}

/// An entry's text: the name as written, the value (quotes included,
/// trailing blanks not), and a comment after it.
struct Raw {
    name: Range<usize>,
    /// Where the value starts and ends; `None` for an entry with no `=`.
    value: Option<Range<usize>>,
    comment: Option<Range<usize>>,
}

impl Raw {
    /// `None` for a value continued on the next line.
    fn scan(input: &[u8], e: &Entry) -> Option<Raw> {
        let span = e.span();
        let end = span.end.min(input.len());
        let mut i = span.start;
        while i < end && (input[i].is_ascii_alphanumeric() || input[i] == b'-') {
            i += 1;
        }
        let name = span.start..i;
        while i < end && matches!(input[i], b' ' | b'\t') {
            i += 1;
        }
        if i >= end || input[i] != b'=' {
            return Some(Raw {
                name,
                value: None,
                comment: None,
            });
        }
        i += 1;
        while i < end && matches!(input[i], b' ' | b'\t') {
            i += 1;
        }
        let start = i;
        let (mut last, mut quoted, mut comment) = (i, false, None);
        while i < end {
            match input[i] {
                b'\n' => break,
                b'\r' if input.get(i + 1) == Some(&b'\n') => break,
                b'\\' => {
                    match input.get(i + 1) {
                        Some(b'\n') | Some(b'\r') | None => return None,
                        _ => {}
                    }
                    i += 2;
                    last = i;
                    continue;
                }
                b'"' => {
                    quoted = !quoted;
                    last = i + 1;
                }
                b'#' | b';' if !quoted => {
                    let mut j = i;
                    while j < end && !matches!(input[j], b'\n' | b'\r') {
                        j += 1;
                    }
                    comment = Some(i..j);
                    break;
                }
                b' ' | b'\t' if !quoted => {}
                _ => last = i + 1,
            }
            i += 1;
        }
        Some(Raw {
            name,
            value: Some(start..last),
            comment,
        })
    }

    /// Replace the value with `new`, written as git writes values.
    fn set_value(&self, input: &[u8], new: &[u8]) -> Option<(Range<usize>, Vec<u8>)> {
        let range = self.value.clone()?;
        let mut replacement = crate::write::quote_value(new);
        if self.comment.as_ref().is_some_and(|c| c.start == range.end) {
            // `x = a;comment` keeps a blank before the comment.
            replacement.push(b' ');
        }
        (input[range.clone()] != replacement[..]).then_some((range, replacement))
    }

    /// `meta = bold #ff0000`: git reads `bold` and a comment; write
    /// `"bold #ff0000"`, when the comment is the color alone.
    fn uncomment_color(
        &self,
        input: &[u8],
        value: Option<&[u8]>,
    ) -> Option<(Range<usize>, Vec<u8>)> {
        let value_range = self.value.clone()?;
        let comment = self.comment.clone()?;
        let color = trim(&input[comment.clone()]);
        let hex = color.strip_prefix(b"#")?;
        if !(hex.len() == 3 || hex.len() == 6) || !hex.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        let mut new = value.unwrap_or_default().to_vec();
        if !new.is_empty() {
            new.push(b' ');
        }
        new.extend_from_slice(color);
        crate::color::parse(&new).ok()?;
        // Blanks after the color stay.
        let end = comment.start
            + input[comment.clone()]
                .iter()
                .rposition(|c| !c.is_ascii_whitespace())
                .map_or(0, |i| i + 1);
        Some((value_range.start..end, crate::write::quote_value(&new)))
    }
}

fn trim(s: &[u8]) -> &[u8] {
    let start = s
        .iter()
        .position(|c| !c.is_ascii_whitespace())
        .unwrap_or(s.len());
    let end = s
        .iter()
        .rposition(|c| !c.is_ascii_whitespace())
        .map_or(start, |i| i + 1);
    &s[start..end]
}

/// The variable name the key most likely means, when only the name is
/// misspelt.
fn rename(e: &Entry, raw: &Raw, keys: &BTreeSet<&[u8]>) -> Option<(Range<usize>, Vec<u8>)> {
    let want = lint::suggest(e.key())?;
    let (sec, sub, name) = crate::key::split3(want.as_bytes());
    let placeholder = |s: &[u8]| s.first() == Some(&b'<') && s.last() == Some(&b'>');
    let same_sub = match (sub, e.subsection()) {
        (None, None) => true,
        (Some(w), Some(have)) => placeholder(w) || w == have,
        _ => false,
    };
    if !sec.eq_ignore_ascii_case(e.section()) || !same_sub || name.eq_ignore_ascii_case(e.name()) {
        return None;
    }
    if raw.name.len() != e.name().len() {
        return None;
    }
    // Where the key is set already, the rename would change which value
    // git uses.
    let key = &e.key()[..e.key().len() - e.name().len()];
    let mut target = key.to_vec();
    target.extend(name.iter().map(u8::to_ascii_lowercase));
    if keys.contains(&target[..]) {
        return None;
    }
    Some((raw.name.clone(), name.to_vec()))
}

/// `#rgb` words become `#rrggbb`.
fn long_colors(value: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(value.len() + 6);
    let mut changed = false;
    for (i, word) in value.split(|c| c.is_ascii_whitespace()).enumerate() {
        if i > 0 {
            out.push(b' ');
        }
        match word.strip_prefix(b"#") {
            Some(hex) if hex.len() == 3 && hex.iter().all(u8::is_ascii_hexdigit) => {
                out.push(b'#');
                for &c in hex {
                    out.extend_from_slice(&[c, c]);
                }
                changed = true;
            }
            _ => out.extend_from_slice(word),
        }
    }
    (changed && crate::color::parse_before_2_46(&out).is_ok()).then_some(out)
}

/// `lg = --no-pager log` as `!git --no-pager log`, when the alias itself
/// (not one it runs) starts with an option git may not take from an alias,
/// and its value means the same to a shell.
fn shell_alias(run: Option<&lint::AliasRun>, e: &Entry) -> Option<Vec<u8>> {
    let run = run?;
    if run.alias != e.name() || !matches!(run.failure, AliasFailure::ChangesEnvironment(_)) {
        return None;
    }
    let v = e.value()?;
    let plain = |c: &u8| c.is_ascii_alphanumeric() || b" -_=.,:/%@+^".contains(c);
    if !v.iter().all(plain) {
        return None;
    }
    let mut out = b"!git ".to_vec();
    out.extend_from_slice(v);
    Some(out)
}
