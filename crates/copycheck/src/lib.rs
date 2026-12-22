//! # copycheck
//!
//! **과제 서로 베낀 곳 찾기**: a teacher drops the assignments of a class (Hangul .hwp and
//! .hwpx, Word .docx, .odt, PDF, text, or a ZIP of them as an LMS hands them out) and sees
//! every pair of students whose texts share a passage, with the passages side by side. The
//! files never leave the computer: the same code runs as a command line tool and as the
//! WebAssembly engine of an offline single-file page.
//!
//! The comparison is [simdoc]'s (winnowing fingerprints, as MOSS does): text is normalized
//! (letters and digits only, NFC, case and full-width folded), and every passage of at least
//! `w + k - 1` normalized characters (19 by default) that two documents share is found,
//! whatever the spacing and punctuation around it. The assignment handout, a reading passage
//! or a form everyone filled in is given as *excluded* text: every k-gram of it is removed,
//! so copying the handout is never a match (P25: 780 of 780 pairs matched without it, 26
//! with it). A pair is shown when it shares at least 2 fingerprints (a single 12-letter
//! match is usually chance) or any passage of the guaranteed length; a pair whose shared
//! text all comes from a third document that shares more with each is marked as copied
//! *through* that document ("다른 글을 거쳐").
//!
//! It does not judge. It shows that the same passage is there and where; whether quoting or
//! group work was allowed is the teacher's call.
//!
//! ```
//! use copycheck::{Input, Options, check};
//! let a = "인공지능은 인간의 일자리를 빼앗는 것이 아니라 새로운 일자리를 만든다고 생각한다.";
//! let b = "나는 인공지능은 인간의 일자리를 빼앗는 것이 아니라, 새로운 일자리를 만든다고 본다.";
//! let c = "인공지능 때문에 사라질 직업이 많다.";
//! let inputs = [Input::new("가.txt", a.as_bytes()), Input::new("나.txt", b.as_bytes()), Input::new("다.txt", c.as_bytes())];
//! let r = check(&inputs, &[], &Options::default());
//! assert_eq!(r.pairs.len(), 1);
//! assert_eq!((r.docs[r.pairs[0].a].name.as_str(), r.docs[r.pairs[0].b].name.as_str()), ("가.txt", "나.txt"));
//! ```
#![deny(unsafe_code)]

pub mod input;
pub mod json;
pub mod pdf;
#[cfg(target_arch = "wasm32")]
mod wasm;
pub mod xlsx;

pub use input::{Format, LoadError, Loaded};
pub use simdoc;
use simdoc::{Corpus, Pair};
use zipkit::read::Archive;

/// One dropped file (or one file of a dropped ZIP archive).
#[derive(Clone, Debug)]
pub struct Input<'a> {
    /// The file name as dropped (a path in an archive for its files).
    pub name: String,
    pub bytes: &'a [u8],
}

impl<'a> Input<'a> {
    pub fn new(name: &str, bytes: &'a [u8]) -> Input<'a> {
        Input { name: name.to_string(), bytes }
    }
}

/// How assignments are compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// k, w and the folding of case and width (simdoc's defaults: k = 12, w = 8).
    pub compare: simdoc::Options,
    /// A pair is shown when it shares at least this many fingerprints, or any passage of the
    /// guaranteed length (default 2; 1 shows every match).
    pub min_shared: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options { compare: simdoc::Options::default(), min_shared: 2 }
    }
}

/// An assignment that was read. Indices are those of [`Check::corpus`] and of [`Pair`].
#[derive(Clone, Debug)]
pub struct Doc {
    pub name: String,
    pub format: Format,
    pub encoding: Option<&'static str>,
    pub warnings: Vec<String>,
    /// What of the file could not be read and so was not compared ([`Loaded::unread`]).
    pub unread: Option<String>,
    /// Pictures in the document, whose letters are not read ([`Loaded::pictures`]).
    pub pictures: usize,
}

/// A file that was not compared, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub name: String,
    pub error: LoadError,
}

/// An excluded text that was read.
#[derive(Clone, Debug)]
pub struct Handout {
    pub name: String,
    pub format: Format,
    /// Its normalized characters.
    pub chars: usize,
    /// What of the file could not be read and so was not left out ([`Loaded::unread`]).
    pub unread: Option<String>,
}

