//! Where the operating system ends up when a program opens a path string,
//! and whether that is inside the base directory.
//!
//! Both models are lexical: symbolic links, junctions and mount points are
//! not followed (a check that passes here can still be escaped through a
//! symlink inside the base; see the README).
//!
//! - POSIX: a relative path is taken from the current directory, `.` and
//!   empty elements vanish, `..` drops one element and stops at `/`.
//! - Windows: the Win32 path normalization (`GetFullPathNameW`) as
//!   Microsoft documents it in "File path formats on Windows systems"
//!   (<https://learn.microsoft.com/en-us/dotnet/standard/io/file-path-formats>):
//!   drive-absolute `C:\x`, drive-relative `C:x` (from that drive's current
//!   directory), rooted `\x` (current drive), UNC `\\server\share\x`
//!   (`..` stops at the share), DOS device paths `\\.\x` (normalized, `..`
//!   stops at `\\.\`), and `\\?\` / `\??\` paths, which are passed on
//!   unnormalized. This model is not checked against Windows itself (no
//!   Windows host here); the language APIs above it are oracle-checked.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Which operating system opens the path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Os {
    /// Linux, macOS, BSD: `/` only.
    Posix,
    /// Windows (Win32 path rules).
    Windows,
}

impl Os {
    /// `posix` or `windows`.
    pub fn name(self) -> &'static str {
        match self {
            Os::Posix => "posix",
            Os::Windows => "windows",
        }
    }
}

/// Where an opened path lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Landing {
    /// A POSIX absolute path, as its elements.
    Posix(Vec<String>),
    /// A Windows drive (upper-case letter) and elements.
    Drive(char, Vec<String>),
    /// A UNC share: server, share, elements. Opening it contacts the server.
    Unc(String, String, Vec<String>),
    /// The DOS device namespace (`\\.\PIPE\x`, `\\?\GLOBALROOT\...`), or a
    /// legacy device name such as `NUL` (Windows 10 and earlier).
    Device(String),
    /// Windows passes it on unnormalized and the file system rejects it
    /// (a `\\?\` path with `.` or `..` elements, or a `.`/`..` name left
    /// by Win32 trimming).
    Invalid(&'static str),
}

impl core::fmt::Display for Landing {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Landing::Posix(c) => write!(f, "/{}", c.join("/")),
            Landing::Drive(d, c) => write!(f, "{d}:\\{}", c.join("\\")),
            Landing::Unc(s, h, c) if c.is_empty() => write!(f, "\\\\{s}\\{h}"),
            Landing::Unc(s, h, c) => write!(f, "\\\\{s}\\{h}\\{}", c.join("\\")),
            Landing::Device(d) => f.write_str(d),
            Landing::Invalid(why) => write!(f, "(not openable: {why})"),
        }
    }
}

fn fold<'a>(root: &mut Vec<String>, parts: impl Iterator<Item = &'a str>) {
    for p in parts {
        match p {
            "" | "." => {}
            ".." => {
                root.pop();
            }
            name => root.push(name.to_string()),
        }
    }
}

/// POSIX: where `path` lands when the current directory is `cwd`
/// (an absolute path).
pub fn posix(cwd: &str, path: &str) -> Landing {
    let mut comps = Vec::new();
    if !path.starts_with('/') {
        fold(&mut comps, cwd.split('/'));
    }
    fold(&mut comps, path.split('/'));
    Landing::Posix(comps)
}

fn drive_letter(s: &str) -> Option<char> {
    let b = s.as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':').then(|| b[0].to_ascii_uppercase() as char)
}

/// Win32 trimming of the elements of a normalized path, as documented: an
/// inner element ending in a period loses that period (`a.\b` is `a\b`;
/// an element of only periods such as `...` is a valid name and stays), and
/// the last element loses all trailing periods and spaces (`b. .` is `b`).
/// Trimming aliases names (`run.bat.` is `run.bat`) but never moves a path
/// to another directory.
fn trim(mut comps: Vec<String>, ends_with_sep: bool) -> Vec<String> {
    let n = comps.len();
    for (i, c) in comps.iter_mut().enumerate() {
        if i + 1 < n || ends_with_sep {
            if c.ends_with('.') && !c.bytes().all(|b| b == b'.') {
                c.pop();
            }
        } else {
            let t = c.trim_end_matches(['.', ' ']).len();
            c.truncate(t);
        }
    }
    if comps.last().is_some_and(String::is_empty) {
        comps.pop();
    }
    comps
}

const DEVICES: [&str; 8] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM", "LPT"];

/// A legacy DOS device name (`NUL`, `com1.txt`, `LPT3 `): opens the device
/// on Windows 10 and earlier when it is the last element.
pub fn is_device_name(name: &str) -> bool {
    let stem = name.split(['.', ':']).next().unwrap_or("").trim_end_matches(' ').to_uppercase();
    DEVICES[..6].contains(&stem.as_str())
        || (DEVICES[6..].iter().any(|d| stem.starts_with(d))
            && matches!(
                &stem[3..],
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{b9}" | "\u{b2}" | "\u{b3}"
            ))
}

