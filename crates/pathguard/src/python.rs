//! CPython 3.13: `posixpath`, `ntpath` and the pure `pathlib` classes.
//!
//! `ntpath` is pure string code, so these are also the Windows semantics of
//! `os.path` (CPython on Windows swaps in C versions of `normpath` and
//! `splitroot` that are meant to agree; the recorded oracle ran the Python
//! code). Case-insensitive comparisons use Unicode lowercase like `str.lower`.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// `ValueError` raised by `commonpath`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValueError;

/// `posixpath`.
pub mod posixpath {
    use super::*;

    /// `posixpath.join(a, *p)`: an argument starting with `/` discards
    /// everything before it.
    pub fn join(a: &str, parts: &[&str]) -> String {
        let mut path = String::from(a);
        for b in parts {
            if b.starts_with('/') || path.is_empty() {
                path = String::from(*b);
            } else if path.ends_with('/') {
                path.push_str(b);
            } else {
                path.push('/');
                path.push_str(b);
            }
        }
        path
    }

    /// `posixpath.normpath(p)`: lexical; keeps exactly two leading slashes.
    pub fn normpath(p: &str) -> String {
        if p.is_empty() {
            return ".".to_string();
        }
        let mut initial = usize::from(p.starts_with('/'));
        if initial == 1 && p.starts_with("//") && !p.starts_with("///") {
            initial = 2;
        }
        let mut comps: Vec<&str> = Vec::new();
        for comp in p.split('/') {
            if comp.is_empty() || comp == "." {
                continue;
            }
            if comp != ".." || (initial == 0 && comps.is_empty()) || comps.last() == Some(&"..") {
                comps.push(comp);
            } else if !comps.is_empty() {
                comps.pop();
            }
        }
        let mut out = "/".repeat(initial);
        out.push_str(&comps.join("/"));
        if out.is_empty() { ".".to_string() } else { out }
    }

    /// `posixpath.isabs(p)`.
    pub fn isabs(p: &str) -> bool {
        p.starts_with('/')
    }

    /// `posixpath.splitroot(p)` -> (drive, root, tail); drive is always empty.
    pub fn splitroot(p: &str) -> (&str, &str, &str) {
        let b = p.as_bytes();
        if b.first() != Some(&b'/') {
            ("", "", p)
        } else if b.get(1) != Some(&b'/') || b.get(2) == Some(&b'/') {
            ("", &p[..1], &p[1..])
        } else {
            ("", &p[..2], &p[2..])
        }
    }

    /// `posixpath.commonpath(paths)`.
    pub fn commonpath(paths: &[&str]) -> Result<String, ValueError> {
        let first = paths.first().ok_or(ValueError)?;
        let abs = first.starts_with('/');
        if paths.iter().any(|p| p.starts_with('/') != abs) {
            return Err(ValueError);
        }
        let split: Vec<Vec<&str>> =
            paths.iter().map(|p| p.split('/').filter(|c| !c.is_empty() && *c != ".").collect()).collect();
        let mut common: &[&str] = &split[0];
        for s in &split[1..] {
            let n = common.iter().zip(s.iter()).take_while(|(a, b)| a == b).count();
            common = &common[..n];
        }
        let mut out = String::from(if abs { "/" } else { "" });
        out.push_str(&common.join("/"));
        Ok(out)
    }
}

/// `ntpath` (Windows `os.path`).
pub mod ntpath {
    use super::*;

    fn is_sep(c: u8) -> bool {
        c == b'\\' || c == b'/'
    }

    /// `ntpath.splitroot(p)` -> (drive, root, tail).
    ///
    /// Drives: `C:`, `\\server\share`, `\\?\UNC\server\share`, `\\?\C:`,
    /// `\\.\device`. `/` counts as `\` but is kept in the output.
    pub fn splitroot(p: &str) -> (&str, &str, &str) {
        let b = p.as_bytes();
        let at = |i: usize| b.get(i).map(|&c| if c == b'/' { b'\\' } else { c });
        if at(0) == Some(b'\\') {
            if at(1) == Some(b'\\') {
                let unc = b.len() >= 8 && (0..8).all(|i| at(i).unwrap().to_ascii_uppercase() == b"\\\\?\\UNC\\"[i]);
                let start = if unc { 8 } else { 2 };
                let find = |from: usize| (from..b.len()).find(|&i| is_sep(b[i]));
                let Some(i1) = find(start) else { return (p, "", "") };
                let Some(i2) = find(i1 + 1) else { return (p, "", "") };
                (&p[..i2], &p[i2..i2 + 1], &p[i2 + 1..])
            } else {
                ("", &p[..1], &p[1..])
            }
        } else if at(1) == Some(b':') {
            // p[:2] in Python is two code points; the drive letter may be any
            // character, so split after the first character and the colon.
            let c0 = p.chars().next().unwrap().len_utf8();
            if c0 != 1 {
                return ("", "", p);
            }
            if at(2) == Some(b'\\') { (&p[..2], &p[2..3], &p[3..]) } else { (&p[..2], "", &p[2..]) }
        } else {
            // A non-ASCII first character followed by `:` is still a drive in
            // Python (p[1:2] is the second code point).
            let mut it = p.char_indices();
            if let (Some((_, _)), Some((i1, ':'))) = (it.next(), it.next()) {
                let rest = &p[i1 + 1..];
                return if rest.starts_with(['\\', '/']) {
                    (&p[..i1 + 1], &rest[..1], &rest[1..])
                } else {
                    (&p[..i1 + 1], "", rest)
                };
            }
            ("", "", p)
        }
    }

