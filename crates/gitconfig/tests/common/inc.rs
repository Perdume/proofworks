//! The include corpus: small directory trees (a repository, config files
//! that include each other, symbolic links, a home directory) and one
//! `git config -f TOP --includes --show-origin --list [-z]` per tree.
//!
//! Both git and gitconfig run against the same tree on disk, in the same
//! place, so `StdEnv` (file access, realpath, `$PWD`, repository discovery,
//! `HEAD`) is tested together with the resolver. Every path in the output
//! starts with the tree's root, which is replaced by `@@R` before hashing,
//! so the recorded digests do not depend on where the tree was built.
#![allow(dead_code)]

use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use gitconfig::include::{self, LoadErrorKind, Options, StdEnv};

use super::{Rng, fnv};

pub const ROOT: &[u8] = b"@@R";

/// The last component of every tree's root. Relative `gitdir:` patterns in
/// the recorded corpus start with it, because a bare relative pattern
/// (`**/?a?/**`) can match a component of the temporary directory above the
/// root, which would make the record depend on where it was made. Bare
/// relative patterns are still compared with git live (`inc-fresh`).
pub const ROOT_NAME: &str = "gcroot";

/// One tree and one command.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// Work tree directory (relative to the root) that gets a `.git`.
    /// Empty: no repository.
    pub repo: Vec<u8>,
    /// Contents of `.git/HEAD`.
    pub head: Vec<u8>,
    /// Extra loose refs inside `.git` (path, contents).
    pub refs: Vec<(Vec<u8>, Vec<u8>)>,
    /// Files (path relative to the root, contents; `@@R` is replaced).
    pub files: Vec<(Vec<u8>, Vec<u8>)>,
    /// Empty directories.
    pub dirs: Vec<Vec<u8>>,
    /// Symbolic links (path, target; `@@R` is replaced in the target).
    pub links: Vec<(Vec<u8>, Vec<u8>)>,
    /// Where git runs, relative to the root (may go through a link).
    pub cwd: Vec<u8>,
    /// `$PWD` and `$HOME` (`@@R` replaced), unset when `None`.
    pub pwd: Option<Vec<u8>>,
    pub home: Option<Vec<u8>>,
    /// The `-f` argument (`@@R` replaced).
    pub top: Vec<u8>,
    /// `-z`.
    pub nul: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncOutcome {
    pub status: i32,
    pub stdout: Vec<u8>,
    /// What git died of, classified: "", "bad N FILE", "depth", "remote-url",
    /// "invalid-path", "access", "unreadable", "crash".
    pub err: Vec<u8>,
}

impl IncOutcome {
    pub fn digest(&self, h: &mut u64) {
        fnv(h, &self.status.to_le_bytes());
        fnv(h, &(self.stdout.len() as u64).to_le_bytes());
        fnv(h, &self.stdout);
        fnv(h, &(self.err.len() as u64).to_le_bytes());
        fnv(h, &self.err);
    }
}

pub fn subst(s: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    if from.is_empty() {
        return s.to_vec();
    }
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

pub fn os(b: &[u8]) -> PathBuf {
    PathBuf::from(std::ffi::OsStr::from_bytes(b))
}

/// Build the scene under `root` (removed first). Returns the physical root.
pub fn materialize(scene: &Scene, root: &Path) -> Vec<u8> {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let r = root.as_os_str().as_bytes().to_vec();
    let at = |p: &[u8]| root.join(os(p));
    if !scene.repo.is_empty() {
        let g = at(&scene.repo).join(".git");
        std::fs::create_dir_all(g.join("objects")).unwrap();
        std::fs::create_dir_all(g.join("refs/heads")).unwrap();
        std::fs::write(g.join("HEAD"), &scene.head).unwrap();
        for (p, c) in &scene.refs {
            let f = g.join(os(p));
            if let Some(d) = f.parent() {
                std::fs::create_dir_all(d).unwrap();
            }
            std::fs::write(f, c).unwrap();
        }
    }
    for d in &scene.dirs {
        std::fs::create_dir_all(at(d)).unwrap();
    }
    for (p, c) in &scene.files {
        let f = at(p);
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(f, enroot(c, &r)).unwrap();
    }
    for (p, t) in &scene.links {
        let f = at(p);
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d).unwrap();
        }
        let _ = std::fs::remove_file(&f);
        std::os::unix::fs::symlink(os(&subst(t, ROOT, &r)), f).unwrap();
    }
    std::fs::create_dir_all(at(&scene.cwd)).unwrap();
    r
}

/// Put the root in: `@@R` is the root, `@@U` the root in upper case.
pub fn enroot(s: &[u8], root: &[u8]) -> Vec<u8> {
    subst(&subst(s, b"@@U", &root.to_ascii_uppercase()), ROOT, root)
}

