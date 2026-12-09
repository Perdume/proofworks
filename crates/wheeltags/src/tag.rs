//! PEP 425 tags: `interpreter-abi-platform`, and compressed tag sets such as
//! `py2.py3-none-any` (`packaging.tags.parse_tag`, 26.3).

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::pystr;

/// One tag triple. Every component is lowercased (`str.lower()`), as
/// `packaging.tags.Tag` stores it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Tag {
    /// Interpreter, e.g. `cp312`, `py3`, `pp310`.
    pub interpreter: String,
    /// ABI, e.g. `cp312`, `abi3`, `none`, `pypy310_pp73`.
    pub abi: String,
    /// Platform, e.g. `manylinux_2_17_x86_64`, `macosx_11_0_arm64`, `any`.
    pub platform: String,
}

impl Tag {
    /// A tag from its three components, lowercased.
    pub fn new(interpreter: &str, abi: &str, platform: &str) -> Tag {
        Tag {
            interpreter: pystr::lower(interpreter),
            abi: pystr::lower(abi),
            platform: pystr::lower(platform),
        }
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}-{}", self.interpreter, self.abi, self.platform)
    }
}

/// Why a tag string is not a tag (`packaging.tags.InvalidTag`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum TagError {
    /// A component, or a member of a compressed set, is empty (`py3..py2`, `py3--any`).
    EmptyComponent(String),
    /// Not exactly three `-`-separated components.
    ComponentCount(usize),
    /// An interpreter is not a Python identifier (`3py`, `py-3`).
    Interpreter(String),
    /// The compressed set expands to more than [`MAX_TAGS`] tags. packaging
    /// has no limit unless asked (`parse_tag(..., limit=N)`), and pip asks for
    /// none, so pip would try to build them all.
    TooMany(u128),
}

/// The most tags one compressed tag set may expand to.
pub const MAX_TAGS: u128 = 1 << 16;

impl fmt::Display for TagError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TagError::EmptyComponent(c) => write!(f, "empty tag component in '{c}'"),
            TagError::ComponentCount(n) => write!(
                f,
                "a tag has 3 components (interpreter-abi-platform), not {n}"
            ),
            TagError::Interpreter(i) => {
                write!(f, "interpreter tag '{i}' is not a Python identifier")
            }
            TagError::TooMany(n) => write!(
                f,
                "the compressed tag set expands to {n} tags (limit {MAX_TAGS})"
            ),
        }
    }
}

/// Whether the members of each compressed component are in sorted order, as
/// PEP 425 asks (`packaging.tags.parse_tag(..., validate_order=True)`; pip
/// does not check it).
pub fn is_sorted(tag: &str) -> bool {
    tag.split('-').all(|component| {
        let parts: Vec<&str> = component.split('.').collect();
        parts.windows(2).all(|w| w[0] <= w[1])
    })
}

/// Expand a tag string into its tags, like `packaging.tags.parse_tag`
/// (duplicates removed, first occurrence kept, in interpreter, ABI, platform
/// order).
pub fn parse_tag(tag: &str) -> Result<Vec<Tag>, TagError> {
    let components: Vec<Vec<&str>> = tag.split('-').map(|c| c.split('.').collect()).collect();
    for c in &components {
        if c.iter().any(|p| p.is_empty()) {
            return Err(TagError::EmptyComponent(c.join(".")));
        }
    }
    if components.len() != 3 {
        return Err(TagError::ComponentCount(components.len()));
    }
    for i in &components[0] {
        if !pystr::is_identifier(i) {
            return Err(TagError::Interpreter(String::from(*i)));
        }
    }
    let count = components.iter().map(|c| c.len() as u128).product::<u128>();
    if count > MAX_TAGS {
        return Err(TagError::TooMany(count));
    }
    let mut seen = BTreeSet::new();
    let mut out: Vec<Tag> = Vec::new();
    for i in &components[0] {
        for a in &components[1] {
            for p in &components[2] {
                let t = Tag::new(i, a, p);
                if seen.insert(t.clone()) {
                    out.push(t);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn compressed() {
        let t = parse_tag("py2.py3-none-any").unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!(t[1].to_string(), "py3-none-any");
        assert_eq!(
            parse_tag("PY3-NONE-ANY").unwrap()[0].to_string(),
            "py3-none-any"
        );
        assert!(matches!(
            parse_tag("py3..py2-none-any"),
            Err(TagError::EmptyComponent(_))
        ));
        assert!(matches!(
            parse_tag("3py-none-any"),
            Err(TagError::Interpreter(_))
        ));
        assert!(matches!(
            parse_tag("py3-none"),
            Err(TagError::ComponentCount(2))
        ));
        assert!(is_sorted("py2.py3-none-any"));
        assert!(!is_sorted("py3.py2-none-any"));
    }
}
