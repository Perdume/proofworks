//! TOML 1.1 to TOML 1.0, by minimal edits, checked by re-parsing.

use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{Error, ErrorKind};
use crate::{Feature, FeatureUse, Version, parse, parse_detect};

/// The result of [`downgrade`].
#[derive(Clone, Debug)]
pub struct Downgraded {
    /// A TOML 1.0 document. Byte-identical to the input if the input was
    /// already TOML 1.0.
    pub text: String,
    /// The 1.1 constructs that were rewritten, in the input's coordinates.
    pub rewritten: Vec<FeatureUse>,
    /// Comments inside inline tables, which TOML 1.0 cannot hold and which
    /// were removed (text without the newline).
    pub dropped_comments: Vec<String>,
}

/// Rewrites a TOML 1.1 document as TOML 1.0 with the same meaning.
///
/// Each 1.1 construct gets the smallest edit that expresses it in 1.0:
///
/// | 1.1 | 1.0 |
/// |---|---|
/// | `\e` | `\u001B` |
/// | `\xHH` | `\u00HH` |
/// | `07:32`, `...T07:32Z` | `07:32:00`, `...T07:32:00Z` |
/// | trailing comma in `{ ... , }` | removed |
/// | newline inside `{ ... }` | one space |
/// | comment inside `{ ... }` | removed (listed in `dropped_comments`) |
///
/// Everything else, including comments and layout elsewhere, is kept byte
/// for byte. The result is then parsed as TOML 1.0 and compared with the 1.1
/// parse of the input ([`Table::same`](crate::Table::same)); a mismatch would be
/// a bug and is reported as [`ErrorKind::Internal`] rather than returned.
pub fn downgrade(src: &str) -> Result<Downgraded, Error> {
    let detected = parse_detect(src)?;
    if detected.features.is_empty() {
        return Ok(Downgraded { text: String::from(src), rewritten: Vec::new(), dropped_comments: Vec::new() });
    }
    let mut out = String::with_capacity(src.len() + 16 * detected.features.len());
    let mut dropped = Vec::new();
    let mut at = 0;
    for f in &detected.features {
        out.push_str(&src[at..f.start]);
        let text = &src[f.start..f.end];
        match f.feature {
            Feature::EscapeE => out.push_str("\\u001B"),
            Feature::EscapeX => {
                out.push_str("\\u00");
                out.push_str(&text[2..4]);
            }
            Feature::TimeWithoutSeconds => out.push_str(":00"),
            Feature::InlineTableTrailingComma => {}
            Feature::InlineTableNewline => out.push(' '),
            Feature::InlineTableComment => dropped.push(String::from(text)),
        }
        at = f.end;
    }
    out.push_str(&src[at..]);
    let internal = || Error { kind: ErrorKind::Internal, offset: 0, line: 1, column: 1 };
    match parse(&out, Version::V1_0) {
        Ok(t) if t.same(&detected.table) => {}
        _ => return Err(internal()),
    }
    Ok(Downgraded { text: out, rewritten: detected.features, dropped_comments: dropped })
}