/// Take the root out again (for hashing).
pub fn unroot(s: &[u8], root: &[u8]) -> Vec<u8> {
    subst(&subst(s, root, ROOT), &root.to_ascii_uppercase(), b"@@U")
}

pub fn classify_git(status: i32, stderr: &[u8]) -> Vec<u8> {
    let s = String::from_utf8_lossy(stderr);
    if status == 139 {
        return b"crash".to_vec();
    }
    if let Some(i) = s.find("fatal: bad config line ") {
        let rest = &s[i + 23..];
        let rest = rest.lines().next().unwrap_or("");
        let (n, file) = rest.split_once(" in file ").unwrap_or((rest, ""));
        return format!("bad {n} {file}").into_bytes();
    }
    for (needle, tag) in [
        ("fatal: exceeded maximum include depth", "depth"),
        ("fatal: remote URLs cannot be configured", "remote-url"),
        ("fatal: Invalid path", "invalid-path"),
        (
            "fatal: The empty string is not a valid path",
            "invalid-path",
        ),
        ("fatal: unable to access", "access"),
        ("fatal: unable to read config file", "unreadable"),
    ] {
        if s.contains(needle) {
            return tag.as_bytes().to_vec();
        }
    }
    if status != 0 {
        return format!("other {}", s.trim()).into_bytes();
    }
    Vec::new()
}

/// What gitconfig predicts for a materialized scene.
pub fn predict_inc(scene: &Scene, root: &[u8]) -> IncOutcome {
    let cwd = os(root).join(os(&scene.cwd));
    let pwd = scene.pwd.as_ref().map(|p| subst(p, ROOT, root));
    let home = scene.home.as_ref().map(|p| subst(p, ROOT, root));
    let mut env = StdEnv::new(&cwd)
        .unwrap()
        .with_pwd(pwd.as_deref())
        .with_home(home.as_deref())
        .discover_below(&[os(root)]);
    let top = subst(&scene.top, ROOT, root);
    // `git config --file` dies when the file is missing.
    if matches!(include::Env::fetch(&mut env, &top), include::Fetch::Missing) {
        return IncOutcome {
            status: 128,
            stdout: Vec::new(),
            err: b"unreadable".to_vec(),
        };
    }
    let loaded = include::load(&mut env, &[&top], Options::git(super::DIALECT, true));
    let stdout = unroot(&loaded.list(scene.nul, true), root);
    let (status, err) = match loaded.result() {
        Ok(()) => (0, Vec::new()),
        Err(e) => {
            let tag = match e.kind {
                _ if e.is_bad_config_line() => {
                    let mut t = format!("bad {} ", e.line).into_bytes();
                    t.extend_from_slice(&e.file);
                    t
                }
                LoadErrorKind::TooDeep => b"depth".to_vec(),
                LoadErrorKind::RemoteUrlInHasconfig => b"remote-url".to_vec(),
                LoadErrorKind::InvalidPath => b"invalid-path".to_vec(),
                LoadErrorKind::Inaccessible => b"access".to_vec(),
                LoadErrorKind::ValuelessRemoteUrl => b"crash".to_vec(),
                _ => b"unreadable".to_vec(),
            };
            (e.exit_code(), unroot(&tag, root))
        }
    };
    // A crashing git loses what is still in its stdio buffer (4 KiB on a
    // pipe).
    let stdout = if status == 139 {
        stdout[..stdout.len() / 4096 * 4096].to_vec()
    } else {
        stdout
    };
    IncOutcome {
        status,
        stdout,
        err,
    }
}

// ---------------------------------------------------------------- text

/// A quoted config value.
pub fn qv(v: &[u8]) -> Vec<u8> {
    let mut o = vec![b'"'];
    for &c in v {
        match c {
            b'"' | b'\\' => {
                o.push(b'\\');
                o.push(c);
            }
            b'\n' => o.extend_from_slice(b"\\n"),
            b'\t' => o.extend_from_slice(b"\\t"),
            _ => o.push(c),
        }
    }
    o.push(b'"');
    o
}

/// A subsection header for `[section "sub"]`.
pub fn hdr(section: &str, sub: &[u8]) -> Vec<u8> {
    let mut o = format!("[{section} \"").into_bytes();
    for &c in sub {
        if c == b'"' || c == b'\\' {
            o.push(b'\\');
        }
        o.push(c);
    }
    o.extend_from_slice(b"\"]\n");
    o
}

