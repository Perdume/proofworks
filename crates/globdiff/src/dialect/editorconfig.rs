//! EditorConfig section names through `ecfg` (the EditorConfig core-py
//! 0.17 matcher, checked against it): the pattern is the text between `[`
//! and `]` in an `.editorconfig` at the top of the tree, the path is a file
//! below it. A pattern without `/` matches the file name at any depth; one
//! with `/` is anchored to the directory of the `.editorconfig`.
//!
//! core-py turns a section name into a Python regular expression, and in a
//! bracket expression it emits regex syntax for `*`, `?`, `{`, `}` and `,`
//! and keeps a `]` right after `[` / `[!` as Python's literal `]`. What such
//! a pattern matches is decided by Python's `re` class parser, which `ecfg`
//! does not model (FINDINGS.md). The same holds for a `[` whose bracket is
//! cut by a `/`: core-py pastes the text between `[` and `/` into the regex
//! unchanged, so `[a.b/` has a `.` that matches any character and `[\!/` an
//! escaped `!`. Patterns with regex syntax in either place are reported as
//! [`PatternError::Unsupported`] instead of a guess.

use crate::{Options, PatternError};

/// A bracket expression that core-py opens (no unescaped `/` before its `]`)
/// and that holds regex syntax after translation, or starts with `]`; or a
/// `[` cut by a `/` whose pasted span holds Python regex syntax.
pub fn python_class_quirk(pattern: &str) -> bool {
    let p: alloc::vec::Vec<char> = pattern.chars().collect();
    let mut i = 0;
    let mut in_brackets = false;
    while i < p.len() {
        let c = p[i];
        i += 1;
        if in_brackets {
            if matches!(c, '*' | '?' | '{' | '}' | ',') {
                return true;
            }
            if c == ']' && (i < 2 || p[i - 2] != '\\') {
                in_brackets = false;
            }
            continue;
        }
        if c != '[' {
            continue;
        }
        let mut pos = i;
        let mut has_slash = false;
        while pos < p.len() && p[pos] != ']' {
            if p[pos] == '/' && p[pos - 1] != '\\' {
                has_slash = true;
                break;
            }
            pos += 1;
        }
        if has_slash {
            if p[i..pos].iter().any(|c| "\\.^$*+?{}[()|".contains(*c)) {
                return true;
            }
            i = pos + 1;
            continue;
        }
        if i < p.len() && (p[i] == '!' || p[i] == '^') {
            i += 1;
        }
        if p.get(i) == Some(&']') {
            return true;
        }
        in_brackets = true;
    }
    false
}

pub fn matches(pattern: &str, path: &str, _o: &Options) -> Result<bool, PatternError> {
    if path.is_empty() || path.starts_with('/') || path.split('/').any(|c| c == "." || c == "..") {
        return Err(PatternError::Unsupported(
            "editorconfig: give the file path relative to the .editorconfig, without . or .. components".into(),
        ));
    }
    if python_class_quirk(pattern) {
        return Err(PatternError::Unsupported(
            "editorconfig: core-py turns this bracket expression into Python regex syntax whose meaning it leaves to Python's re module".into(),
        ));
    }
    let target = alloc::format!("/{path}");
    Ok(ecfg::matches("/.editorconfig", pattern, &target))
}