/// Windows: where `path` lands when the current directory is `cwd` (a
/// drive-absolute path such as `C:\cwd`). Other drives' current
/// directories are their roots.
pub fn windows(cwd: &str, path: &str) -> Landing {
    // Verbatim paths: no normalization, `/` is not a separator.
    if let Some(rest) = path.strip_prefix("\\\\?\\").or_else(|| path.strip_prefix("\\??\\")) {
        let parts: Vec<&str> = rest.split('\\').collect();
        let body = |from: usize| -> Result<Vec<String>, &'static str> {
            let mut v: Vec<&str> = parts[from..].to_vec();
            if v.last() == Some(&"") {
                v.pop();
            }
            if v.iter().any(|c| c.is_empty() || *c == "." || *c == "..") {
                return Err("`\\\\?\\` path with `.`, `..` or empty elements (not normalized)");
            }
            Ok(v.into_iter().map(String::from).collect())
        };
        if parts[0].is_empty() {
            return Landing::Invalid("`\\\\?\\` path without a device name");
        }
        if let Some(d) = drive_letter(parts[0]).filter(|_| parts[0].len() == 2) {
            return match body(1) {
                Ok(c) => Landing::Drive(d, c),
                Err(e) => Landing::Invalid(e),
            };
        }
        if parts[0].eq_ignore_ascii_case("UNC") && parts.len() >= 3 && !parts[1].is_empty() {
            return match body(3) {
                Ok(c) => Landing::Unc(parts[1].to_string(), parts[2].to_string(), c),
                Err(e) => Landing::Invalid(e),
            };
        }
        return Landing::Device(path.to_string());
    }
    let p = path.replace('/', "\\");
    let ends_with_sep = p.ends_with('\\');
    if let Some(rest) =
        p.strip_prefix("\\\\").filter(|r| r.starts_with(['.', '?']) && (r.len() == 1 || r.as_bytes()[1] == b'\\'))
    {
        // DOS device path (`\\.\`, or `//?/` which is not the exact `\\?\`).
        let mut comps = Vec::new();
        fold(&mut comps, rest.get(2..).unwrap_or("").split('\\'));
        let comps = trim(comps, ends_with_sep);
        match comps.first() {
            None => Landing::Invalid("device path without a device name"),
            Some(d) if d.len() == 2 && drive_letter(d).is_some() => {
                Landing::Drive(drive_letter(d).unwrap(), comps[1..].to_vec())
            }
            Some(u) if u.eq_ignore_ascii_case("UNC") && comps.len() >= 3 => {
                Landing::Unc(comps[1].clone(), comps[2].clone(), comps[3..].to_vec())
            }
            _ => Landing::Device(format!("\\\\.\\{}", comps.join("\\"))),
        }
    } else if let Some(rest) = p.strip_prefix("\\\\") {
        // UNC: \\server\share, `..` stops at the share.
        let mut it = rest.splitn(3, '\\');
        let server = it.next().unwrap_or("").to_string();
        let share = it.next().unwrap_or("").to_string();
        let mut comps = Vec::new();
        fold(&mut comps, it.next().unwrap_or("").split('\\'));
        if server.is_empty() || share.is_empty() {
            Landing::Invalid("UNC path without a server or share name")
        } else {
            Landing::Unc(server, share, trim(comps, ends_with_sep))
        }
    } else {
        let cwd_drive = drive_letter(cwd).expect("cwd is a drive path");
        let (drive, mut comps, rest) = if let Some(d) = drive_letter(&p) {
            if p.as_bytes().get(2) == Some(&b'\\') {
                (d, Vec::new(), &p[3..])
            } else if d == cwd_drive {
                let mut c = Vec::new();
                fold(&mut c, cwd[2..].split(['\\', '/']));
                (d, c, &p[2..])
            } else {
                (d, Vec::new(), &p[2..])
            }
        } else if p.chars().nth(1) == Some(':') {
            return Landing::Invalid("drive designator that is not a letter");
        } else if let Some(rest) = p.strip_prefix('\\') {
            (cwd_drive, Vec::new(), rest)
        } else {
            let mut c = Vec::new();
            fold(&mut c, cwd[2..].split(['\\', '/']));
            (cwd_drive, c, &p[..])
        };
        fold(&mut comps, rest.split('\\'));
        match trim(comps, ends_with_sep) {
            c if c.last().is_some_and(|n| is_device_name(n)) => {
                let name = c.last().unwrap();
                let stem = name.split(['.', ':']).next().unwrap_or(name).trim_end_matches(' ');
                Landing::Device(format!("\\\\.\\{stem}"))
            }
            c => Landing::Drive(drive, c),
        }
    }
}

/// Where `path` lands on `os` with current directory `cwd`.
pub fn land(os: Os, cwd: &str, path: &str) -> Landing {
    match os {
        Os::Posix => posix(cwd, path),
        Os::Windows => windows(cwd, path),
    }
}

fn same_name(os: Os, a: &str, b: &str) -> bool {
    match os {
        Os::Posix => a == b,
        // NTFS compares names case-insensitively (upcase table).
        Os::Windows => a == b || a.to_uppercase() == b.to_uppercase(),
    }
}

fn prefix(os: Os, base: &[String], path: &[String]) -> bool {
    base.len() <= path.len() && base.iter().zip(path).all(|(a, b)| same_name(os, a, b))
}

/// Whether `landing` is `base` or below it.
pub fn inside(base: &Landing, landing: &Landing) -> bool {
    match (base, landing) {
        (Landing::Posix(b), Landing::Posix(p)) => prefix(Os::Posix, b, p),
        (Landing::Drive(bd, b), Landing::Drive(pd, p)) => bd == pd && prefix(Os::Windows, b, p),
        (Landing::Unc(bs, bh, b), Landing::Unc(ps, ph, p)) => {
            same_name(Os::Windows, bs, ps) && same_name(Os::Windows, bh, ph) && prefix(Os::Windows, b, p)
        }
        _ => false,
    }
}