/// The result: every assignment read, the pairs that share passages, what was left out.
pub struct Check {
    pub options: Options,
    /// The texts compared, in the order of [`Check::docs`].
    pub corpus: Corpus,
    pub docs: Vec<Doc>,
    /// Pairs that share passages, most shared text first (see [`Corpus::pairs`]).
    pub pairs: Vec<Pair>,
    /// Files that were not compared.
    pub skipped: Vec<Skipped>,
    pub handouts: Vec<Handout>,
    /// Excluded files that could not be read (their text was not left out).
    pub handouts_skipped: Vec<Skipped>,
    /// Entries of archives that are not files of anyone (folders, `__MACOSX/`, `._name`,
    /// `.DS_Store`, `Thumbs.db`, `desktop.ini`): left out without a word.
    pub ignored: usize,
}

/// Extracted bytes of all dropped archives together, at most.
pub const MAX_UNPACKED: usize = 512 << 20;

/// A file to read: its name and its bytes, or why it cannot be read.
enum Unpacked<'a> {
    File(String, std::borrow::Cow<'a, [u8]>),
    Bad(String, LoadError),
}

fn junk(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    name.split('/').any(|c| c == "__MACOSX")
        || base.starts_with("._")
        || base.eq_ignore_ascii_case(".DS_Store")
        || base.eq_ignore_ascii_case("Thumbs.db")
        || base.eq_ignore_ascii_case("desktop.ini")
}

/// A dropped file, or the files of a dropped archive (one level: an archive inside is refused).
fn unpack<'a>(input: &Input<'a>, out: &mut Vec<Unpacked<'a>>, budget: &mut usize, ignored: &mut usize) {
    if junk(&input.name.replace('\\', "/")) {
        // a folder dropped whole brings its .DS_Store and Thumbs.db along
        *ignored += 1;
        return;
    }
    if !input::is_zip(input.bytes) {
        out.push(Unpacked::File(input.name.clone(), input.bytes.into()));
        return;
    }
    let Ok(archive) = Archive::open(input.bytes) else {
        out.push(Unpacked::File(input.name.clone(), input.bytes.into()));
        return;
    };
    let names = input::entry_names(&archive);
    let mimetype = names
        .iter()
        .position(|n| n == "mimetype")
        .and_then(|i| archive.extract(input.bytes, &archive.entries[i], 1024).ok())
        .map(|m| String::from_utf8_lossy(&m).trim().to_string())
        .unwrap_or_default();
    if input::package_kind(&names, &mimetype).is_some() {
        // a document (or a spreadsheet, refused when read)
        out.push(Unpacked::File(input.name.clone(), input.bytes.into()));
        return;
    }
    for (e, name) in archive.entries.iter().zip(&names) {
        if e.is_dir() || name.ends_with('/') || junk(name) {
            *ignored += 1;
            continue;
        }
        if e.is_encrypted() {
            out.push(Unpacked::Bad(name.clone(), LoadError::ZipEncrypted));
            continue;
        }
        if e.uncompressed_size > *budget as u64 {
            out.push(Unpacked::Bad(name.clone(), LoadError::TooBig));
            continue;
        }
        match archive.extract(input.bytes, e, (*budget).min(input::MAX_PART)) {
            Ok(data) => {
                *budget = budget.saturating_sub(data.len());
                out.push(Unpacked::File(name.clone(), data.into()));
            }
            Err(zipkit::Error::Limit(_)) => out.push(Unpacked::Bad(name.clone(), LoadError::TooBig)),
            Err(err) => out.push(Unpacked::Bad(name.clone(), LoadError::Broken(err.to_string()))),
        }
    }
}

/// Files in name order (the same result whatever order they were dropped in), a file dropped
/// twice (same name, same bytes) once, and names made unique (`이름 (2)`).
fn files<'a>(inputs: &[Input<'a>], budget: &mut usize, ignored: &mut usize) -> Vec<Unpacked<'a>> {
    let mut out = Vec::new();
    for i in inputs {
        unpack(i, &mut out, budget, ignored);
    }
    let name = |u: &Unpacked| match u {
        Unpacked::File(n, _) | Unpacked::Bad(n, _) => n.clone(),
    };
    out.sort_by_key(|u| name(u));
    out.dedup_by(|b, a| match (a, b) {
        (Unpacked::File(n, x), Unpacked::File(m, y)) => n == m && x == y,
        _ => false,
    });
    let mut seen: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for u in &mut out {
        let n = match u {
            Unpacked::File(n, _) | Unpacked::Bad(n, _) => n,
        };
        let k = seen.entry(n.clone()).or_insert(0);
        *k += 1;
        if *k > 1 {
            *n = format!("{n} ({k})");
        }
    }
    out
}

