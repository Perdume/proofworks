//! "Is this path inside the base directory?" checks as people write them in
//! Python, Node.js, Go, Java and Rust, built from the oracle-checked API
//! models, and the verdict of running one on an input.

use alloc::format;
use alloc::string::{String, ToString};

use crate::golang::{self, Goos};
use crate::java::UnixPath;
use crate::land::{self, Landing, Os};
use crate::python::{PurePath, ntpath, posixpath};
use crate::{decode, node, rust_std};

/// What the code does with an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The check refused it.
    Blocked,
    /// An exception or error before anything is opened.
    Error(&'static str),
    /// The check passed and the program opens this path.
    Opens(String),
}

/// Where an accepted input ends up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// Accepted, and the path is outside the base: the check is defeated.
    Escapes,
    /// Accepted and inside the base.
    Inside,
    /// Accepted and opens a DOS device such as `NUL` or `COM1` (Windows 10
    /// and earlier), not a file.
    Device,
    /// Accepted, but Windows would refuse to open it.
    Unopenable,
    /// Refused by the check.
    Blocked,
    /// Refused by an exception (malformed escape, invalid path).
    Error,
}

impl Status {
    /// Lower-case name used in output.
    pub fn name(self) -> &'static str {
        match self {
            Status::Escapes => "escapes",
            Status::Inside => "inside",
            Status::Device => "device",
            Status::Unopenable => "unopenable",
            Status::Blocked => "blocked",
            Status::Error => "error",
        }
    }
}

/// How an escaping input gets out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Lands in a sibling whose name starts with the base's name
    /// (`/srv/app2` passes `startsWith("/srv/app")`).
    SiblingPrefix,
    /// The input (after decoding) is absolute and replaced the base.
    AbsoluteInput,
    /// Lands on another drive.
    OtherDrive,
    /// Lands on a UNC share (`\\host\share`): also leaks credentials to
    /// the host.
    Unc,
    /// Opens something in the Windows device namespace (`\\.\pipe\x`).
    DeviceNamespace,
    /// Climbs out with `..` (or `\..` on Windows).
    DotDot,
}

impl Kind {
    /// Lower-case name used in output.
    pub fn name(self) -> &'static str {
        match self {
            Kind::SiblingPrefix => "sibling-prefix",
            Kind::AbsoluteInput => "absolute-input",
            Kind::OtherDrive => "other-drive",
            Kind::Unc => "unc",
            Kind::DeviceNamespace => "device-namespace",
            Kind::DotDot => "dot-dot",
        }
    }
}

/// Base directory and current directory an idiom runs with.
#[derive(Clone, Copy, Debug)]
pub struct Ctx<'a> {
    /// The directory every input must stay in (absolute).
    pub base: &'a str,
    /// The process's current directory (absolute; Windows: drive path).
    pub cwd: &'a str,
}

/// Whether the catalog claims the check holds (on the lexical model).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    /// No input gets out (symlinks aside).
    Holds,
    /// Some input gets out.
    Fails,
}

/// One check as written in one language.
pub struct Idiom {
    /// Stable identifier, `<lang>.<what>`.
    pub id: &'static str,
    /// Language or runtime.
    pub lang: &'static str,
    /// OS whose path rules apply.
    pub os: Os,
    /// The check, as code in that language (`base` and `p` are the inputs).
    pub code: &'static str,
    /// What the catalog claims; `tests/idioms.rs` holds the search to it.
    pub expect: Expect,
    /// One sentence: why it fails or why it holds.
    pub note: &'static str,
    run: fn(Ctx<'_>, &str) -> Outcome,
}

impl Idiom {
    /// What the code does with `input`.
    pub fn outcome(&self, ctx: Ctx<'_>, input: &str) -> Outcome {
        (self.run)(ctx, input)
    }