fn line(o: &mut Vec<u8>, s: &[u8]) {
    o.extend_from_slice(s);
    o.push(b'\n');
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

const BRANCH: &[u8] = b"ref: refs/heads/main\n";

fn base(top_rel: &[u8], top_text: Vec<u8>) -> Scene {
    Scene {
        repo: b"w".to_vec(),
        head: BRANCH.to_vec(),
        cwd: b"w".to_vec(),
        pwd: Some(b"@@R/w".to_vec()),
        home: Some(b"@@R/h".to_vec()),
        top: top_rel.to_vec(),
        files: vec![([b"w/", top_rel].concat(), top_text)],
        dirs: vec![b"h".to_vec()],
        ..Scene::default()
    }
}

// ---------------------------------------------------------------- curated

pub fn curated() -> Vec<Scene> {
    let mut v = Vec::new();
    let f = |p: &str, c: &str| (p.as_bytes().to_vec(), c.as_bytes().to_vec());
    let mut s;

    // Order, relative paths, nesting, origins.
    s = base(
        b"c",
        b"[a]\n\tx = 1\n[include]\n\tpath = sub/i\n[a]\n\ty = 2\n".to_vec(),
    );
    s.files
        .push(f("w/sub/i", "[b]\n\tz = 3\n[include]\n\tpath = ../j\n"));
    s.files.push(f("w/j", "[c]\n\tw\n"));
    v.push(s.clone());
    s.nul = true;
    v.push(s);

    // Missing files are skipped; directories, valueless and bad ~user stop.
    for p in [
        "nothere",
        "sub",
        "",
        "~nosuchuser-gc/x",
        "~",
        "~/",
        "~/hc",
        "%(prefix)/share/gc-none",
        "%(prefix)/@@R/w/i",
        "@@R/w/i",
        "./i",
        "sub/../i",
        "@@R/l/i",
        "dang",
        "fl",
    ] {
        let mut s = base(
            b"c",
            format!("[include]\n\tpath = {p}\n[z]\n\tend\n").into_bytes(),
        );
        s.dirs.push(b"w/sub".to_vec());
        s.files.push(f("w/i", "[got]\n\ti\n"));
        s.files.push(f("h/hc", "[got]\n\thome\n"));
        s.links.push((b"l".to_vec(), b"w".to_vec()));
        s.links.push((b"w/dang".to_vec(), b"nope".to_vec()));
        s.links.push((b"w/fl".to_vec(), b"i".to_vec()));
        v.push(s.clone());
        s.home = None;
        v.push(s);
    }
    v.push(base(b"c", b"[include]\n\tpath\n".to_vec()));
    v.push(base(
        b"c",
        b"[Include]\n\tPATH = c2\n[include \"x\"]\n\tpath = c2\n".to_vec(),
    ));
    // Cycles and depth.
    v.push(base(b"c", b"[include]\n\tpath = c\n".to_vec()));
    let mut s = base(b"c", b"[include]\n\tpath = d1\n".to_vec());
    for i in 1..12 {
        s.files.push((
            format!("w/d{i}").into_bytes(),
            format!("[d]\n\tn = {i}\n[include]\n\tpath = d{}\n", i + 1).into_bytes(),
        ));
    }
    v.push(s);
    // Syntax error in an included file.
    let mut s = base(
        b"c",
        b"[a]\n\tx\n[include]\n\tpath = bad\n[a]\n\ty\n".to_vec(),
    );
    s.files.push(f("w/bad", "[ok]\n\tv = 1\n[broken\n"));
    v.push(s);
    // Top given absolute, through a link, and with ./
    for top in ["@@R/w/c", "@@R/l/c", "./c", "../w/c"] {
        let mut s = base(b"c", b"[include]\n\tpath = i\n".to_vec());
        s.top = top.as_bytes().to_vec();
        s.files.push(f("w/i", "[got]\n\ti\n"));
        s.links.push((b"l".to_vec(), b"w".to_vec()));
        v.push(s);
    }
    // gitdir: real path vs $PWD path.
    for (pwd, cwd) in [
        (Some("@@R/l"), "l"),
        (Some("@@R/w"), "w"),
        (None, "l"),
        (Some("@@R/elsewhere"), "l"),
    ] {
        let mut s = base(
            b"c",
            b"[includeIf \"gitdir:@@R/l/\"]\n\tpath = i1\n\
              [includeIf \"gitdir:@@R/w/\"]\n\tpath = i2\n\
              [includeIf \"gitdir:w/\"]\n\tpath = i3\n\
              [includeIf \"gitdir:./\"]\n\tpath = i4\n\
              [includeIf \"gitdir/i:@@R/W/\"]\n\tpath = i5\n\
              [includeIf \"gitdir:@@R/W/\"]\n\tpath = i6\n\
              [includeIf \"gitdir:~/\"]\n\tpath = i7\n\
              [includeIf \"gitdir:@@R/w\"]\n\tpath = i8\n\
              [includeIf \"gitdir:@@R/w/.git\"]\n\tpath = i9\n"
                .to_vec(),
        );
        for i in 1..10 {
            s.files.push((
                format!("w/i{i}").into_bytes(),
                format!("[got]\n\ti{i}\n").into_bytes(),
            ));
        }
        s.links.push((b"l".to_vec(), b"w".to_vec()));
        s.cwd = cwd.as_bytes().to_vec();
        s.pwd = pwd.map(|p| p.as_bytes().to_vec());
        s.home = Some(b"@@R".to_vec());
        v.push(s);
    }
    // onbranch.
    for head in [
        "ref: refs/heads/main\n",
        "ref: refs/heads/feat/x\n",
        "ref:refs/heads/main  \n",
        "ref: refs/tags/main\n",
        "0123456789012345678901234567890123456789\n",
        "ref: refs/heads/a..b\n",
        "ref: main\n",
    ] {
        let mut s = base(
            b"c",
            b"[includeIf \"onbranch:main\"]\n\tpath = i1\n\
              [includeIf \"onbranch:feat/\"]\n\tpath = i2\n\
              [includeIf \"onbranch:*\"]\n\tpath = i3\n\
              [includeIf \"onbranch:**\"]\n\tpath = i4\n"
                .to_vec(),
        );
        s.head = head.as_bytes().to_vec();
        for i in 1..5 {
            s.files.push((
                format!("w/i{i}").into_bytes(),
                format!("[got]\n\ti{i}\n").into_bytes(),
            ));
        }
        v.push(s);
    }
    // hasconfig.
    for text in [
        "[includeIf \"hasconfig:remote.*.url:https://**\"]\n\tpath = i1\n[remote \"o\"]\n\turl = https://h/x\n",
        "[remote \"o\"]\n\turl = git@h:x\n[includeIf \"hasconfig:remote.*.url:git@*\"]\n\tpath = i1\n",
        "[remote \"o\"]\n\turl = x\n[includeIf \"hasconfig:remote.*.url:x\"]\n\tpath = i2\n",
        "[remote \"o\"]\n\turl\n[includeIf \"hasconfig:remote.*.url:x\"]\n\tpath = i1\n",
        "[remote]\n\turl = x\n[includeIf \"hasconfig:remote.*.url:x\"]\n\tpath = i1\n",
        "[remote \"\"]\n\turl = x\n[includeIf \"hasconfig:remote.*.url:x\"]\n\tpath = i1\n",
        "[Remote \"O\"]\n\tURL = x\n[includeIf \"hasconfig:remote.*.url:x\"]\n\tnotpath = i1\n",
        "[include]\n\tpath = i3\n[includeIf \"hasconfig:remote.*.url:y\"]\n\tpath = i1\n",
    ] {
        let mut s = base(b"c", text.as_bytes().to_vec());
        s.files.push(f("w/i1", "[got]\n\ti1\n"));
        s.files
            .push(f("w/i2", "[got]\n\ti2\n[include]\n\tpath = i3\n"));
        s.files.push(f("w/i3", "[remote \"p\"]\n\turl = y\n"));
        v.push(s);
    }
    // No repository at all.
    let mut s = base(
        b"c",
        b"[includeIf \"gitdir:**\"]\n\tpath = i\n[includeIf \"onbranch:**\"]\n\tpath = i\n"
            .to_vec(),
    );
    s.repo.clear();
    s.files.push(f("w/i", "[got]\n\ti\n"));
    v.push(s);
    v
}

// ---------------------------------------------------------------- random

fn pick_bytes(r: &mut Rng, xs: &[&str]) -> Vec<u8> {
    r.pick(xs).as_bytes().to_vec()
}

/// A random include target, as written in the including file.
fn target(r: &mut Rng) -> Vec<u8> {
    pick_bytes(
        r,
        &[
            "a",
            "a",
            "sub/b",
            "sub/b",
            "../x/d",
            "./a",
            "sub/../a",
            "c",
            "sub",
            "dirinc",
            "nothere",
            "la",
            "dang",
            "~/hc",
            "~",
            "~/",
            "~nosuchuser-gc/x",
            "%(prefix)/share/gc-none",
            "%(prefix)/@@R/x/e",
            "@@R/x/e",
            "@@R/l/a",
            "",
            "b",
            "../a",
            "../../x/d",
            "hc",
            "e",
            "sub/c2",
            "../w/sub/b",
            "@@R/w/sub/../a",
        ],
    )
}

fn plain_entry(r: &mut Rng, o: &mut Vec<u8>, tag: usize) {
    match r.below(4) {
        0 => line(o, format!("\tk{tag} = v{tag}").as_bytes()),
        1 => line(o, format!("\tk{tag}").as_bytes()),
        2 => line(o, format!("\tk{tag} = \"q {tag}\" ; c").as_bytes()),
        _ => line(o, format!("\tk{tag} = a\\\n b{tag}").as_bytes()),
    }
}

fn include_section(r: &mut Rng, o: &mut Vec<u8>) {
    let h = *r.pick(&[
        "[include]",
        "[include]",
        "[include]",
        "[Include]",
        "[INCLUDE]",
        "[include \"x\"]",
        "[include.x]",
        "[includeIf \"gitdir:**\"]",
        "[includeIf \"onbranch:main\"]",
        "[includeIf \"gitdir:@@R/w/\"]",
        "[includeIf \"unknown:x\"]",
        "[includeif]",
    ]);
    line(o, h.as_bytes());
    let n = 1 + r.below(2);
    for _ in 0..n {
        let key = *r.pick(&["path", "path", "path", "Path", "PATH", "paths"]);
        if r.chance(4) {
            line(o, format!("\t{key}").as_bytes());
        } else {
            let t = target(r);
            let mut l = format!("\t{key} = ").into_bytes();
            if r.chance(20) {
                l.extend_from_slice(&qv(&t));
            } else {
                l.extend_from_slice(&t);
            }
            line(o, &l);
        }
    }
}

/// A file of 1-5 sections, some of them includes.
fn graph_file(r: &mut Rng, tag: &mut usize) -> Vec<u8> {
    let mut o = Vec::new();
    for _ in 0..1 + r.below(5) {
        if r.chance(45) {
            include_section(r, &mut o);
        } else {
            line(&mut o, format!("[s{}]", r.below(3)).as_bytes());
            for _ in 0..1 + r.below(2) {
                *tag += 1;
                plain_entry(r, &mut o, *tag);
            }
        }
    }
    if r.chance(4) {
        line(
            &mut o,
            r.pick(&["[broken", "= x", "[s]\n\t1x = y", "[s]\n\tk = \"open"])
                .as_bytes(),
        );
    }
    o
}

/// Random include graphs over a fixed set of file names.
pub fn graph_scene(r: &mut Rng) -> Scene {
    let mut tag = 0;
    let mut s = base(b"c", graph_file(r, &mut tag));
    for name in [
        "w/a", "w/sub/b", "w/sub/c2", "x/d", "x/e", "h/hc", "w/b", "w/e",
    ] {
        if r.chance(80) {
            s.files
                .push((name.as_bytes().to_vec(), graph_file(r, &mut tag)));
        }
    }
    s.dirs.push(b"w/dirinc".to_vec());
    s.dirs.push(b"w/sub".to_vec());
    s.dirs.push(b"x".to_vec());
    s.links.push((b"l".to_vec(), b"w".to_vec()));
    s.links.push((b"w/la".to_vec(), b"a".to_vec()));
    s.links.push((b"w/dang".to_vec(), b"nowhere".to_vec()));
    s.links.push((b"hl".to_vec(), b"h".to_vec()));
    s.top = pick_bytes(r, &["c", "c", "c", "@@R/w/c", "./c", "@@R/l/c", "sub/../c"]);
    s.home = match r.below(6) {
        0 => None,
        1 => Some(b"@@R/hl".to_vec()),
        2 => Some(b"@@R/h/".to_vec()),
        _ => Some(b"@@R/h".to_vec()),
    };
    s.nul = r.chance(50);
    s
}

const NAME_ALPHA: &[u8] = b"aAbB-.[]*?\\ x";

fn rand_name(r: &mut Rng) -> Vec<u8> {
    loop {
        let n = 1 + r.below(4);
        let v: Vec<u8> = (0..n).map(|_| *r.pick(NAME_ALPHA)).collect();
        if v != b"." && v != b".." && v != b"h" && v != b"l" && v != b"cfg" && v != b"x" {
            return v;
        }
    }
}

/// A pattern derived from `name`: some bytes replaced by wildcards, case
/// flipped, escaped.
fn rand_pattern(r: &mut Rng, name: &[u8]) -> Vec<u8> {
    let mut o = Vec::new();
    for &c in name {
        match r.below(14) {
            0 => o.push(b'*'),
            1 => o.push(b'?'),
            2 => o.extend_from_slice(b"**"),
            3 => {
                o.push(b'[');
                o.push(c);
                o.push(b']');
            }
            4 => {
                o.push(b'\\');
                o.push(c);
            }
            5 => o.push(if c.is_ascii_lowercase() {
                c.to_ascii_uppercase()
            } else {
                c.to_ascii_lowercase()
            }),
            6 => {}
            7 => {
                o.push(c);
                o.push(*r.pick(NAME_ALPHA));
            }
            8 => o.extend_from_slice(b"[!a]"),
            9 => o.extend_from_slice(b"[a-z]"),
            _ => o.push(c),
        }
    }
    o
}

/// gitdir: and gitdir/i: conditions against repositories with odd names,
/// reached directly or through links, with $PWD and $HOME variations.
pub fn gitdir_scene(r: &mut Rng) -> Scene {
    gitdir_scene_with(r, format!("{ROOT_NAME}/").as_bytes())
}

/// [`gitdir_scene`] with bare relative patterns (`rel` empty): only for live
/// comparison with git.
pub fn gitdir_scene_with(r: &mut Rng, rel: &[u8]) -> Scene {
    let name = rand_name(r);
    let mut s = Scene {
        repo: name.clone(),
        head: BRANCH.to_vec(),
        ..Scene::default()
    };
    s.links.push((b"l".to_vec(), name.clone()));
    s.links.push((b"hl".to_vec(), b".".to_vec()));
    s.dirs.push(b"cfg".to_vec());
    s.links.push((b"lc".to_vec(), b"cfg".to_vec()));
    // Where the top config lives.
    let top_dir: Vec<u8> = match r.below(4) {
        0 | 1 => name.clone(),
        2 => b"cfg".to_vec(),
        _ => b"lc".to_vec(),
    };
    s.cwd = if r.chance(50) {
        name.clone()
    } else {
        b"l".to_vec()
    };
    s.pwd = match r.below(5) {
        0 => None,
        1 => Some(b"@@R/l".to_vec()),
        2 => Some(b"@@R/elsewhere".to_vec()),
        _ => Some(cat(&[b"@@R/", &s.cwd])),
    };
    s.home = match r.below(6) {
        0 => None,
        1 => Some(b"@@R/hl".to_vec()),
        2 => Some(b"@@R/missing/deeper".to_vec()),
        3 => Some(Vec::new()),
        _ => Some(b"@@R".to_vec()),
    };
    let real_top_dir = if top_dir == b"lc" {
        b"cfg".to_vec()
    } else {
        top_dir.clone()
    };
    let mut text = Vec::new();
    for k in 0..1 + r.below(4) {
        let pre = if r.chance(50) { "gitdir:" } else { "gitdir/i:" };
        let pat = rand_pattern(r, &name);
        let body: Vec<u8> = match r.below(12) {
            0 => cat(&[b"@@R/", &pat, b"/"]),
            1 => cat(&[b"@@R/", &pat, b"/.git"]),
            2 => cat(&[b"@@R/", &pat]),
            3 => cat(&[rel, &pat, b"/"]),
            4 => cat(&[rel, &pat]),
            5 => b"./".to_vec(),
            6 => cat(&[b"./", &pat, b"/"]),
            7 => cat(&[b"../", &pat, b"/"]),
            8 => cat(&[b"~/", &pat, b"/"]),
            9 => cat(&[b"@@R/l/"]),
            10 => cat(&[b"@@R/", &name, b"/"]),
            _ => cat(&[b"**/", rel, &pat, b"/**"]),
        };
        // The root in upper case: only gitdir/i: can match it.
        let body = if r.chance(15) {
            subst(&body, b"@@R", b"@@U")
        } else {
            body
        };
        text.extend_from_slice(&hdr("includeIf", &cat(&[pre.as_bytes(), &body])));
        text.extend_from_slice(format!("\tpath = i{k}\n").as_bytes());
        s.files.push((
            cat(&[&real_top_dir, format!("/i{k}").as_bytes()]),
            format!("[got]\n\ti{k}\n").into_bytes(),
        ));
    }
    s.files.push((cat(&[&real_top_dir, b"/c"]), text));
    s.top = if top_dir == name && s.cwd == name && r.chance(50) {
        b"c".to_vec()
    } else {
        cat(&[b"@@R/", &top_dir, b"/c"])
    };
    s.nul = true;
    s
}

/// Safe to create as a file under refs/heads/.
fn plain_path(b: &[u8]) -> bool {
    !b.is_empty()
        && b[0] != b'/'
        && b[b.len() - 1] != b'/'
        && b.split(|&c| c == b'/')
            .all(|c| !c.is_empty() && c != b"." && c != b"..")
}

const BRANCH_ALPHA: &[u8] = b"abAB/-._";

/// onbranch: conditions against HEAD forms and branch names.
pub fn branch_scene(r: &mut Rng) -> Scene {
    let branch: Vec<u8> = if r.chance(40) {
        pick_bytes(
            r,
            &[
                "main", "master", "feat/x", "feat/x/y", "Feat/X", "a.b", "x-y_z", "topic", "a/b/c",
            ],
        )
    } else {
        let n = 1 + r.below(6);
        (0..n).map(|_| *r.pick(BRANCH_ALPHA)).collect()
    };
    let mut s = base(b"c", Vec::new());
    s.head = match r.below(10) {
        0 => b"0123456789abcdef0123456789abcdef01234567\n".to_vec(),
        1 => cat(&[b"ref:refs/heads/", &branch, b" \n"]),
        2 => cat(&[b"ref: refs/tags/", &branch, b"\n"]),
        3 if plain_path(&branch) => {
            s.refs.push((
                cat(&[b"refs/heads/", &branch]),
                b"ref: refs/heads/chained/one\n".to_vec(),
            ));
            cat(&[b"ref: refs/heads/", &branch, b"\n"])
        }
        _ => cat(&[b"ref: refs/heads/", &branch, b"\n"]),
    };
    if r.chance(5) {
        s.repo.clear();
    }
    let mut text = Vec::new();
    for k in 0..1 + r.below(4) {
        let pat: Vec<u8> = match r.below(8) {
            0 => branch.clone(),
            1 => cat(&[&branch, b"/"]),
            2 => rand_pattern(r, &branch),
            3 => pick_bytes(
                r,
                &[
                    "*", "**", "*/*", "**/x", "feat/*", "feat/**", "[a-f]*", "?ain", "", "/",
                    "main/", "**/",
                ],
            ),
            4 => {
                let cut = r.below(branch.len() + 1);
                cat(&[&branch[..cut], b"*"])
            }
            5 => {
                let cut = r.below(branch.len() + 1);
                cat(&[&branch[..cut], b"/"])
            }
            _ => rand_pattern(r, &branch),
        };
        text.extend_from_slice(&hdr("includeIf", &cat(&[b"onbranch:", &pat])));
        text.extend_from_slice(format!("\tpath = i{k}\n").as_bytes());
        s.files.push((
            format!("w/i{k}").into_bytes(),
            format!("[got]\n\ti{k}\n").into_bytes(),
        ));
    }
    s.files[0].1 = text;
    s.nul = true;
    s
}

const URL_ALPHA: &[u8] = b"ab/*?[]!^-\\.:A";

fn rand_url_bytes(r: &mut Rng, max: usize) -> Vec<u8> {
    let n = r.below(max + 1);
    (0..n).map(|_| *r.pick(URL_ALPHA)).collect()
}

/// hasconfig:remote.*.url: as a wildmatch oracle: random URLs against
/// random patterns (git's WM_PATHNAME matching on arbitrary bytes).
pub fn url_scene(r: &mut Rng) -> Scene {
    let mut s = base(b"c", Vec::new());
    let mut text = Vec::new();
    let urls: Vec<Vec<u8>> = (0..1 + r.below(2)).map(|_| rand_url_bytes(r, 8)).collect();
    let mut pats: Vec<Vec<u8>> = Vec::new();
    for _ in 0..1 + r.below(3) {
        let p = if r.chance(50) {
            let u = r.pick(&urls).clone();
            rand_pattern(r, &u)
        } else {
            rand_url_bytes(r, 8)
        };
        pats.push(p);
    }
    let first_url_later = r.chance(30);
    let mut remotes = Vec::new();
    for (i, u) in urls.iter().enumerate() {
        remotes.extend_from_slice(&hdr("remote", format!("r{i}").as_bytes()));
        remotes.extend_from_slice(b"\turl = ");
        remotes.extend_from_slice(&qv(u));
        remotes.push(b'\n');
    }
    if !first_url_later {
        text.extend_from_slice(&remotes);
    }
    for (k, p) in pats.iter().enumerate() {
        text.extend_from_slice(&hdr("includeIf", &cat(&[b"hasconfig:remote.*.url:", p])));
        text.extend_from_slice(format!("\tpath = i{k}\n").as_bytes());
        s.files.push((
            format!("w/i{k}").into_bytes(),
            format!("[got]\n\ti{k}\n").into_bytes(),
        ));
    }
    if first_url_later {
        text.extend_from_slice(&remotes);
    }
    s.files[0].1 = text;
    s.nul = true;
    s
}

/// hasconfig: structure: URLs in included files, forbidden URLs in files a
/// hasconfig condition includes, valueless URLs, keys other than path.
pub fn hasconfig_scene(r: &mut Rng) -> Scene {
    let mut tag = 0;
    let mut s = base(b"c", Vec::new());
    let piece = |r: &mut Rng, tag: &mut usize| -> Vec<u8> {
        let mut o = Vec::new();
        for _ in 0..1 + r.below(3) {
            *tag += 1;
            match r.below(9) {
                0 | 1 => {
                    o.extend_from_slice(&hdr(
                        "remote",
                        pick_bytes(r, &["o", "p", "", "O"]).as_slice(),
                    ));
                    let v = pick_bytes(r, &["https://h/a", "git@h:b", "x", "y", "ssh://h/a/b"]);
                    if r.chance(8) {
                        line(&mut o, b"\turl");
                    } else {
                        let k = *r.pick(&[&b"url"[..], b"URL", b"pushurl"]);
                        line(&mut o, &cat(&[b"\t", k, b" = ", &v]));
                    }
                }
                2 => {
                    line(&mut o, b"[remote]");
                    line(&mut o, b"\turl = x");
                }
                3 | 4 => {
                    let p = pick_bytes(
                        r,
                        &[
                            "https://**",
                            "x",
                            "y",
                            "git@*",
                            "*",
                            "**",
                            "ssh://h/**",
                            "nomatch",
                        ],
                    );
                    o.extend_from_slice(&hdr("includeIf", &cat(&[b"hasconfig:remote.*.url:", &p])));
                    let key = *r.pick(&["path", "path", "path", "other"]);
                    line(
                        &mut o,
                        format!("\t{key} = {}", r.pick(&["i1", "i2", "i3", "i4"])).as_bytes(),
                    );
                }
                5 => {
                    line(&mut o, b"[include]");
                    line(
                        &mut o,
                        format!("\tpath = {}", r.pick(&["i1", "i2", "i3", "i4"])).as_bytes(),
                    );
                }
                6 => {
                    let c = pick_bytes(r, &["gitdir:**", "onbranch:main", "gitdir:nomatch"]);
                    o.extend_from_slice(&hdr("includeIf", &c));
                    line(
                        &mut o,
                        format!("\tpath = {}", r.pick(&["i1", "i2", "i3", "i4"])).as_bytes(),
                    );
                }
                _ => {
                    line(&mut o, b"[s]");
                    line(&mut o, format!("\tk = {tag}").as_bytes());
                }
            }
        }
        o
    };
    s.files[0].1 = piece(r, &mut tag);
    for i in 1..5 {
        if r.chance(85) {
            let t = piece(r, &mut tag);
            s.files.push((format!("w/i{i}").into_bytes(), t));
        }
    }
    s.nul = r.chance(50);
    s
}

pub struct IncFamily {
    pub name: &'static str,
    pub len: usize,
    pub make: fn(usize, u64) -> Scene,
}

pub fn inc_families() -> Vec<IncFamily> {
    fn cur(i: usize, _: u64) -> Scene {
        curated()[i].clone()
    }
    vec![
        IncFamily {
            name: "inc-curated",
            len: curated().len(),
            make: cur,
        },
        IncFamily {
            name: "inc-graph",
            len: 8000,
            make: |i, seed| graph_scene(&mut Rng::new(seed ^ 0x101, i as u64)),
        },
        IncFamily {
            name: "inc-gitdir",
            len: 8000,
            make: |i, seed| gitdir_scene(&mut Rng::new(seed ^ 0x102, i as u64)),
        },
        IncFamily {
            name: "inc-branch",
            len: 4000,
            make: |i, seed| branch_scene(&mut Rng::new(seed ^ 0x103, i as u64)),
        },
        IncFamily {
            name: "inc-url",
            len: 10000,
            make: |i, seed| url_scene(&mut Rng::new(seed ^ 0x104, i as u64)),
        },
        IncFamily {
            name: "inc-hasconfig",
            len: 4000,
            make: |i, seed| hasconfig_scene(&mut Rng::new(seed ^ 0x105, i as u64)),
        },
    ]
}

/// A random scene from any generator (for `fresh` runs).
pub fn any_scene(r: &mut Rng) -> Scene {
    match r.below(5) {
        0 => graph_scene(r),
        1 => gitdir_scene_with(r, b""),
        2 => branch_scene(r),
        3 => url_scene(r),
        _ => hasconfig_scene(r),
    }
}

pub fn show_scene(s: &Scene) -> String {
    let e = super::esc;
    let mut o = format!(
        "repo {} head {} cwd {} pwd {:?} home {:?} top {} nul {}\n",
        e(&s.repo),
        e(&s.head),
        e(&s.cwd),
        s.pwd.as_deref().map(e),
        s.home.as_deref().map(e),
        e(&s.top),
        s.nul
    );
    for (p, c) in &s.files {
        o += &format!("  file {}: {}\n", e(p), e(c));
    }
    for (p, t) in &s.links {
        o += &format!("  link {} -> {}\n", e(p), e(t));
    }
    for (p, c) in &s.refs {
        o += &format!("  ref {}: {}\n", e(p), e(c));
    }
    o
}
