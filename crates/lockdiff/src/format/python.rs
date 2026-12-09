//! Shared pieces of the TOML lockfiles (Cargo, Poetry, uv, PDM) and of the
//! Python formats: reading a TOML document with typed accessors whose errors
//! name the key, PEP 503 name normalization, wheel and sdist file names.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{Artifact, ParseError};

pub(crate) use tomlguard::{Array, Table, Value};

pub(crate) fn err(message: impl Into<String>) -> ParseError {
    ParseError {
        offset: None,
        message: message.into(),
    }
}

/// Lines `<<<<<<< `, `=======` and `>>>>>>> ` at the start of lines: an
/// unresolved git merge. Every package manager here refuses such a file.
pub(crate) fn reject_conflict_markers(text: &str) -> Result<(), ParseError> {
    let mut ours = false;
    for line in text.split('\n') {
        if line.starts_with("<<<<<<<") {
            ours = true;
        } else if ours && line.starts_with(">>>>>>>") {
            return Err(err(
                "the file contains merge conflict markers (<<<<<<< ======= >>>>>>>); resolve the merge first",
            ));
        }
    }
    Ok(())
}

/// Decode the bytes as UTF-8 (a leading BOM is skipped).
pub(crate) fn utf8(bytes: &[u8]) -> Result<&str, ParseError> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    core::str::from_utf8(bytes).map_err(|e| ParseError {
        offset: Some(e.valid_up_to()),
        message: String::from("the file is not UTF-8"),
    })
}

/// Parse TOML (1.1, a superset of the 1.0 the tools write), after the
/// conflict-marker check.
pub(crate) fn toml(bytes: &[u8]) -> Result<Table, ParseError> {
    let text = utf8(bytes)?;
    reject_conflict_markers(text)?;
    tomlguard::parse(text, tomlguard::Version::V1_1).map_err(|e| ParseError {
        offset: Some(e.offset),
        message: format!("TOML {}:{}: {}", e.line, e.column, e.kind),
    })
}

/// Typed access to a table, with errors that say where.
pub(crate) struct Ctx<'a> {
    pub table: &'a Table,
    pub path: String,
}

impl<'a> Ctx<'a> {
    pub fn new(table: &'a Table, path: impl Into<String>) -> Ctx<'a> {
        Ctx {
            table,
            path: path.into(),
        }
    }
    fn at(&self, key: &str) -> String {
        if self.path.is_empty() {
            key.to_string()
        } else {
            format!("{}.{key}", self.path)
        }
    }
    pub fn get(&self, key: &str) -> Option<&'a Value> {
        self.table.get(key)
    }
    fn wrong(&self, key: &str, want: &str, v: &Value) -> ParseError {
        err(format!(
            "{}: expected {want}, found {}",
            self.at(key),
            v.type_name()
        ))
    }
    pub fn str_opt(&self, key: &str) -> Result<Option<&'a str>, ParseError> {
        match self.table.get(key) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.as_str())),
            Some(v) => Err(self.wrong(key, "a string", v)),
        }
    }
    pub fn str(&self, key: &str) -> Result<&'a str, ParseError> {
        self.str_opt(key)?
            .ok_or_else(|| err(format!("{}: missing", self.at(key))))
    }
    pub fn bool_opt(&self, key: &str) -> Result<Option<bool>, ParseError> {
        match self.table.get(key) {
            None => Ok(None),
            Some(Value::Boolean(b)) => Ok(Some(*b)),
            Some(v) => Err(self.wrong(key, "a boolean", v)),
        }
    }
    pub fn int_opt(&self, key: &str) -> Result<Option<i64>, ParseError> {
        match self.table.get(key) {
            None => Ok(None),
            Some(Value::Integer(i)) => Ok(Some(*i)),
            Some(v) => Err(self.wrong(key, "an integer", v)),
        }
    }
    pub fn array_opt(&self, key: &str) -> Result<Option<&'a Array>, ParseError> {
        match self.table.get(key) {
            None => Ok(None),
            Some(Value::Array(a)) => Ok(Some(a)),
            Some(v) => Err(self.wrong(key, "an array", v)),
        }
    }
    pub fn table_opt(&self, key: &str) -> Result<Option<Ctx<'a>>, ParseError> {
        match self.table.get(key) {
            None => Ok(None),
            Some(Value::Table(t)) => Ok(Some(Ctx::new(t, self.at(key)))),
            Some(v) => Err(self.wrong(key, "a table", v)),
        }
    }
    /// The tables of an array (`[[package]]`, `files = [{...}]`).
    pub fn tables(&self, key: &str) -> Result<Vec<Ctx<'a>>, ParseError> {
        let Some(a) = self.array_opt(key)? else {
            return Ok(Vec::new());
        };
        let mut out = Vec::with_capacity(a.len());
        for (i, v) in a.iter().enumerate() {
            match v {
                Value::Table(t) => out.push(Ctx::new(t, format!("{}[{i}]", self.at(key)))),
                v => {
                    return Err(err(format!(
                        "{}[{i}]: expected a table, found {}",
                        self.at(key),
                        v.type_name()
                    )));
                }
            }
        }
        Ok(out)
    }
    /// The strings of an array.
    pub fn strings(&self, key: &str) -> Result<Vec<&'a str>, ParseError> {
        let Some(a) = self.array_opt(key)? else {
            return Ok(Vec::new());
        };
        let mut out = Vec::with_capacity(a.len());
        for (i, v) in a.iter().enumerate() {
            match v {
                Value::String(s) => out.push(s.as_str()),
                v => {
                    return Err(err(format!(
                        "{}[{i}]: expected a string, found {}",
                        self.at(key),
                        v.type_name()
                    )));
                }
            }
        }
        Ok(out)
    }
}

