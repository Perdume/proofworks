//! EditorConfig section names through `ecfg` (the EditorConfig core-py
//! 0.17 matcher, checked against it): the pattern is the text between `[`
//! and `]` in an `.editorconfig` at the top of the tree, the path is a file
//! below it. A pattern without `/` matches the file name at any depth; one
//! with `/` is anchored to the directory of the `.editorconfig`.

use crate::{Options, PatternError};

pub fn matches(pattern: &str, path: &str, _o: &Options) -> Result<bool, PatternError> {
    if path.is_empty() || path.starts_with('/') || path.split('/').any(|c| c == "." || c == "..") {
        return Err(PatternError::Unsupported(
            "editorconfig: give the file path relative to the .editorconfig, without . or .. components".into(),
        ));
    }
    let target = alloc::format!("/{path}");
    Ok(ecfg::matches("/.editorconfig", pattern, &target))
}
