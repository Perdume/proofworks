//! The conformance case format shared by `SPEC.md`, `spec/cases/*.txt` and
//! the git oracle scripts in `research/ignorespec/`.
//!
//! ```text
//! ### id                       (only in multi-case files)
//! config ignorecase            (optional: git -c core.ignoreCase=true)
//! config before-2.52           (optional: expect came from git < 2.52.0)
//! --- .gitignore               (a file: .gitignore anywhere, .git/info/exclude,
//! *.o                           or core.excludesFile)
//! !keep.o
//! --- tree                     (the other files of the working tree)
//! a.o
//! src/keep.o
//! --- expect                   (what git check-ignore -v said)
//! I a.o ⇐ .gitignore:1:*.o
//! ! src/keep.o ⇐ .gitignore:2:!keep.o
//! ```
//!
//! Content lines are ASCII. `⟨hh⟩` stands for the byte 0xhh; writers use it
//! for every byte outside `!`..`~`, for trailing spaces, and for a first
//! byte that would make the line look like a header. Blank lines at the end
//! of a section are not part of it.
//!
//! The expect section lists every path that some pattern matched: `I` for
//! ignored, `!` for not ignored because a negative pattern decided. Every
//! other path (files, the ignore files themselves, and every directory,
//! written with a trailing `/`) must match nothing.

use crate::stack::{Decision, Ignore};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const EXCLUDES_FILE: &str = "core.excludesFile";
pub const INFO_EXCLUDE: &str = ".git/info/exclude";
const ARROW: &str = " \u{21D0} ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expect {
    pub path: Vec<u8>,
    pub is_dir: bool,
    /// `b'I'` (ignored) or `b'!'` (a negative pattern decided).
    pub verdict: u8,
    pub source: String,
    pub line: u32,
    /// The pattern as `git check-ignore -v` prints it.
    pub pattern: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Case {
    pub id: String,
    pub ignore_case: bool,
    /// `config before-2.52`: the expect section came from a git older than
    /// 2.52.0; match with [`Dialect::Before2_52`](crate::Dialect).
    pub before_2_52: bool,
    /// Ignore files: (`.gitignore`, `a/b/.gitignore`, `.git/info/exclude`
    /// or `core.excludesFile`, contents).
    pub files: Vec<(String, Vec<u8>)>,
    pub tree: Vec<Vec<u8>>,
    pub expect: Option<Vec<Expect>>,
}

/// Decode `⟨hh⟩` escapes.
pub fn unescape(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('\u{27E8}') {
        out.extend_from_slice(&rest.as_bytes()[..i]);
        let after = &rest[i + '\u{27E8}'.len_utf8()..];
        let close = after
            .find('\u{27E9}')
            .ok_or_else(|| format!("unclosed escape in {s:?}"))?;
        let hex = &after[..close];
        let b = u8::from_str_radix(hex, 16).map_err(|_| format!("bad escape {hex:?} in {s:?}"))?;
        if hex.len() != 2 {
            return Err(format!("bad escape {hex:?} in {s:?}"));
        }
        out.push(b);
        rest = &after[close + '\u{27E9}'.len_utf8()..];
    }
    out.extend_from_slice(rest.as_bytes());
    Ok(out)
}

/// Encode a content line; see the module docs.
pub fn escape(b: &[u8]) -> String {
    let trail = b.len() - b.iter().rposition(|&c| c != b' ').map_or(0, |i| i + 1);
    let mut s = String::with_capacity(b.len());
    for (i, &c) in b.iter().enumerate() {
        let header_like = i == 0 && (b.starts_with(b"--- ") || b.starts_with(b"### "));
        if (0x21..=0x7e).contains(&c) && !header_like || (c == b' ' && i < b.len() - trail) {
            s.push(c as char);
        } else {
            s.push_str(&format!("\u{27E8}{c:02x}\u{27E9}"));
        }
    }
    s
}

fn hex_escape_all(b: &[u8]) -> String {
    escape(b)
}

