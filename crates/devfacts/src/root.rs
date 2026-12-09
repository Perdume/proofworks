//! The `root` argument of the tools that read the file system, and the rule
//! that keeps every path inside it.
//!
//! The root is the `root` argument when given, else `$CLAUDE_PROJECT_DIR`
//! (set by Claude Code for MCP servers), else the server's working
//! directory. A path argument is relative to the root, or absolute and
//! inside it. `..` components are refused outright, and so is a path whose
//! existing part runs through a symbolic link that leads out of the root.

use crate::val::get_str;
use mcpserve::Json;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

/// Description of the `root` property, for every input schema that has one.
pub const ROOT_DESCRIPTION: &str = "Project directory that paths are relative to. Default: $CLAUDE_PROJECT_DIR, else the server's working directory. Paths may not leave it.";

/// The most bytes read from any one file.
pub const MAX_FILE_BYTES: u64 = 4 << 20;

/// A canonical directory that confines the paths of one tool call.
#[derive(Clone, Debug)]
pub struct Root {
    /// The root, canonicalized (no symbolic links, absolute).
    pub dir: PathBuf,
    /// The root as the caller gave it (absolute), to accept absolute paths
    /// spelled through a symbolic link such as /tmp on macOS.
    given: PathBuf,
}

/// A path inside the root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelPath {
    /// `/`-separated, no leading or trailing slash, no `.` or `..`; empty for
    /// the root itself.
    pub rel: String,
    /// The caller wrote a trailing `/` (a directory, even if it does not exist).
    pub trailing_slash: bool,
}

fn default_root() -> PathBuf {
    match std::env::var_os("CLAUDE_PROJECT_DIR") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    }
}

impl Root {
    /// The root of a tool call: its `root` argument or the default.
    pub fn from_args(args: &Json) -> Result<Root, String> {
        let given = match get_str(args, "root") {
            Some(r) if !r.is_empty() => PathBuf::from(r),
            _ => default_root(),
        };
        Root::new(&given)
    }

    /// A root at `dir`, which must be an existing directory.
    pub fn new(dir: &Path) -> Result<Root, String> {
        let canon = std::fs::canonicalize(dir).map_err(|e| format!("root {}: {e}", dir.display()))?;
        if !canon.is_dir() {
            return Err(format!("root {} is not a directory", dir.display()));
        }
        let given = if dir.is_absolute() {
            dir.to_path_buf()
        } else {
            std::env::current_dir().map(|c| c.join(dir)).unwrap_or_else(|_| canon.clone())
        };
        Ok(Root { dir: canon, given })
    }

    /// Check a path argument and make it relative to the root.
    pub fn resolve(&self, path: &str) -> Result<RelPath, String> {
        if path.is_empty() {
            return Err("empty path".into());
        }
        if path.contains('\0') {
            return Err(format!("{path:?}: a path cannot contain a NUL byte"));
        }
        let p = Path::new(path);
        let inside: PathBuf = if p.is_absolute() {
            let stripped = p.strip_prefix(&self.dir).or_else(|_| p.strip_prefix(&self.given));
            match stripped {
                Ok(rest) => rest.to_path_buf(),
                Err(_) => {
                    return Err(format!(
                        "{path}: is outside the root {}; give a path relative to the root",
                        self.dir.display()
                    ));
                }
            }
        } else {
            p.to_path_buf()
        };
        let mut parts: Vec<String> = Vec::new();
        for c in inside.components() {
            match c {
                Component::Normal(s) => match s.to_str() {
                    Some(s) => parts.push(s.to_string()),
                    None => return Err(format!("{path:?}: not valid UTF-8")),
                },
                Component::CurDir => {}
                Component::ParentDir => {
                    return Err(format!("{path}: '..' is not allowed; paths must stay inside the root"));
                }
                Component::RootDir | Component::Prefix(_) => {
                    return Err(format!("{path}: give a path relative to the root"));
                }
            }
        }
        // A symbolic link on the way may lead out of the root.
        let mut at = self.dir.clone();
        for (i, part) in parts.iter().enumerate() {
            at.push(part);
            match std::fs::symlink_metadata(&at) {
                Ok(m) if m.file_type().is_symlink() => {
                    let last = i + 1 == parts.len();
                    let target = std::fs::canonicalize(&at);
                    let escapes = match &target {
                        Ok(t) => !t.starts_with(&self.dir),
                        // a dangling link: harmless as a final name, unusable as a directory
                        Err(_) => !last,
                    };
                    if escapes {
                        return Err(format!(
                            "{path}: {} is a symbolic link that leads out of the root",
                            parts[..=i].join("/")
                        ));
                    }
                }
                Ok(_) => {}
                Err(_) => break, // the rest does not exist
            }
        }
        Ok(RelPath {
            rel: parts.join("/"),
            trailing_slash: path.ends_with('/') || path.ends_with("/."),
        })
    }

