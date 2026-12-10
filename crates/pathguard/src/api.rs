//! What each language's path API returns for one input joined to the base,
//! and where the OS opens the result.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::golang::{self, Goos};
use crate::java::UnixPath;
use crate::land::{self, Landing, Os};
use crate::python::{PurePath, ntpath, posixpath};
use crate::{node, rust_std};

/// One API call on (base, input).
#[derive(Clone, Debug)]
pub struct Row {
    /// OS whose rules the call uses.
    pub os: Os,
    /// Language or runtime.
    pub lang: &'static str,
    /// The call, with `base` and `p` as arguments.
    pub call: &'static str,
    /// What it returns (`!Name` for an exception).
    pub result: String,
    /// Where the OS opens the result, when the result is a path.
    pub landing: Option<Landing>,
    /// Whether that is inside the base.
    pub inside: Option<bool>,
}

fn row(os: Os, cwd: &str, base: &str, lang: &'static str, call: &'static str, result: Result<String, String>) -> Row {
    match result {
        Ok(r) => {
            let l = land::land(os, cwd, &r);
            let inside = land::inside(&land::land(os, cwd, base), &l);
            Row { os, lang, call, result: r, landing: Some(l), inside: Some(inside) }
        }
        Err(e) => Row { os, lang, call, result: e, landing: None, inside: None },
    }
}

fn fact(os: Os, lang: &'static str, call: &'static str, v: &str) -> Row {
    Row { os, lang, call, result: v.to_string(), landing: None, inside: None }
}

fn tf(v: bool) -> &'static str {
    if v { "true" } else { "false" }
}

/// The POSIX rows for `base` (absolute) and `p`, current directory `cwd`.
pub fn posix(base: &str, cwd: &str, p: &str) -> Vec<Row> {
    let os = Os::Posix;
    let r = |lang, call, v: String| row(os, cwd, base, lang, call, Ok(v));
    let jb = UnixPath::of(base);
    let java = |f: fn(UnixPath) -> String| -> Result<String, String> {
        match &jb {
            Ok(b) => b.resolve(p).map(f).map_err(|_| "!InvalidPathException".to_string()),
            Err(_) => Err("!InvalidPathException".to_string()),
        }
    };
    let mut v = alloc::vec![
        r("Python", "os.path.join(base, p)", posixpath::join(base, &[p])),
        r("Python", "os.path.normpath(os.path.join(base, p))", posixpath::normpath(&posixpath::join(base, &[p]))),
        r("Python", "PurePosixPath(base) / p", PurePath::posix(base).join(p).to_string()),
        r("Node.js", "path.join(base, p)", node::posix::join(&[base, p])),
        r("Node.js", "path.resolve(base, p)", node::posix::resolve(cwd, &[base, p])),
        r("Go", "filepath.Join(base, p)", golang::join(Goos::Unix, &[base, p])),
        row(os, cwd, base, "Java", "base.resolve(p)", java(|x| x.to_string())),
        row(os, cwd, base, "Java", "base.resolve(p).normalize()", java(|x| x.normalize().to_string())),
        r("Rust", "base.join(p)", rust_std::join(base, p)),
    ];
    v.push(fact(os, "Go", "filepath.IsLocal(p)", tf(golang::is_local(Goos::Unix, p) == Some(true))));
    v
}

/// The Windows rows for `base` (a drive path) and `p`, current directory `cwd`.
pub fn windows(base: &str, cwd: &str, p: &str) -> Vec<Row> {
    let os = Os::Windows;
    let r = |lang, call, v: String| row(os, cwd, base, lang, call, Ok(v));
    let mut v = alloc::vec![
        r("Python", "ntpath.join(base, p)", ntpath::join(base, &[p])),
        r("Python", "ntpath.normpath(ntpath.join(base, p))", ntpath::normpath(&ntpath::join(base, &[p]))),
        r("Python", "PureWindowsPath(base) / p", PurePath::windows(base).join(p).to_string()),
        r("Node.js", "path.win32.join(base, p)", node::win32::join(&[base, p])),
        r("Node.js", "path.win32.resolve(base, p)", node::win32::resolve(cwd, &[base, p])),
        r("Go", "filepath.Join(base, p)", golang::join(Goos::Windows, &[base, p])),
    ];
    let local = match golang::is_local(Goos::Windows, p) {
        Some(b) => tf(b),
        None => "depends on the Windows version",
    };
    v.push(fact(os, "Go", "filepath.IsLocal(p)", local));
    v.push(fact(os, "Python", "ntpath.isreserved(p)", tf(!p.is_empty() && ntpath::isreserved(p))));
    v
}