impl Case {
    /// Parse one case (a ```` ```case ```` block of SPEC.md, or one `###` entry).
    pub fn parse(id: &str, text: &str) -> Result<Case, String> {
        let mut case = Case {
            id: id.into(),
            ..Case::default()
        };
        let mut section: Option<String> = None;
        let mut body: Vec<&str> = Vec::new();
        let finish = |case: &mut Case,
                      section: &Option<String>,
                      body: &mut Vec<&str>|
         -> Result<(), String> {
            while body.last() == Some(&"") {
                body.pop();
            }
            let Some(name) = section else {
                if body.iter().any(|l| !l.is_empty()) {
                    return Err(format!("{id}: text before the first section"));
                }
                return Ok(());
            };
            match name.as_str() {
                "tree" => {
                    for l in body.iter() {
                        let p = unescape(l)?;
                        if !p.is_empty() {
                            case.tree.push(p);
                        }
                    }
                }
                "expect" => {
                    let mut v = Vec::new();
                    for l in body.iter().filter(|l| !l.is_empty()) {
                        v.push(case.parse_expect(l)?);
                    }
                    case.expect = Some(v);
                }
                n if n == ".gitignore"
                    || n.ends_with("/.gitignore")
                    || n == INFO_EXCLUDE
                    || n == EXCLUDES_FILE =>
                {
                    let mut c = Vec::new();
                    for l in body.iter() {
                        c.extend_from_slice(&unescape(l)?);
                        c.push(b'\n');
                    }
                    case.files.push((n.to_string(), c));
                }
                n => return Err(format!("{id}: unknown section {n:?}")),
            }
            body.clear();
            Ok(())
        };
        for line in text.split('\n') {
            if let Some(name) = line.strip_prefix("--- ") {
                finish(&mut case, &section, &mut body)?;
                section = Some(name.trim_end().into());
            } else if section.is_none() && line.trim_end() == "config ignorecase" {
                case.ignore_case = true;
            } else if section.is_none() && line.trim_end() == "config before-2.52" {
                case.before_2_52 = true;
            } else {
                body.push(line);
            }
        }
        finish(&mut case, &section, &mut body)?;
        Ok(case)
    }

    /// Parse a file of `### id` cases.
    pub fn parse_many(text: &str) -> Result<Vec<Case>, String> {
        let mut out = Vec::new();
        let mut cur: Option<(&str, usize)> = None;
        let mut pos = 0;
        for line in text.split_inclusive('\n') {
            if let Some(id) = line.strip_prefix("### ") {
                if let Some((cid, start)) = cur {
                    out.push(Case::parse(cid, &text[start..pos])?);
                }
                cur = Some((id.trim_end(), pos + line.len()));
            }
            pos += line.len();
        }
        if let Some((cid, start)) = cur {
            out.push(Case::parse(cid, &text[start..])?);
        }
        Ok(out)
    }