    /// The absolute path of a resolved path.
    pub fn abs(&self, rel: &RelPath) -> PathBuf {
        if rel.rel.is_empty() { self.dir.clone() } else { self.dir.join(&rel.rel) }
    }

    /// `p` relative to the root when it is inside it, else `p` itself.
    pub fn display(&self, p: &Path) -> String {
        match p.strip_prefix(&self.dir) {
            Ok(rest) if rest.as_os_str().is_empty() => ".".into(),
            Ok(rest) => rest.to_string_lossy().replace('\\', "/"),
            Err(_) => p.to_string_lossy().into_owned(),
        }
    }
}

/// Read a whole file of at most [`MAX_FILE_BYTES`]. `Ok(None)` when it does
/// not exist or is not a regular file (a directory, or a symbolic link when
/// `follow` is false).
pub fn read_file(p: &Path, follow: bool) -> io::Result<Option<Vec<u8>>> {
    let meta = if follow { std::fs::metadata(p) } else { std::fs::symlink_metadata(p) };
    match meta {
        Ok(m) if m.is_file() => {
            if m.len() > MAX_FILE_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{} is larger than {} bytes", p.display(), MAX_FILE_BYTES),
                ));
            }
            let mut buf = Vec::new();
            std::fs::File::open(p)?.take(MAX_FILE_BYTES + 1).read_to_end(&mut buf)?;
            Ok(Some(buf))
        }
        Ok(_) => Ok(None),
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("devfacts-root-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub/inner")).unwrap();
        d
    }

    #[test]
    fn relative_and_absolute_paths_inside() {
        let d = tmp("inside");
        let r = Root::new(&d).unwrap();
        assert_eq!(r.resolve("sub/inner/x.txt").unwrap().rel, "sub/inner/x.txt");
        assert_eq!(r.resolve("./sub//inner/").unwrap(), RelPath { rel: "sub/inner".into(), trailing_slash: true });
        let abs = r.dir.join("sub/x");
        assert_eq!(r.resolve(abs.to_str().unwrap()).unwrap().rel, "sub/x");
        assert_eq!(r.resolve(".").unwrap().rel, "");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn escapes_are_refused() {
        let d = tmp("escape");
        let r = Root::new(&d).unwrap();
        assert!(r.resolve("../x").unwrap_err().contains("'..' is not allowed"));
        assert!(r.resolve("sub/../../x").unwrap_err().contains("'..' is not allowed"));
        assert!(r.resolve("sub/../x").is_err());
        assert!(r.resolve("/etc/passwd").unwrap_err().contains("outside the root"));
        assert!(r.resolve("").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", d.join("sub/out")).unwrap();
            std::os::unix::fs::symlink(d.join("sub/inner"), d.join("in")).unwrap();
            let e = r.resolve("sub/out/passwd").unwrap_err();
            assert!(e.contains("sub/out is a symbolic link that leads out of the root"), "{e}");
            // the link itself, as a final name, also leads out
            assert!(r.resolve("sub/out").is_err());
            // a link that stays inside is fine
            assert_eq!(r.resolve("in/y").unwrap().rel, "in/y");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
