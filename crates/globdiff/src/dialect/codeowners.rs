//! CODEOWNERS (GitHub) through the workspace's `codeowners` crate, whose
//! GitHub dialect is a port of `github.com/hmarr/codeowners` checked against
//! it (crates/codeowners). One pattern is a CODEOWNERS line `PATTERN @owner`;
//! a [`crate::PatternList`] is the whole file (lines with their owners), the
//! last matching line decides, and a line without owners leaves the path
//! unowned.
//!
//! Differences from gitignore that matter here: `*` at the end does not
//! reach into subdirectories (`docs/*` owns `docs/a.md`, not
//! `docs/x/a.md`), `!` and `[]` are not supported (GitHub's documentation),
//! and a pattern is case-sensitive.
//!
//! Which patterns GitHub refuses comes from GitHub's own syntax check
//! (`GET /repos/{owner}/{repo}/codeowners/errors`, tests/corpus/codeowners.txt):
//! three `*` in a row, an unescaped `[` or `]`, and a `\` before anything but
//! a tab, a space, `#`, `[`, `]` or another `\`. GitHub accepts many
//! characters the reference implementation refuses (`!`, `~`, `{`, `,`,
//! non-ASCII letters...); how GitHub matches those is not known, so they give
//! [`PatternError::Unsupported`].

use crate::list::Decision;
use crate::{Options, PatternError};
use alloc::format;
use alloc::string::String;
use codeowners::{Dialect as Co, Ruleset};

fn check_path(path: &str) -> Result<(), PatternError> {
    if path.is_empty()
        || path.starts_with('/')
        || path
            .split('/')
            .any(|c| c.is_empty() || c == "." || c == "..")
    {
        return Err(PatternError::Unsupported(
            "codeowners: give the path relative to the top of the repository, without ., .. or empty components".into(),
        ));
    }
    Ok(())
}

/// The reference parser (hmarr/codeowners) is stricter than GitHub: a
/// character it refuses in a pattern GitHub accepted is not modelled.
fn parse(text: &str) -> Result<Ruleset, PatternError> {
    Ruleset::parse(text).map_err(|e| {
        PatternError::Unsupported(format!(
            "codeowners: line {}: the reference implementation refuses it ({}); GitHub's reading is not recorded",
            e.line, e.message
        ))
    })
}

/// GitHub's own refusals (recorded), before the reference parser.
fn github_check(pattern: &str) -> Result<(), PatternError> {
    let c: alloc::vec::Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '*' if c[i..].iter().take_while(|&&x| x == '*').count() > 2 => {
                return Err(PatternError::Rejected(
                    "codeowners: GitHub refuses three `*` in a row".into(),
                ));
            }
            '[' | ']' => {
                return Err(PatternError::Rejected(
                    "codeowners: GitHub refuses an unescaped `[` or `]`".into(),
                ));
            }
            '\\' => match c.get(i + 1) {
                Some('\t' | ' ' | '#' | '[' | ']' | '\\') => i += 1,
                Some(_) => {
                    return Err(PatternError::Rejected(
                        "codeowners: GitHub refuses a `\\` before anything but a tab, a space, `#`, `[`, `]` or `\\`".into(),
                    ));
                }
                None => {}
            },
            _ => {}
        }
        i += 1;
    }
    if pattern.contains("\\#") || pattern.contains("\\[") || pattern.contains("\\]") {
        return Err(PatternError::Unsupported(
            "codeowners: GitHub accepts `\\#`, `\\[` and `\\]`; the reference implementation does not, and GitHub's matching of them is not recorded".into(),
        ));
    }
    Ok(())
}

pub fn matches(pattern: &str, path: &str, _o: &Options) -> Result<bool, PatternError> {
    if pattern.contains('\n') {
        return Err(PatternError::Rejected(
            "codeowners: a pattern is one line; it cannot contain a newline".into(),
        ));
    }
    let trimmed = pattern.trim_matches(|c: char| c == ' ' || c == '\t' || c == '\r');
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return Err(PatternError::Unsupported(
            "codeowners: an empty line or a `#` comment is not a pattern".into(),
        ));
    }
    github_check(trimmed)?;
    let rs = parse(&format!("{pattern} @globdiff"))?;
    if rs.rules().len() != 1 || rs.rules()[0].owners().len() != 1 {
        return Err(PatternError::Unsupported(
            "codeowners: give one pattern (escape a space in it as `\\ `; text after whitespace is an owner)".into(),
        ));
    }
    check_path(path)?;
    Ok(!rs.owners(Co::GitHub, path).is_empty())
}

/// The whole file: `patterns` are its lines (pattern and owners).
pub fn decide(lines: &[String], path: &str, _o: &Options) -> Result<Decision, PatternError> {
    if lines.iter().any(|l| l.contains('\n')) {
        return Err(PatternError::Rejected(
            "codeowners: a line cannot contain a newline".into(),
        ));
    }
    for (k, l) in lines.iter().enumerate() {
        let l = l.trim_matches(|c: char| c == ' ' || c == '\t' || c == '\r');
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        // the pattern is the text before the first unescaped space or tab
        let mut end = l.len();
        let mut esc = false;
        for (j, ch) in l.char_indices() {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == ' ' || ch == '\t' {
                end = j;
                break;
            }
        }
        github_check(&l[..end]).map_err(|e| match e {
            PatternError::Rejected(m) => PatternError::Rejected(format!("line {}: {m}", k + 1)),
            PatternError::Unsupported(m) => {
                PatternError::Unsupported(format!("line {}: {m}", k + 1))
            }
        })?;
    }
    let mut text = String::new();
    for l in lines {
        text.push_str(l);
        text.push('\n');
    }
    let rs = parse(&text)?;
    check_path(path)?;
    Ok(match rs.matching_rule(Co::GitHub, path) {
        Some(rule) => Decision {
            selected: !rule.owners().is_empty(),
            by: Some(rule.line() - 1),
            via_parent: None,
        },
        None => Decision {
            selected: false,
            by: None,
            via_parent: None,
        },
    })
}