    fn sources(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|(n, _)| n.as_str())
    }

    fn parse_expect(&self, l: &str) -> Result<Expect, String> {
        let err = || format!("{}: bad expect line {l:?}", self.id);
        let verdict = match l.as_bytes().first() {
            Some(b'I') => b'I',
            Some(b'!') => b'!',
            _ => return Err(err()),
        };
        let rest = l.get(2..).ok_or_else(err)?;
        let (p, m) = rest.split_once(ARROW).ok_or_else(err)?;
        let mut path = unescape(p.trim_end())?;
        let is_dir = path.last() == Some(&b'/');
        if is_dir {
            path.pop();
        }
        let source = self
            .sources()
            .filter(|s| m.starts_with(s) && m[s.len()..].starts_with(':'))
            .max_by_key(|s| s.len())
            .ok_or_else(err)?;
        let after = &m[source.len() + 1..];
        let (line, pat) = after.split_once(':').ok_or_else(err)?;
        Ok(Expect {
            path,
            is_dir,
            verdict,
            source: source.into(),
            line: line.parse().map_err(|_| err())?,
            pattern: unescape(pat)?,
        })
    }

    /// The rules of this case as an [`Ignore`].
    pub fn build(&self) -> Ignore {
        let mut ig = Ignore::new();
        ig.set_ignore_case(self.ignore_case);
        if self.before_2_52 {
            ig.set_dialect(crate::Dialect::Before2_52);
        }
        for (name, c) in &self.files {
            if name == INFO_EXCLUDE {
                ig.set_info_exclude(c);
            } else if name == EXCLUDES_FILE {
                ig.set_excludes_file(EXCLUDES_FILE, c);
            } else {
                let dir = name.strip_suffix(".gitignore").unwrap_or("");
                ig.add_gitignore(dir.as_bytes(), c);
            }
        }
        ig
    }

    /// Every path of the working tree: files, ignore files, and directories,
    /// sorted, as (path, is_dir).
    pub fn universe(&self) -> Vec<(Vec<u8>, bool)> {
        let mut files: Vec<Vec<u8>> = self.tree.clone();
        for (name, _) in &self.files {
            if name != INFO_EXCLUDE && name != EXCLUDES_FILE {
                files.push(name.as_bytes().to_vec());
            }
        }
        let mut all: Vec<(Vec<u8>, bool)> = Vec::new();
        for f in &files {
            for (i, &c) in f.iter().enumerate() {
                if c == b'/' {
                    all.push((f[..i].to_vec(), true));
                }
            }
            all.push((f.clone(), false));
        }
        all.sort();
        all.dedup();
        all
    }

    /// One expect line for a decision of our own (used to show mismatches).
    pub fn expect_line(path: &[u8], is_dir: bool, d: &Decision<'_>) -> Option<String> {
        let m = d.matched?;
        let mut p = path.to_vec();
        if is_dir {
            p.push(b'/');
        }
        Some(format!(
            "{} {}{ARROW}{}:{}:{}",
            if m.pattern().negative() { '!' } else { 'I' },
            hex_escape_all(&p),
            m.source(),
            m.line(),
            escape(&m.pattern().display())
        ))
    }

    /// Run the matcher over every path; returns one message per difference
    /// from the expect section (empty if there is none or all agree).
    pub fn check(&self) -> Vec<String> {
        let Some(expect) = &self.expect else {
            return Vec::new();
        };
        let ig = self.build();
        let mut out = Vec::new();
        let mut by_path: alloc::collections::BTreeMap<(Vec<u8>, bool), &Expect> =
            Default::default();
        for e in expect {
            by_path.insert((e.path.clone(), e.is_dir), e);
        }
        let universe = self.universe();
        for (path, is_dir) in &universe {
            let d = ig.decide(path, *is_dir);
            let got = Self::expect_line(path, *is_dir, &d);
            let want = by_path.get(&(path.clone(), *is_dir)).map(|e| {
                let mut p = e.path.clone();
                if e.is_dir {
                    p.push(b'/');
                }
                format!(
                    "{} {}{ARROW}{}:{}:{}",
                    e.verdict as char,
                    hex_escape_all(&p),
                    e.source,
                    e.line,
                    escape(&e.pattern)
                )
            });
            if got != want {
                let mut p = path.clone();
                if *is_dir {
                    p.push(b'/');
                }
                out.push(format!(
                    "{}: {}: git says {:?}, ignorespec says {:?}",
                    self.id,
                    escape(&p),
                    want.unwrap_or_else(|| ". (no pattern)".into()),
                    got.unwrap_or_else(|| ". (no pattern)".into())
                ));
            }
        }
        for e in expect {
            if !universe.iter().any(|(p, d)| *p == e.path && *d == e.is_dir) {
                out.push(format!(
                    "{}: expect line for {:?}, which is not in the tree",
                    self.id,
                    escape(&e.path)
                ));
            }
        }
        out
    }
}

/// A glob conformance case (`spec/glob/*.txt`), filled by
/// `research/ignorespec/glob/bashoracle.py`:
///
/// ```text
/// ### id
/// config dotglob               (optional; also nocaseglob, noglobstar)
/// --- glob
/// a/**/*.[ch]                  (one word of shell source)
/// --- tree
/// a/b/x.c                      (files; a trailing / is an empty directory)
/// e/
/// --- expect
/// a/b/x.c                      (the words bash printed, in order;
/// ```                           `⟨⟩` is an empty word)
#[derive(Clone, Debug, Default)]
pub struct GlobCase {
    pub id: String,
    pub opts: crate::glob::Options,
    pub word: Vec<u8>,
    pub tree: Vec<Vec<u8>>,
    pub expect: Option<Vec<Vec<u8>>>,
}