    /// `ntpath.splitdrive(p)` -> (drive, rest).
    pub fn splitdrive(p: &str) -> (&str, &str) {
        let (d, _, _) = splitroot(p);
        (d, &p[d.len()..])
    }

    /// `ntpath.join(path, *paths)`.
    ///
    /// A part with a root replaces everything except (if it has none) the
    /// drive; a part with a different drive (case-insensitive) replaces
    /// everything; `C:x` joined to `C:\base` stays under `C:\base`.
    pub fn join(path: &str, parts: &[&str]) -> String {
        let (d, r, t) = splitroot(path);
        let (mut rd, mut rr, mut rp) = (String::from(d), String::from(r), String::from(t));
        for p in parts {
            let (pd, pr, pp) = splitroot(p);
            if !pr.is_empty() {
                if !pd.is_empty() || rd.is_empty() {
                    rd = pd.to_string();
                }
                rr = pr.to_string();
                rp = pp.to_string();
                continue;
            } else if !pd.is_empty() && pd != rd {
                if pd.to_lowercase() != rd.to_lowercase() {
                    rd = pd.to_string();
                    rr = pr.to_string();
                    rp = pp.to_string();
                    continue;
                }
                rd = pd.to_string();
            }
            if !rp.is_empty() && !rp.ends_with(['\\', '/']) {
                rp.push('\\');
            }
            rp.push_str(pp);
        }
        if !rp.is_empty() && rr.is_empty() && !rd.is_empty() && !rd.ends_with([':', '\\', '/']) {
            return rd + "\\" + &rp;
        }
        rd + &rr + &rp
    }

