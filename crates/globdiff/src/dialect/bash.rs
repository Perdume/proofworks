//! bash 5.3 pathname expansion with `shopt -s globstar extglob` (and
//! `dotglob`, `nocaseglob` from the options), through `ignorespec::glob`:
//! brace expansion, then each word is a literal or a pattern.
//!
//! The pattern is one shell word as typed in a script, unquoted. Shell
//! syntax that is not part of a glob (`(`, `|`, quotes, `$`, a leading `~`
//! or `#`, a trailing `\`) and therefore the `extglob` operators `?(…)`,
//! `*(…)`, `+(…)`, `@(…)`, `!(…)` give [`PatternError::Unsupported`]: the
//! oracle records bash with extglob on, and for every other word extglob
//! does not change the answer. A path is relative to where the word is
//! expanded, without `.`, `..` or empty components.

use crate::{Options, PatternError};
use ignorespec::glob::{shell_words, Glob, Options as GlobOptions, Word};

pub fn matches(pattern: &str, path: &str, o: &Options) -> Result<bool, PatternError> {
    let p = pattern.as_bytes();
    let mut i = 0;
    while i < p.len() {
        match p[i] {
            b'\\' if matches!(p.get(i + 1), None | Some(b'\n')) => {
                return Err(PatternError::Unsupported("bash: a trailing backslash continues the line".into()));
            }
            b'\\' => i += 1,
            b'(' | b')' | b'|' | b';' | b'&' | b'<' | b'>' | b' ' | b'\t' | b'\n' | b'\'' | b'"' | b'$' | b'`' => {
                return Err(PatternError::Unsupported(alloc::format!(
                    "bash: `{}` is shell syntax, not part of a glob word (extglob operators are not modelled)",
                    p[i] as char
                )));
            }
            _ => {}
        }
        i += 1;
    }
    if matches!(p.first(), Some(b'~' | b'#')) {
        return Err(PatternError::Unsupported("bash: a word starting with ~ or # is not a glob".into()));
    }
    let (path, is_dir) = match path.strip_suffix('/') {
        Some(s) => (s, true),
        None => (path, o.is_dir),
    };
    if path.is_empty() || path.starts_with('/') || path.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return Err(PatternError::Unsupported(
            "bash: give the path relative to where the word is expanded, without ., .. or empty components".into(),
        ));
    }
    let opts = GlobOptions { globstar: true, dotglob: o.dot, nocaseglob: o.nocase };
    for word in shell_words(p) {
        let hit = match word {
            // a word without glob characters stands for itself, whether or
            // not it exists; `a/`, `./a` and `a//` all name `a`
            Word::Literal(l) => {
                let comps: alloc::vec::Vec<&[u8]> =
                    l.split(|&c| c == b'/').filter(|c| !c.is_empty() && *c != b".").collect();
                !l.starts_with(b"/") && comps.join(&b'/') == path.as_bytes()
            }
            Word::Pattern(w) => Glob::new(&w, opts).matches(path.as_bytes(), is_dir),
        };
        if hit {
            return Ok(true);
        }
    }
    Ok(false)
}