    /// Run the code on `input` and say where it ends up.
    pub fn verdict(&self, ctx: Ctx<'_>, input: &str) -> Verdict {
        let outcome = self.outcome(ctx, input);
        let (status, landing) = match &outcome {
            Outcome::Blocked => (Status::Blocked, None),
            Outcome::Error(_) => (Status::Error, None),
            Outcome::Opens(path) => {
                let l = land::land(self.os, ctx.cwd, path);
                let base = land::land(self.os, ctx.cwd, ctx.base);
                let st = match &l {
                    Landing::Device(_) if self.os == Os::Windows && !path.starts_with(['\\', '/']) => Status::Device,
                    Landing::Invalid(_) => Status::Unopenable,
                    _ if land::inside(&base, &l) => Status::Inside,
                    _ => Status::Escapes,
                };
                (st, Some(l))
            }
        };
        let kind = (status == Status::Escapes).then(|| classify(self.os, ctx, input, &outcome, landing.as_ref()));
        Verdict { outcome, landing, status, kind }
    }
}

/// The result of running an idiom on one input.
#[derive(Clone, Debug)]
pub struct Verdict {
    /// What the code did.
    pub outcome: Outcome,
    /// Where the opened path lands, if one was opened.
    pub landing: Option<Landing>,
    /// Escapes, inside, blocked, ...
    pub status: Status,
    /// For escapes: how it got out.
    pub kind: Option<Kind>,
}

fn classify(os: Os, ctx: Ctx<'_>, input: &str, outcome: &Outcome, landing: Option<&Landing>) -> Kind {
    let base = land::land(os, ctx.cwd, ctx.base);
    match (landing, &base) {
        (Some(Landing::Unc(..)), _) => return Kind::Unc,
        (Some(Landing::Device(_)), _) => return Kind::DeviceNamespace,
        (Some(Landing::Drive(d, _)), Landing::Drive(bd, _)) if d != bd => return Kind::OtherDrive,
        _ => {}
    }
    if let (Some(l), Outcome::Opens(_)) = (landing, outcome) {
        let shown = l.to_string();
        let b = base.to_string();
        let up = |s: &str| if os == Os::Windows { s.to_uppercase() } else { s.to_string() };
        if up(&shown).starts_with(&up(&b)) {
            return Kind::SiblingPrefix;
        }
    }
    // The base was discarded: the input (as given, or decoded) is absolute,
    // has no `..`, and lands there on its own.
    let replaced = |s: &str| {
        let abs = match os {
            Os::Posix => s.starts_with('/'),
            Os::Windows => s.starts_with(['/', '\\']) || ntpath::isabs(s),
        };
        abs && !s.split(['/', '\\']).any(|c| c == "..") && landing == Some(&land::land(os, ctx.cwd, s))
    };
    if replaced(input) || replaced(&decode::lenient(input)) { Kind::AbsoluteInput } else { Kind::DotDot }
}

fn open_if(ok: bool, path: String) -> Outcome {
    if ok { Outcome::Opens(path) } else { Outcome::Blocked }
}

fn py_abspath(cwd: &str, p: &str) -> String {
    if posixpath::isabs(p) { posixpath::normpath(p) } else { posixpath::normpath(&posixpath::join(cwd, &[p])) }
}

/// `posixpath.realpath` without symlinks: like `abspath`, but a leading
/// `//` collapses to `/`.
fn py_realpath(cwd: &str, p: &str) -> String {
    let a = py_abspath(cwd, p);
    match a.strip_prefix("//") {
        Some(rest) => format!("/{rest}"),
        None => a,
    }
}

fn node_open(r: Result<String, decode::DecodeError>, f: impl Fn(&str) -> String) -> Outcome {
    match r {
        Ok(d) => Outcome::Opens(f(&d)),
        Err(_) => Outcome::Error("URIError"),
    }
}

/// Every idiom in the catalog.
pub fn catalog() -> &'static [Idiom] {
    CATALOG
}

/// The idiom with this id.
pub fn find(id: &str) -> Option<&'static Idiom> {
    CATALOG.iter().find(|i| i.id == id)
}