    /// `ntpath.normpath(p)`: `/` becomes `\`, `.` and `..` are folded
    /// lexically after the drive and root.
    pub fn normpath(p: &str) -> String {
        let p = p.replace('/', "\\");
        let (drive, root, rest) = splitroot(&p);
        let mut prefix = String::from(drive);
        prefix.push_str(root);
        let mut comps: Vec<&str> = rest.split('\\').collect();
        let mut i = 0;
        while i < comps.len() {
            if comps[i].is_empty() || comps[i] == "." {
                comps.remove(i);
            } else if comps[i] == ".." {
                if i > 0 && comps[i - 1] != ".." {
                    comps.drain(i - 1..=i);
                    i -= 1;
                } else if i == 0 && !root.is_empty() {
                    comps.remove(i);
                } else {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        if prefix.is_empty() && comps.is_empty() {
            comps.push(".");
        }
        prefix + &comps.join("\\")
    }

    /// `ntpath.isabs(s)` (3.13: `\x` is not absolute, `C:\x` and `\\x` are).
    pub fn isabs(s: &str) -> bool {
        let head: Vec<char> = s.chars().take(3).map(|c| if c == '/' { '\\' } else { c }).collect();
        (head.len() >= 3 && head[1] == ':' && head[2] == '\\')
            || (head.len() >= 2 && head[0] == '\\' && head[1] == '\\')
    }

    const RESERVED_CHARS: &[char] = &['"', '*', ':', '<', '>', '?', '|', '/', '\\'];

    fn reserved_name(name: &str) -> bool {
        if name.ends_with(['.', ' ']) {
            return name != "." && name != "..";
        }
        if name.chars().any(|c| (c as u32) < 32 || RESERVED_CHARS.contains(&c)) {
            return true;
        }
        let stem = name.split('.').next().unwrap().trim_end_matches(' ').to_uppercase();
        matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
            || ((stem.starts_with("COM") || stem.starts_with("LPT"))
                && matches!(
                    &stem[3..],
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{b9}" | "\u{b2}" | "\u{b3}"
                ))
    }

    /// `ntpath.isreserved(path)` (3.13): any component is a device name,
    /// ends in `.` or space, or has a character Windows forbids.
    pub fn isreserved(path: &str) -> bool {
        let (_, _, tail) = splitroot(path);
        tail.replace('/', "\\").split('\\').rev().any(reserved_name)
    }
}

/// Which `pathlib` flavor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    /// `PurePosixPath`.
    Posix,
    /// `PureWindowsPath`.
    Windows,
}

/// A pure `pathlib` path: `PurePosixPath` or `PureWindowsPath`.
///
/// `pathlib` drops `.` segments and repeated separators but never folds
/// `..`, so `PurePosixPath('/srv/app') / '../x'` is `/srv/app/../x` and
/// `is_relative_to('/srv/app')` is true.
#[derive(Clone, Debug)]
pub struct PurePath {
    flavor: Flavor,
    raw: Vec<String>,
}

impl PurePath {
    /// `PurePosixPath(s)`.
    pub fn posix(s: &str) -> PurePath {
        PurePath { flavor: Flavor::Posix, raw: alloc::vec![s.to_string()] }
    }

    /// `PureWindowsPath(s)`.
    pub fn windows(s: &str) -> PurePath {
        PurePath { flavor: Flavor::Windows, raw: alloc::vec![s.to_string()] }
    }

    /// `self / part`.
    pub fn join(&self, part: &str) -> PurePath {
        let mut raw = self.raw.clone();
        raw.push(part.to_string());
        PurePath { flavor: self.flavor, raw }
    }

    fn raw_path(&self) -> String {
        let rest: Vec<&str> = self.raw[1..].iter().map(String::as_str).collect();
        match self.flavor {
            Flavor::Posix => posixpath::join(&self.raw[0], &rest),
            Flavor::Windows => ntpath::join(&self.raw[0], &rest),
        }
    }

    fn sep(&self) -> char {
        match self.flavor {
            Flavor::Posix => '/',
            Flavor::Windows => '\\',
        }
    }

    /// (drive, root, tail) as `_parse_path` computes them.
    fn parsed(&self) -> (String, String, Vec<String>) {
        let mut path = self.raw_path();
        if path.is_empty() {
            return (String::new(), String::new(), Vec::new());
        }
        let sep = self.sep();
        if self.flavor == Flavor::Windows {
            path = path.replace('/', "\\");
        }
        let (drv, root, rel) = match self.flavor {
            Flavor::Posix => posixpath::splitroot(&path),
            Flavor::Windows => ntpath::splitroot(&path),
        };
        let mut root = root.to_string();
        if root.is_empty() && drv.starts_with(sep) && !drv.ends_with(sep) {
            let parts: Vec<&str> = drv.split(sep).collect();
            // `drv_parts[2] not in '?.'` is a substring test: '', '?', '.'
            // and '?.' are all "in" '?.'.
            if (parts.len() == 4 && !"?.".contains(parts[2])) || parts.len() == 6 {
                root = sep.to_string();
            }
        }
        let tail = rel.split(sep).filter(|x| !x.is_empty() && *x != ".").map(ToString::to_string).collect();
        (drv.to_string(), root, tail)
    }

    fn format(&self, drv: &str, root: &str, tail: &[String]) -> String {
        let sep = self.sep();
        let mut s = String::new();
        if !drv.is_empty() || !root.is_empty() {
            s.push_str(drv);
            s.push_str(root);
        } else if self.flavor == Flavor::Windows && tail.first().is_some_and(|t| !ntpath::splitdrive(t).0.is_empty()) {
            s.push('.');
            s.push(sep);
        }
        for (i, t) in tail.iter().enumerate() {
            if i > 0 {
                s.push(sep);
            }
            s.push_str(t);
        }
        if s.is_empty() { ".".to_string() } else { s }
    }

    fn normcase(&self, s: String) -> String {
        match self.flavor {
            Flavor::Posix => s,
            Flavor::Windows => s.to_lowercase(),
        }
    }

    /// `PurePath.is_relative_to(other)`: `other` equals the path or one of
    /// its lexical parents (`..` segments are not folded first).
    pub fn is_relative_to(&self, other: &str) -> bool {
        let other = PurePath { flavor: self.flavor, raw: alloc::vec![other.to_string()] };
        let want = self.normcase(other.to_string());
        let (drv, root, tail) = self.parsed();
        (0..=tail.len()).rev().any(|k| self.normcase(self.format(&drv, &root, &tail[..k])) == want)
    }
}

impl core::fmt::Display for PurePath {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let (drv, root, tail) = self.parsed();
        f.write_str(&self.format(&drv, &root, &tail))
    }
}

/// `urllib.parse.unquote(s)`: `%XX` sequences decoded as UTF-8 with
/// U+FFFD for invalid bytes; malformed escapes stay as they are.
pub fn unquote(s: &str) -> String {
    crate::decode::lenient(s)
}