/// PEP 503 normalized project name: lowercase, every run of `-`, `_` and `.`
/// folded to one `-` (`packaging.utils.canonicalize_name`).
pub fn canonical_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut sep = false;
    for c in name.chars() {
        if c == '-' || c == '_' || c == '.' {
            sep = true;
            continue;
        }
        if sep && !out.is_empty() {
            out.push('-');
        }
        sep = false;
        out.extend(c.to_lowercase());
    }
    if sep && out.is_empty() {
        // a name made only of separators stays a separator
        out.push('-');
    }
    out
}

/// The last path segment of a URL, without query or fragment, with `%XX`
/// escapes decoded (`torch-2.1.0%2Bcu121-…whl`).
pub(crate) fn url_file_name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let last = path.rsplit('/').next().unwrap_or(path);
    percent_decode(last)
}

pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = |c: u8| (c as char).to_digit(16);
            if let (Some(x), Some(y)) = (h(b[i + 1]), h(b[i + 2])) {
                out.push((x * 16 + y) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// The project and version a distribution file name declares:
/// `{name}-{version}(-{build})?-{python}-{abi}-{platform}.whl` (PEP 427, the
/// name with `_` for `-`), or an sdist `{name}-{version}.tar.gz` / `.zip` /
/// `.tar.bz2` / `.tgz` (PEP 625; older sdists keep the project's own
/// spelling, so the version is what follows the last `-` that starts a
/// version). Eggs and anything else: `None`.
pub fn python_file_name(file: &str) -> Option<(String, String)> {
    if let Some(stem) = file.strip_suffix(".whl") {
        let parts: Vec<&str> = stem.split('-').collect();
        if parts.len() != 5 && parts.len() != 6 {
            return None;
        }
        return Some((parts[0].to_string(), parts[1].to_string()));
    }
    let stem = [".tar.gz", ".zip", ".tar.bz2", ".tgz", ".tar.xz", ".tar"]
        .iter()
        .find_map(|ext| file.strip_suffix(ext))?;
    // the first `-` followed by something that parses as a version
    let bytes = stem.as_bytes();
    for (i, &c) in bytes.iter().enumerate() {
        if c == b'-' && i > 0 {
            let v = &stem[i + 1..];
            if verdiff::pep440::parse(v).is_some() {
                return Some((stem[..i].to_string(), v.to_string()));
            }
        }
    }
    None
}

/// Whether the file is a wheel (installs without running the project's code).
pub(crate) fn is_wheel(name: &str) -> bool {
    name.ends_with(".whl")
}

/// A Python package runs its build backend at install time when it has
/// distribution files and none of them is a wheel.
pub(crate) fn builds_from_source(files: &[Artifact]) -> bool {
    !files.is_empty() && !files.iter().any(|f| is_wheel(&f.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(canonical_name("Typing_Extensions"), "typing-extensions");
        assert_eq!(canonical_name("zope.interface"), "zope-interface");
        assert_eq!(canonical_name("a__b--c"), "a-b-c");
    }

    #[test]
    fn files() {
        let f = |s: &str| python_file_name(s).map(|(a, b)| format!("{a} {b}"));
        assert_eq!(
            f("requests-2.32.3-py3-none-any.whl").as_deref(),
            Some("requests 2.32.3")
        );
        assert_eq!(
            f("charset_normalizer-3.5.3-cp310-cp310-win32.whl").as_deref(),
            Some("charset_normalizer 3.5.3")
        );
        assert_eq!(
            f("python-dateutil-2.8.2.tar.gz").as_deref(),
            Some("python-dateutil 2.8.2")
        );
        assert_eq!(f("attrs-23.1.0.tar.gz").as_deref(), Some("attrs 23.1.0"));
        assert_eq!(f("x.egg"), None);
        assert_eq!(
            url_file_name("https://h/p/torch-2.1.0%2Bcu121-cp311-cp311-linux_x86_64.whl#sha256=00"),
            "torch-2.1.0+cu121-cp311-cp311-linux_x86_64.whl"
        );
    }
}
