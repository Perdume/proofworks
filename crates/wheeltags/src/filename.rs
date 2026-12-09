//! Wheel file names, read the way `packaging.utils.parse_wheel_filename`
//! (26.3, the copy pip 26.3 vendors) reads them:
//!
//! ```text
//! {name}-{version}(-{build})?-{interpreter}-{abi}-{platform}.whl
//! ```

use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use crate::pystr;
use crate::tag::{Tag, TagError, parse_tag};
use crate::version::Version;

/// The optional build tag: a number, then anything (`1`, `2b`, `1fixedarch`).
/// pip prefers the higher build tag among wheels of the same version and
/// tag priority, comparing the number numerically, then the rest as text.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Build {
    /// The leading digits, without leading zeros.
    pub number: String,
    /// The rest, up to the first line feed (packaging matches it with `.*`).
    pub rest: String,
}

impl Ord for Build {
    fn cmp(&self, other: &Build) -> Ordering {
        pystr::cmp_decimal(&self.number, &other.number).then_with(|| self.rest.cmp(&other.rest))
    }
}

impl PartialOrd for Build {
    fn partial_cmp(&self, other: &Build) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A parsed wheel file name.
#[derive(Clone, Debug)]
pub struct WheelName {
    /// The file name as given.
    pub filename: String,
    /// The project name, normalized (`Foo_Bar` → `foo-bar`).
    pub name: String,
    /// The version.
    pub version: Version,
    /// The build tag, if any.
    pub build: Option<Build>,
    /// The tag string (`cp312-cp312-manylinux_2_17_x86_64.manylinux2014_x86_64`).
    pub tag_text: String,
    /// Every tag the tag string expands to.
    pub tags: Vec<Tag>,
}

/// Why a file name is not a wheel file name (`InvalidWheelFilename`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FilenameError {
    /// It does not end in `.whl` (lowercase).
    Extension,
    /// It does not have 5 or 6 `-`-separated parts; carries the count.
    Parts(usize),
    /// The project name is empty, has a character other than letters,
    /// digits, `_` and `.`, or has `__`.
    ProjectName(String),
    /// The version is not a PEP 440 version.
    Version(String),
    /// The build tag does not start with a digit.
    Build(String),
    /// The tag string is not a tag.
    Tag(TagError),
}

impl FilenameError {
    /// A short stable name for the kind of error.
    pub fn kind(&self) -> &'static str {
        match self {
            FilenameError::Extension => "extension",
            FilenameError::Parts(_) => "parts",
            FilenameError::ProjectName(_) => "name",
            FilenameError::Version(_) => "version",
            FilenameError::Build(_) => "build",
            FilenameError::Tag(_) => "tag",
        }
    }
}

impl fmt::Display for FilenameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FilenameError::Extension => f.write_str("a wheel file name ends in '.whl'"),
            FilenameError::Parts(n) => write!(
                f,
                "a wheel file name has 5 or 6 parts separated by '-' (name-version[-build]-python-abi-platform), not {n}"
            ),
            FilenameError::ProjectName(s) => write!(
                f,
                "invalid project name '{s}': letters, digits, '_' and '.' only, no '__' (a '-' in the name must be written '_')"
            ),
            FilenameError::Version(s) => write!(f, "'{s}' is not a PEP 440 version"),
            FilenameError::Build(s) => write!(f, "build tag '{s}' does not start with a digit"),
            FilenameError::Tag(e) => write!(f, "invalid tag: {e}"),
        }
    }
}

/// `packaging.utils.canonicalize_name`: lowercase, runs of `-`, `_` and `.`
/// become one `-`.
pub fn canonicalize_name(name: &str) -> String {
    let lowered = pystr::lower(name).replace(['_', '.'], "-");
    let mut out = String::with_capacity(lowered.len());
    for c in lowered.chars() {
        if c == '-' && out.ends_with('-') {
            continue;
        }
        out.push(c);
    }
    out
}

/// Parse a wheel file name (not a path: pass the last path component).
pub fn parse_wheel_name(filename: &str) -> Result<WheelName, FilenameError> {
    let stem = filename
        .strip_suffix(".whl")
        .ok_or(FilenameError::Extension)?;
    let dashes = stem.matches('-').count();
    if dashes != 4 && dashes != 5 {
        return Err(FilenameError::Parts(dashes + 1));
    }
    let parts: Vec<&str> = stem.splitn(dashes - 1, '-').collect();
    let name_part = parts[0];
    if name_part.is_empty()
        || name_part.contains("__")
        || !name_part
            .chars()
            .all(|c| c == '_' || c == '.' || pystr::is_alnum(c))
    {
        return Err(FilenameError::ProjectName(String::from(name_part)));
    }
    let version =
        Version::parse(parts[1]).ok_or_else(|| FilenameError::Version(String::from(parts[1])))?;
    let build = if dashes == 5 {
        let b = parts[2];
        let digits = b.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return Err(FilenameError::Build(String::from(b)));
        }
        let rest = &b[digits..];
        let rest = rest.split('\n').next().unwrap_or("");
        Some(Build {
            number: pystr::decimal_value(&b[..digits]),
            rest: String::from(rest),
        })
    } else {
        None
    };
    let tag_text = parts[parts.len() - 1];
    let tags = parse_tag(tag_text).map_err(FilenameError::Tag)?;
    Ok(WheelName {
        filename: String::from(filename),
        name: canonicalize_name(name_part),
        version,
        build,
        tag_text: String::from(tag_text),
        tags,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn names() {
        let w = parse_wheel_name("Foo_Bar-1.0-1b-py2.py3-none-any.whl").unwrap();
        assert_eq!(w.name, "foo-bar");
        assert_eq!(w.version.to_string(), "1.0");
        assert_eq!(
            w.build,
            Some(Build {
                number: "1".into(),
                rest: "b".into()
            })
        );
        assert_eq!(w.tags.len(), 2);
        assert_eq!(
            parse_wheel_name("foo-1.0-py3-none-any.WHL").unwrap_err(),
            FilenameError::Extension
        );
        assert_eq!(
            parse_wheel_name("foo-bar-1.0-py3-none-any.whl")
                .unwrap_err()
                .kind(),
            "version"
        );
        assert_eq!(
            parse_wheel_name("foo-1.0-bar-py3-none-any.whl")
                .unwrap_err()
                .kind(),
            "build"
        );
        assert_eq!(
            parse_wheel_name("foo-1.0-py3-none.whl").unwrap_err(),
            FilenameError::Parts(4)
        );
        assert_eq!(
            parse_wheel_name("foo__bar-1.0-py3-none-any.whl")
                .unwrap_err()
                .kind(),
            "name"
        );
    }
}