impl GlobCase {
    /// Parse a file of `### id` glob cases (`#` lines before the first case
    /// are comments).
    pub fn parse_many(text: &str) -> Result<Vec<GlobCase>, String> {
        let mut out: Vec<GlobCase> = Vec::new();
        let mut section = String::new();
        for line in text.split('\n') {
            if let Some(id) = line.strip_prefix("### ") {
                out.push(GlobCase {
                    id: id.trim_end().into(),
                    ..GlobCase::default()
                });
                section.clear();
                continue;
            }
            let Some(c) = out.last_mut() else { continue };
            if let Some(name) = line.strip_prefix("--- ") {
                section = name.trim_end().into();
                match section.as_str() {
                    "expect" => c.expect = Some(Vec::new()),
                    "glob" | "tree" => {}
                    n => return Err(format!("{}: unknown section {n:?}", c.id)),
                }
            } else if section.is_empty() {
                match line.trim_end() {
                    "" => {}
                    "config dotglob" => c.opts.dotglob = true,
                    "config nocaseglob" => c.opts.nocaseglob = true,
                    "config noglobstar" => c.opts.globstar = false,
                    l => return Err(format!("{}: unknown line {l:?}", c.id)),
                }
            } else if !line.is_empty() {
                // `⟨⟩` is the empty word
                let b = if line == "\u{27E8}\u{27E9}" {
                    Vec::new()
                } else {
                    unescape(line)?
                };
                match section.as_str() {
                    "glob" => c.word = b,
                    "tree" => c.tree.push(b),
                    _ => c.expect.get_or_insert_with(Vec::new).push(b),
                }
            }
        }
        Ok(out)
    }

    /// Every path of the tree, files and directories, as (path, is_dir).
    pub fn universe(&self) -> Vec<(Vec<u8>, bool)> {
        let mut all: Vec<(Vec<u8>, bool)> = Vec::new();
        for f in &self.tree {
            let (f, dir) = match f.strip_suffix(b"/") {
                Some(d) => (d, true),
                None => (&f[..], false),
            };
            for (i, &c) in f.iter().enumerate() {
                if c == b'/' {
                    all.push((f[..i].to_vec(), true));
                }
            }
            all.push((f.to_vec(), dir));
        }
        all.sort();
        all.dedup();
        all
    }

    /// The tree as a [`MemTree`](crate::glob::MemTree).
    pub fn mem_tree(&self) -> crate::glob::MemTree {
        let u = self.universe();
        crate::glob::MemTree::new(u.iter().map(|(p, d)| (&p[..], *d)))
    }

    /// What [`expand`](crate::glob::expand) gives for this case.
    pub fn run(&self) -> Vec<Vec<u8>> {
        crate::glob::expand(&self.word, self.opts, &self.mem_tree())
    }

    /// One message if the result differs from the expect section.
    pub fn check(&self) -> Option<String> {
        let want = self.expect.as_ref()?;
        let got = self.run();
        if &got == want {
            return None;
        }
        let show = |v: &[Vec<u8>]| v.iter().map(|w| escape(w)).collect::<Vec<_>>().join(" ");
        Some(format!(
            "{}: {}{}: bash says [{}], ignorespec says [{}]",
            self.id,
            escape(&self.word),
            if self.opts == crate::glob::Options::default() {
                String::new()
            } else {
                format!(" {:?}", self.opts)
            },
            show(want),
            show(&got)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes() {
        assert_eq!(escape(b"a b  "), "a b\u{27E8}20\u{27E9}\u{27E8}20\u{27E9}");
        assert_eq!(escape(b"--- x"), "\u{27E8}2d\u{27E9}-- x");
        assert_eq!(escape(b"---x"), "---x");
        assert_eq!(unescape(&escape(b"\t\xff\\ ")).unwrap(), b"\t\xff\\ ");
    }

    #[test]
    fn round_trip() {
        let text = "config ignorecase\n--- .gitignore\n*.O\n\n!k.o\n--- sub/.gitignore\nx\n--- tree\na.o\nk.o\nsub/x\n\n--- expect\nI a.o \u{21D0} .gitignore:1:*.O\n! k.o \u{21D0} .gitignore:3:!k.o\nI sub/x \u{21D0} sub/.gitignore:1:x\n";
        let c = Case::parse("t", text).unwrap();
        assert!(c.ignore_case);
        assert_eq!(c.files[0].1, b"*.O\n\n!k.o\n");
        assert_eq!(c.check(), Vec::<String>::new());
    }
}