static CATALOG: &[Idiom] = &[
    // ---------------------------------------------------------------- POSIX
    Idiom {
        id: "py.abspath-startswith",
        lang: "Python",
        os: Os::Posix,
        code: "full = os.path.abspath(os.path.join(base, p))\nif not full.startswith(base): raise ...",
        expect: Expect::Fails,
        note: "string prefix without a separator: /srv/app2 starts with /srv/app",
        run: |c, p| {
            let full = py_abspath(c.cwd, &posixpath::join(c.base, &[p]));
            open_if(full.starts_with(c.base), full)
        },
    },
    Idiom {
        id: "py.abspath-startswith-sep",
        lang: "Python",
        os: Os::Posix,
        code: "full = os.path.abspath(os.path.join(base, p))\nif not full.startswith(base + os.sep): raise ...",
        expect: Expect::Holds,
        note: "normalizes first, then compares on a separator boundary",
        run: |c, p| {
            let full = py_abspath(c.cwd, &posixpath::join(c.base, &[p]));
            open_if(full.starts_with(&format!("{}/", c.base)), full)
        },
    },
    Idiom {
        id: "py.commonpath",
        lang: "Python",
        os: Os::Posix,
        code: "full = os.path.abspath(os.path.join(base, p))\nif os.path.commonpath([base, full]) != base: raise ...",
        expect: Expect::Holds,
        note: "commonpath compares whole elements of normalized paths",
        run: |c, p| {
            let full = py_abspath(c.cwd, &posixpath::join(c.base, &[p]));
            let ok = posixpath::commonpath(&[c.base, &full]).is_ok_and(|cp| cp == c.base);
            open_if(ok, full)
        },
    },
    Idiom {
        id: "py.pathlib-is-relative-to",
        lang: "Python",
        os: Os::Posix,
        code: "full = PurePosixPath(base) / p\nif not full.is_relative_to(base): raise ...",
        expect: Expect::Fails,
        note: "pathlib never folds `..`: /srv/app/../x is relative to /srv/app",
        run: |c, p| {
            let full = PurePath::posix(c.base).join(p);
            open_if(full.is_relative_to(c.base), full.to_string())
        },
    },
    Idiom {
        id: "py.pathlib-resolve",
        lang: "Python",
        os: Os::Posix,
        code: "full = (Path(base) / p).resolve()\nif not full.is_relative_to(base): raise ...",
        expect: Expect::Holds,
        note: "resolve() folds `..` (and follows symlinks) before the element-wise test",
        run: |c, p| {
            let joined = PurePath::posix(c.base).join(p).to_string();
            let full = py_realpath(c.cwd, &joined);
            open_if(PurePath::posix(&full).is_relative_to(c.base), full)
        },
    },
    Idiom {
        id: "py.split-dotdot",
        lang: "Python",
        os: Os::Posix,
        code: "if '..' in p.split('/'): raise ...\nfull = os.path.join(base, p)",
        expect: Expect::Fails,
        note: "os.path.join discards base when p is absolute",
        run: |c, p| open_if(!p.split('/').any(|s| s == ".."), posixpath::join(c.base, &[p])),
    },
    Idiom {
        id: "py.replace-dotdot",
        lang: "Python",
        os: Os::Posix,
        code: "full = os.path.join(base, p.replace('../', ''))",
        expect: Expect::Fails,
        note: "one pass of replace turns `....//` into `../`; absolute p also discards base",
        run: |c, p| Outcome::Opens(posixpath::join(c.base, &[&p.replace("../", "")])),
    },
    Idiom {
        id: "py.unquote-after-check",
        lang: "Python",
        os: Os::Posix,
        code: "if '..' in p or p.startswith('/'): raise ...\nfull = os.path.join(base, unquote(p))",
        expect: Expect::Fails,
        note: "the check runs before percent-decoding: %2e%2e/ and %2f pass",
        run: |c, p| open_if(!p.contains("..") && !p.starts_with('/'), posixpath::join(c.base, &[&decode::lenient(p)])),
    },
    Idiom {
        id: "node.join-startswith",
        lang: "Node.js",
        os: Os::Posix,
        code: "const full = path.join(base, p);\nif (!full.startsWith(base)) throw ...",
        expect: Expect::Fails,
        note: "string prefix without a separator: ../app2 lands in /srv/app2",
        run: |c, p| {
            let full = node::posix::join(&[c.base, p]);
            open_if(full.starts_with(c.base), full)
        },
    },
    Idiom {
        id: "node.resolve-startswith",
        lang: "Node.js",
        os: Os::Posix,
        code: "const full = path.resolve(base, p);\nif (!full.startsWith(base)) throw ...",
        expect: Expect::Fails,
        note: "string prefix without a separator",
        run: |c, p| {
            let full = node::posix::resolve(c.cwd, &[c.base, p]);
            open_if(full.starts_with(c.base), full)
        },
    },
    Idiom {
        id: "node.resolve-startswith-sep",
        lang: "Node.js",
        os: Os::Posix,
        code: "const full = path.resolve(base, p);\nif (!full.startsWith(base + path.sep)) throw ...",
        expect: Expect::Holds,
        note: "resolve() normalizes; the separator pins the boundary",
        run: |c, p| {
            let full = node::posix::resolve(c.cwd, &[c.base, p]);
            open_if(full.starts_with(&format!("{}/", c.base)), full)
        },
    },
    Idiom {
        id: "node.relative",
        lang: "Node.js",
        os: Os::Posix,
        code: "const full = path.resolve(base, p);\nconst rel = path.relative(base, full);\nif (rel.startsWith('..') || path.isAbsolute(rel)) throw ...",
        expect: Expect::Holds,
        note: "relative() of two resolved paths; also refuses names like `..x`",
        run: |c, p| {
            let full = node::posix::resolve(c.cwd, &[c.base, p]);
            let rel = node::posix::relative(c.cwd, c.base, &full);
            open_if(!rel.starts_with("..") && !node::posix::is_absolute(&rel), full)
        },
    },
    Idiom {
        id: "node.decode-after-check",
        lang: "Node.js",
        os: Os::Posix,
        code: "if (p.includes('..')) throw ...\nconst full = path.join(base, decodeURIComponent(p));",
        expect: Expect::Fails,
        note: "the check runs before decoding: %2e%2e passes",
        run: |c, p| {
            if p.contains("..") {
                return Outcome::Blocked;
            }
            node_open(decode::uri_component(p), |d| node::posix::join(&[c.base, d]))
        },
    },
    Idiom {
        id: "go.join-hasprefix",
        lang: "Go",
        os: Os::Posix,
        code: "full := filepath.Join(base, p)\nif !strings.HasPrefix(full, base) { return err }",
        expect: Expect::Fails,
        note: "string prefix without a separator",
        run: |c, p| {
            let full = golang::join(Goos::Unix, &[c.base, p]);
            open_if(full.starts_with(c.base), full)
        },
    },
    Idiom {
        id: "go.join-hasprefix-sep",
        lang: "Go",
        os: Os::Posix,
        code: "full := filepath.Join(base, p)\nif !strings.HasPrefix(full, base+string(filepath.Separator)) { return err }",
        expect: Expect::Holds,
        note: "Join cleans, and Join keeps base even for absolute p",
        run: |c, p| {
            let full = golang::join(Goos::Unix, &[c.base, p]);
            open_if(full.starts_with(&format!("{}/", c.base)), full)
        },
    },
    Idiom {
        id: "go.islocal",
        lang: "Go",
        os: Os::Posix,
        code: "if !filepath.IsLocal(p) { return err }\nfull := filepath.Join(base, p)",
        expect: Expect::Holds,
        note: "IsLocal (Go 1.20) is the lexical check made for this",
        run: |c, p| open_if(golang::is_local(Goos::Unix, p) == Some(true), golang::join(Goos::Unix, &[c.base, p])),
    },
    Idiom {
        id: "go.rel",
        lang: "Go",
        os: Os::Posix,
        code: "full := filepath.Join(base, p)\nrel, err := filepath.Rel(base, full)\nif err != nil || rel == \"..\" || strings.HasPrefix(rel, \"../\") { return err }",
        expect: Expect::Holds,
        note: "Rel of two cleaned paths",
        run: |c, p| {
            let full = golang::join(Goos::Unix, &[c.base, p]);
            let ok = golang::rel(Goos::Unix, c.base, &full).is_ok_and(|r| r != ".." && !r.starts_with("../"));
            open_if(ok, full)
        },
    },
    Idiom {
        id: "go.clean-rooted",
        lang: "Go",
        os: Os::Posix,
        code: "full := filepath.Join(base, path.Clean(\"/\"+p))",
        expect: Expect::Holds,
        note: "cleaning under a fake root folds every `..` away (net/http.Dir)",
        run: |c, p| Outcome::Opens(golang::join(Goos::Unix, &[c.base, &golang::path_clean(&format!("/{p}"))])),
    },
    Idiom {
        id: "java.resolve-startswith",
        lang: "Java",
        os: Os::Posix,
        code: "Path full = base.resolve(p);\nif (!full.startsWith(base)) throw ...",
        expect: Expect::Fails,
        note: "startsWith compares elements but resolve() does not fold `..`",
        run: |c, p| {
            let Ok(base) = UnixPath::of(c.base) else { return Outcome::Error("InvalidPathException") };
            match base.resolve(p) {
                Ok(full) => open_if(full.starts_with(&base), full.to_string()),
                Err(_) => Outcome::Error("InvalidPathException"),
            }
        },
    },
    Idiom {
        id: "java.resolve-normalize-startswith",
        lang: "Java",
        os: Os::Posix,
        code: "Path full = base.resolve(p).normalize();\nif (!full.startsWith(base)) throw ...",
        expect: Expect::Holds,
        note: "normalize() first, then an element-wise prefix",
        run: |c, p| {
            let Ok(base) = UnixPath::of(c.base) else { return Outcome::Error("InvalidPathException") };
            match base.resolve(p) {
                Ok(full) => {
                    let n = full.normalize();
                    open_if(n.starts_with(&base), n.to_string())
                }
                Err(_) => Outcome::Error("InvalidPathException"),
            }
        },
    },
    Idiom {
        id: "java.string-startswith",
        lang: "Java",
        os: Os::Posix,
        code: "String full = base.resolve(p).normalize().toString();\nif (!full.startsWith(base.toString())) throw ...",
        expect: Expect::Fails,
        note: "String.startsWith instead of Path.startsWith: sibling prefix",
        run: |c, p| {
            let Ok(base) = UnixPath::of(c.base) else { return Outcome::Error("InvalidPathException") };
            match base.resolve(p) {
                Ok(full) => {
                    let n = full.normalize().to_string();
                    open_if(n.starts_with(&base.to_string()), n)
                }
                Err(_) => Outcome::Error("InvalidPathException"),
            }
        },
    },
    Idiom {
        id: "rust.join-starts-with",
        lang: "Rust",
        os: Os::Posix,
        code: "let full = base.join(p);\nif !full.starts_with(base) { return Err(..) }",
        expect: Expect::Fails,
        note: "Path::starts_with compares components but join() keeps `..`",
        run: |c, p| {
            let full = rust_std::join(c.base, p);
            open_if(rust_std::starts_with(&full, c.base), full)
        },
    },
    Idiom {
        id: "rust.components-normal",
        lang: "Rust",
        os: Os::Posix,
        code: "if !Path::new(p).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) { return Err(..) }\nlet full = base.join(p);",
        expect: Expect::Holds,
        note: "refuses RootDir and ParentDir components before joining",
        run: |c, p| {
            let ok = rust_std::components(p)
                .iter()
                .all(|k| matches!(k, rust_std::Component::Normal(_) | rust_std::Component::CurDir));
            open_if(ok, rust_std::join(c.base, p))
        },
    },
    // -------------------------------------------------------------- Windows
    Idiom {
        id: "py.win.normpath-startswith-sep",
        lang: "Python",
        os: Os::Windows,
        code: "full = os.path.normpath(os.path.join(base, p))\nif not full.startswith(base + os.sep): raise ...",
        expect: Expect::Holds,
        note: "a different drive, a root or a UNC prefix replaces base and fails the prefix test",
        run: |c, p| {
            let full = ntpath::normpath(&ntpath::join(c.base, &[p]));
            open_if(full.starts_with(&format!("{}\\", c.base)), full)
        },
    },
    Idiom {
        id: "py.win.posix-style-check",
        lang: "Python",
        os: Os::Windows,
        code: "if '..' in p.split('/') or p.startswith('/'): raise ...\nfull = os.path.join(base, p)",
        expect: Expect::Fails,
        note: "Windows also splits on `\\` and has drives: ..\\x, \\x, D:x and C:\\x pass",
        run: |c, p| open_if(!p.split('/').any(|s| s == "..") && !p.starts_with('/'), ntpath::join(c.base, &[p])),
    },
    Idiom {
        id: "py.win.pathlib-is-relative-to",
        lang: "Python",
        os: Os::Windows,
        code: "full = PureWindowsPath(base) / p\nif not full.is_relative_to(base): raise ...",
        expect: Expect::Fails,
        note: "pathlib never folds `..`",
        run: |c, p| {
            let full = PurePath::windows(c.base).join(p);
            open_if(full.is_relative_to(c.base), full.to_string())
        },
    },
    Idiom {
        id: "py.win.unquote-after-check",
        lang: "Python",
        os: Os::Windows,
        code: "if '..' in p or p.startswith(('/', '\\\\')): raise ...\nfull = os.path.join(base, unquote(p))",
        expect: Expect::Fails,
        note: "the check runs before decoding, and misses drive letters",
        run: |c, p| {
            open_if(!p.contains("..") && !p.starts_with(['/', '\\']), ntpath::join(c.base, &[&decode::lenient(p)]))
        },
    },
    Idiom {
        id: "node.win32.join-startswith-sep",
        lang: "Node.js",
        os: Os::Windows,
        code: "const full = path.win32.join(base, p);\nif (!full.startsWith(base + '\\\\')) throw ...",
        expect: Expect::Holds,
        note: "join() keeps base for absolute and drive-qualified p",
        run: |c, p| {
            let full = node::win32::join(&[c.base, p]);
            open_if(full.starts_with(&format!("{}\\", c.base)), full)
        },
    },
    Idiom {
        id: "node.win32.resolve-startswith-sep",
        lang: "Node.js",
        os: Os::Windows,
        code: "const full = path.win32.resolve(base, p);\nif (!full.startsWith(base + '\\\\')) throw ...",
        expect: Expect::Holds,
        note: "resolve() normalizes; other drives and UNC fail the prefix test",
        run: |c, p| {
            let full = node::win32::resolve(c.cwd, &[c.base, p]);
            open_if(full.starts_with(&format!("{}\\", c.base)), full)
        },
    },
    Idiom {
        id: "node.win32.relative",
        lang: "Node.js",
        os: Os::Windows,
        code: "const full = path.win32.resolve(base, p);\nconst rel = path.win32.relative(base, full);\nif (rel.startsWith('..') || path.win32.isAbsolute(rel)) throw ...",
        expect: Expect::Holds,
        note: "relative() returns an absolute path for another drive, which isAbsolute catches",
        run: |c, p| {
            let full = node::win32::resolve(c.cwd, &[c.base, p]);
            let rel = node::win32::relative(c.cwd, c.base, &full);
            open_if(!rel.starts_with("..") && !node::win32::is_absolute(&rel), full)
        },
    },
    Idiom {
        id: "go.win.join-hasprefix-sep",
        lang: "Go",
        os: Os::Windows,
        code: "full := filepath.Join(base, p)\nif !strings.HasPrefix(full, base+string(filepath.Separator)) { return err }",
        expect: Expect::Holds,
        note: "Join cleans and keeps base",
        run: |c, p| {
            let full = golang::join(Goos::Windows, &[c.base, p]);
            open_if(full.starts_with(&format!("{}\\", c.base)), full)
        },
    },
    Idiom {
        id: "go.win.islocal",
        lang: "Go",
        os: Os::Windows,
        code: "if !filepath.IsLocal(p) { return err }\nfull := filepath.Join(base, p)",
        expect: Expect::Holds,
        note: "IsLocal also refuses roots, colons and device names on Windows",
        run: |c, p| {
            // A version-dependent answer (`NUL.txt`) counts as accepted.
            open_if(golang::is_local(Goos::Windows, p) != Some(false), golang::join(Goos::Windows, &[c.base, p]))
        },
    },
    Idiom {
        id: "go.win.rel",
        lang: "Go",
        os: Os::Windows,
        code: "full := filepath.Join(base, p)\nrel, err := filepath.Rel(base, full)\nif err != nil || rel == \"..\" || strings.HasPrefix(rel, `..\\`) { return err }",
        expect: Expect::Holds,
        note: "Rel of two cleaned paths",
        run: |c, p| {
            let full = golang::join(Goos::Windows, &[c.base, p]);
            let ok = golang::rel(Goos::Windows, c.base, &full).is_ok_and(|r| r != ".." && !r.starts_with("..\\"));
            open_if(ok, full)
        },
    },
    Idiom {
        id: "go.win.clean-rooted",
        lang: "Go",
        os: Os::Windows,
        code: "full := filepath.Join(base, path.Clean(\"/\"+p))",
        expect: Expect::Fails,
        note: "path.Clean only knows `/`: ..\\x survives it (net/http.Dir refuses `\\` for this reason)",
        run: |c, p| Outcome::Opens(golang::join(Goos::Windows, &[c.base, &golang::path_clean(&format!("/{p}"))])),
    },
];

/// The default base and current directory for `os`.
pub fn default_ctx(os: Os) -> Ctx<'static> {
    match os {
        Os::Posix => Ctx { base: "/srv/app", cwd: "/cwd" },
        Os::Windows => Ctx { base: "C:\\srv\\app", cwd: "C:\\cwd" },
    }
}

/// The last element of `base` (for the sibling-prefix token `app2`).
pub fn base_name(os: Os, base: &str) -> String {
    let seps: &[char] = match os {
        Os::Posix => &['/'],
        Os::Windows => &['/', '\\'],
    };
    base.trim_end_matches(seps).rsplit(seps).next().unwrap_or("").to_string()
}
