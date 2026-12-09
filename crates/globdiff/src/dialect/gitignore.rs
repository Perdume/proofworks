//! gitignore through `ignorespec` (git 2.56's `wildmatch.c` and `dir.c`):
//! one pattern is a `.gitignore` with one line at the top of the
//! repository; a [`crate::PatternList`] is the whole file. A path is
//! ignored when the deciding pattern is not a `!` pattern, or when an
//! ancestor directory is excluded (git never looks inside it).

use crate::list::Decision;
use crate::{Options, PatternError};
use alloc::string::String;
use alloc::vec::Vec;
use ignorespec::Ignore;

pub fn matches(pattern: &str, path: &str, o: &Options) -> Result<bool, PatternError> {
    decide(&[String::from(pattern)], path, o).map(|d| d.selected)
}

pub fn decide(patterns: &[String], path: &str, o: &Options) -> Result<Decision, PatternError> {
    if patterns.iter().any(|p| p.contains('\n')) {
        return Err(PatternError::Rejected("gitignore: a pattern is one line; it cannot contain a newline".into()));
    }
    let (path, is_dir) = match path.strip_suffix('/') {
        Some(s) => (s, true),
        None => (path, o.is_dir),
    };
    if path.is_empty() || path.starts_with('/') || path.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return Err(PatternError::Unsupported(
            "gitignore: give the path relative to the top of the repository, without ., .. or empty components".into(),
        ));
    }
    let mut text: Vec<u8> = Vec::new();
    for p in patterns {
        text.extend_from_slice(p.as_bytes());
        text.push(b'\n');
    }
    let mut ig = Ignore::new();
    ig.set_ignore_case(o.nocase);
    ig.add_gitignore(b"", &text);
    let d = ig.decide(path.as_bytes(), is_dir);
    Ok(Decision {
        selected: d.is_ignored(),
        by: d.matched.map(|m| m.line() as usize - 1),
        via_parent: d.excluded_dir,
    })
}