/// Reads every file and compares every assignment with every other.
///
/// `inputs` are the assignments (files or ZIP archives of them); `handouts` the texts everyone
/// was given (the assignment sheet, a reading passage, a blank form), left out of the
/// comparison. Nothing here fails: a file that cannot be read is in [`Check::skipped`].
pub fn check(inputs: &[Input], handouts: &[Input], opts: &Options) -> Check {
    let mut c = Check {
        options: *opts,
        corpus: Corpus::new(opts.compare),
        docs: Vec::new(),
        pairs: Vec::new(),
        skipped: Vec::new(),
        handouts: Vec::new(),
        handouts_skipped: Vec::new(),
        ignored: 0,
    };
    let mut budget = MAX_UNPACKED;
    for u in files(handouts, &mut budget, &mut c.ignored) {
        match u {
            Unpacked::Bad(name, error) => c.handouts_skipped.push(Skipped { name, error }),
            Unpacked::File(name, bytes) => match input::load(&bytes) {
                Ok(l) => {
                    let chars = simdoc::normalize(&l.text, &opts.compare).0.chars().count();
                    if chars == 0 {
                        c.handouts_skipped.push(Skipped { name, error: LoadError::Empty });
                    } else {
                        c.corpus.exclude(&l.text);
                        c.handouts.push(Handout { name, format: l.format, chars, unread: l.unread });
                    }
                }
                Err(error) => c.handouts_skipped.push(Skipped { name, error }),
            },
        }
    }
    for u in files(inputs, &mut budget, &mut c.ignored) {
        match u {
            Unpacked::Bad(name, error) => c.skipped.push(Skipped { name, error }),
            Unpacked::File(name, bytes) => match input::load(&bytes) {
                Ok(l) if simdoc::normalize(&l.text, &opts.compare).0.is_empty() => {
                    c.skipped.push(Skipped { name, error: LoadError::Empty })
                }
                Ok(l) => {
                    c.corpus.add(&name, &l.text);
                    c.docs.push(Doc {
                        name,
                        format: l.format,
                        encoding: l.encoding,
                        warnings: l.warnings,
                        unread: l.unread,
                        pictures: l.pictures,
                    });
                }
                Err(error) => c.skipped.push(Skipped { name, error }),
            },
        }
    }
    c.pairs = c.corpus.pairs(opts.min_shared);
    c
}

impl Check {
    /// Whether no pair shares a passage and every file was read to its end.
    pub fn ok(&self) -> bool {
        self.pairs.is_empty()
            && self.skipped.is_empty()
            && self.handouts_skipped.is_empty()
            && self.docs.iter().all(|d| d.unread.is_none())
            && self.handouts.iter().all(|h| h.unread.is_none())
    }

    /// Whether both files of a pair were compared whole: no pictures in them, nothing unread.
    pub fn whole(&self, p: &Pair) -> bool {
        [p.a, p.b].iter().all(|&i| self.docs[i].pictures == 0 && self.docs[i].unread.is_none())
    }

    /// Whether the two texts of a pair are the same once normalized (one file handed in twice
    /// under two names, or a whole text copied). Pictures are not part of it ([`Check::whole`]).
    pub fn identical(&self, p: &Pair) -> bool {
        self.corpus.normalized_len(p.a) == self.corpus.normalized_len(p.b)
            && self.corpus.normalized(p.a) == self.corpus.normalized(p.b)
    }

    /// The longest shared passage of a pair, in normalized characters.
    pub fn longest(&self, p: &Pair) -> usize {
        p.spans.iter().map(|s| s.len()).max().unwrap_or(0)
    }
}

/// A short one-line form of a passage, at most `max` characters, for lists.
pub fn excerpt(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut space = false;
    for (n, c) in s.trim().chars().filter(|c| !c.is_control() || c.is_whitespace()).enumerate() {
        if n >= max {
            out.push('…');
            break;
        }
        if c.is_whitespace() {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}
