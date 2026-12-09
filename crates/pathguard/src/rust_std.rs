//! Rust `std::path` on Unix targets.
//!
//! `Path::join` replaces the base when the argument is absolute and never
//! folds `..`; `starts_with` compares components, and `components()` drops
//! `.` (except a leading one) but keeps `..`. So
//! `Path::new("/srv/app").join("../x").starts_with("/srv/app")` is true.

use alloc::string::String;
use alloc::vec::Vec;

/// A `std::path::Component` on Unix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Component {
    /// `/` at the start.
    RootDir,
    /// A leading `.`.
    CurDir,
    /// `..`.
    ParentDir,
    /// Any other name.
    Normal(String),
}

/// `path.components()`.
pub fn components(path: &str) -> Vec<Component> {
    let mut out = Vec::new();
    let rooted = path.starts_with('/');
    if rooted {
        out.push(Component::RootDir);
    }
    let include_cur_dir = !rooted && (path == "." || path.starts_with("./"));
    if include_cur_dir {
        out.push(Component::CurDir);
    }
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => out.push(Component::ParentDir),
            name => out.push(Component::Normal(String::from(name))),
        }
    }
    out
}

/// `Path::new(base).join(p)`: `p` absolute replaces `base`; otherwise a `/`
/// is inserted unless `base` is empty or already ends with one.
pub fn join(base: &str, p: &str) -> String {
    if p.starts_with('/') {
        return String::from(p);
    }
    let mut out = String::from(base);
    if !base.is_empty() && !base.ends_with('/') {
        out.push('/');
    }
    out.push_str(p);
    out
}

/// `Path::new(path).starts_with(base)`: component-wise prefix.
pub fn starts_with(path: &str, base: &str) -> bool {
    let a = components(path);
    let b = components(base);
    b.len() <= a.len() && a[..b.len()] == b[..]
}
