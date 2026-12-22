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
//! so copying the handout is never a match (P25: 780 of 780 pairs matched without it, 24
//! with it). A pair is shown when it shares at least 2 fingerprints (a single 12-letter
//! match is usually chance) or any passage of the guaranteed length; a pair whose shared
//! text all comes from a third document that shares more with each is marked as copied
//! *through* that document ("다른 글을 거쳐"). A passage that half of the class shares (a form
//! nobody gave as excluded text) is said once instead of in every pair ([`common`]), and files
//! that are the same byte for byte are said apart, also when their text cannot be read
//! ([`Check::same_files`]).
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

pub mod common;
pub mod input;
pub mod json;
pub mod markup;
mod page;
pub mod pdf;
#[cfg(target_arch = "wasm32")]
mod wasm;
pub mod xlsx;

pub use common::Common;
pub use input::{Format, LoadError, Loaded};
pub use simdoc;
use simdoc::{Corpus, Pair};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use zipkit::read::Archive;

/// One dropped file (or one file of a dropped ZIP archive).
#[derive(Clone, Debug)]
pub struct Input<'a> {
    /// The file name as dropped (the files of an archive get its name in front:
    /// `김하나.zip/독후감.hwp`).
    pub name: String,
    pub bytes: &'a [u8],
    /// Why there are no bytes to read.
    pub error: Option<LoadError>,
}

impl<'a> Input<'a> {
    pub fn new(name: &str, bytes: &'a [u8]) -> Input<'a> {
        Input { name: name.to_string(), bytes, error: None }
    }

    /// A file that could not be opened: said with the files that cannot be read.
    pub fn failed(name: &str, error: LoadError) -> Input<'a> {
        Input { name: name.to_string(), bytes: &[], error: Some(error) }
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
    /// A passage in at least this many files is said once ([`Check::common`]) and left out of
    /// the pairs; 0 never. By default half of the files, at least 6 and at most 10.
    pub common: Option<usize>,
}

impl Default for Options {
    fn default() -> Self {
        Options { compare: simdoc::Options::default(), min_shared: 2, common: None }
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
    /// Its group in [`Check::same_files`], when another file is the same byte for byte.
    pub same: Option<usize>,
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
    /// Its normalized characters, page headers and footers included.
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
    /// Passages that many files share, left out of the pairs; those most files have first.
    pub common: Vec<Common>,
    /// The names of files that are the same byte for byte, group by group, compared or not (a
    /// scan handed in by two students has no text to compare). Empty files do not count.
    pub same_files: Vec<Vec<String>>,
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
struct Unpacked<'a> {
    name: String,
    data: Result<Cow<'a, [u8]>, LoadError>,
}

impl Unpacked<'_> {
    /// Its bytes, none for a file that cannot be read.
    fn bytes(&self) -> &[u8] {
        self.data.as_deref().unwrap_or(&[])
    }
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
/// The archive's name stays in front of theirs: it may be all that says whose file it is.
fn unpack<'a>(input: &Input<'a>, out: &mut Vec<Unpacked<'a>>, budget: &mut usize, ignored: &mut usize) {
    if junk(&input.name.replace('\\', "/")) {
        // a folder dropped whole brings its .DS_Store and Thumbs.db along
        *ignored += 1;
        return;
    }
    let data = input.error.clone().map_or(Ok(input.bytes.into()), Err);
    let mut whole = || out.push(Unpacked { name: input.name.clone(), data: data.clone() });
    if !input::is_zip(input.bytes) {
        return whole();
    }
    let Ok(archive) = Archive::open(input.bytes) else {
        return whole();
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
        return whole();
    }
    let before = out.len();
    for (e, name) in archive.entries.iter().zip(&names) {
        if e.is_dir() || name.ends_with('/') || junk(name) {
            *ignored += 1;
            continue;
        }
        let data = if e.is_encrypted() {
            Err(LoadError::ZipEncrypted)
        } else if e.uncompressed_size > input::MAX_PART as u64 {
            Err(LoadError::TooBig)
        } else if e.uncompressed_size > *budget as u64 {
            Err(LoadError::ZipTooBig)
        } else {
            archive.extract(input.bytes, e, (*budget).min(input::MAX_PART)).map_err(|err| match err {
                zipkit::Error::Limit(_) => LoadError::TooBig,
                err => LoadError::Broken(err.to_string()),
            })
        };
        *budget = budget.saturating_sub(data.as_ref().map_or(0, Vec::len));
        out.push(Unpacked { name: format!("{}/{name}", input.name), data: data.map(Into::into) });
    }
    if out.len() == before {
        // all that a student handed in
        out.push(Unpacked { name: input.name.clone(), data: Err(LoadError::ZipEmpty) });
    }
}

/// Files in name order (the same result whatever order they were dropped in), with names made
/// unique (`이름 (2)`). A file that comes twice stays two files: two students may have handed
/// in the same one ([`same_files`]).
fn files<'a>(inputs: &[Input<'a>], budget: &mut usize, ignored: &mut usize) -> Vec<Unpacked<'a>> {
    let mut out = Vec::new();
    for i in inputs {
        unpack(i, &mut out, budget, ignored);
    }
    out.sort_by(|a, b| (&a.name, a.bytes()).cmp(&(&b.name, b.bytes())));
    let mut taken: BTreeSet<String> = out.iter().map(|u| u.name.clone()).collect();
    let (mut last, mut k) = (String::new(), 1);
    for (i, u) in out.iter_mut().enumerate() {
        if i == 0 || u.name != last {
            (last, k) = (u.name.clone(), 1);
            continue;
        }
        loop {
            k += 1;
            u.name = format!("{last} ({k})");
            if taken.insert(u.name.clone()) {
                break;
            }
        }
    }
    out
}

/// The files that are the same byte for byte, group by group; empty ones do not count.
fn same_files(files: &[Unpacked]) -> Vec<Vec<String>> {
    let mut groups: BTreeMap<&[u8], Vec<String>> = BTreeMap::new();
    for u in files.iter().filter(|u| !u.bytes().is_empty()) {
        groups.entry(u.bytes()).or_default().push(u.name.clone());
    }
    let mut out: Vec<Vec<String>> = groups.into_values().filter(|g| g.len() > 1).collect();
    out.sort();
    out
}

/// The texts left out with an excluded file: its text, and its page headers and footers with
/// the letters of the text next to them. In a one-page PDF of a form they are lines like any
/// other, above and below its text.
fn left_out(l: &Loaded, o: &simdoc::Options) -> Vec<String> {
    let body: Vec<char> = simdoc::normalize(&l.text, o).0.chars().collect();
    let first: String = body.iter().take(o.k).collect();
    let last: String = body[body.len().saturating_sub(o.k)..].iter().collect();
    let mut out = vec![l.text.clone()];
    out.extend(l.headers.iter().map(|h| format!("{h}\n{first}")));
    out.extend(l.footers.iter().map(|f| format!("{last}\n{f}")));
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
        common: Vec::new(),
        same_files: Vec::new(),
        skipped: Vec::new(),
        handouts: Vec::new(),
        handouts_skipped: Vec::new(),
        ignored: 0,
    };
    let letters = |s: &String| simdoc::normalize(s, &opts.compare).0.chars().count();
    let read = |data: Result<Cow<[u8]>, LoadError>| input::load(&data?);
    let mut budget = MAX_UNPACKED;
    for Unpacked { name, data } in files(handouts, &mut budget, &mut c.ignored) {
        match read(data).map(|l| (l.headers.iter().chain(&l.footers).chain([&l.text]).map(letters).sum(), l)) {
            Ok((0, _)) => c.handouts_skipped.push(Skipped { name, error: LoadError::Empty }),
            Ok((chars, l)) => {
                left_out(&l, &opts.compare).iter().for_each(|t| c.corpus.exclude(t));
                c.handouts.push(Handout { name, format: l.format, chars, unread: l.unread });
            }
            Err(error) => c.handouts_skipped.push(Skipped { name, error }),
        }
    }
    let given = files(inputs, &mut budget, &mut c.ignored);
    c.same_files = same_files(&given);
    let group: BTreeMap<String, usize> =
        c.same_files.iter().enumerate().flat_map(|(i, g)| g.iter().map(move |n| (n.clone(), i))).collect();
    for Unpacked { name, data } in given {
        match read(data) {
            Ok(l) if letters(&l.text) == 0 => c.skipped.push(Skipped { name, error: LoadError::Empty }),
            Ok(l) => {
                c.corpus.add(&name, &l.text);
                c.docs.push(Doc {
                    same: group.get(&name).copied(),
                    name,
                    format: l.format,
                    encoding: l.encoding,
                    warnings: l.warnings,
                    unread: l.unread,
                    pictures: l.pictures,
                });
            }
            Err(error) => c.skipped.push(Skipped { name, error }),
        }
    }
    if let Some(n) = common::limit(c.docs.len(), opts) {
        c.common = common::take_out(&mut c.corpus, n, opts.min_shared);
    }
    c.pairs = c.corpus.pairs(opts.min_shared);
    c
}

impl Check {
    /// Whether no two files share a passage or are the same, and every file was read to its
    /// end.
    pub fn ok(&self) -> bool {
        self.pairs.is_empty()
            && self.common.is_empty()
            && self.same_files.is_empty()
            && self.skipped.is_empty()
            && self.handouts_skipped.is_empty()
            && self.docs.iter().all(|d| d.unread.is_none())
            && self.handouts.iter().all(|h| h.unread.is_none())
    }

    /// A passage many files share, as the first of them has it.
    pub fn common_text(&self, p: &Common) -> &str {
        &self.corpus.text(p.files[0])[p.at.clone()]
    }

    /// Whether the two files of a pair are the same byte for byte ([`Check::same_files`]).
    pub fn same_file(&self, p: &Pair) -> bool {
        self.docs[p.a].same.is_some() && self.docs[p.a].same == self.docs[p.b].same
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A file that would fit by itself is not called too big when the archives together are.
    #[test]
    fn archives_over_the_limit_together() {
        let mut z = zipkit::write::Writer::new();
        for name in ["01.txt", "02.txt", "03.txt"] {
            z.add_file(name.as_bytes(), &[b'x'; 40], &zipkit::write::FileOptions::default()).unwrap();
        }
        let bytes = z.finish(b"");
        let got = files(&[Input::new("3반.zip", &bytes)], &mut 100, &mut 0);
        let errors: Vec<&str> = got.iter().map(|u| u.data.as_ref().map_or_else(LoadError::id, |_| "")).collect();
        assert_eq!(errors, ["", "", "zip-too-big"]);
    }
}
