//! # gitconfig: git's config format, byte for byte
//!
//! A reader, writer and in-place editor for `.gitconfig`, `.git/config`,
//! `.gitmodules` and every other file in git's config syntax, that agree with
//! the `git` binary:
//!
//! - [`parse`] accepts exactly the files git accepts, gives the same
//!   `key -> values` list in the same order (what `git config --list` prints)
//!   and, for a file git rejects, the same `bad config line N`.
//! - [`value`] reads booleans and integers like `git config --type=bool|int`,
//!   and [`color`] reads color values like `--type=color`.
//! - [`edit`] makes the changes `git config <key> <value>`, `--add`,
//!   `--unset`, `--replace-all`, `--rename-section` and `--remove-section`
//!   make, producing the same bytes, so comments and layout survive.
//! - [`write::write_canonical`] serializes entries so git reads them back
//!   unchanged.
//! - [`write::write_portable`] writes entries so that libgit2, gix-config,
//!   dulwich, GitPython and go-git all read the values git reads.
//! - [`include::load`] follows `include.path` and `includeIf` like
//!   `git config --includes`, with [`wildmatch`] as git's matcher.
//! - [`Config::get_urlmatch`] answers `http.<url>.*` lookups like
//!   `git config --get-urlmatch`, with [`urlmatch::Url`] as git's URL
//!   normalization.
//! - [`remote::remote`] gives a remote's fetch and push URLs with
//!   `insteadOf` rewriting, and [`credential::settings`] the credential
//!   helpers git runs for a URL, in order, as git computes them.
//! - [`ident::Identity`] gives the author and committer `git commit`
//!   writes, from `user.*`, `author.*` and `committer.*`, or why it dies.
//!
//! ```
//! let text = b"[core]\n\tbare = false\n\teditor = \"vim -f\" ; quoted\n\
//!              [remote \"origin\"]\n\turl = https://example.com/r.git\n\
//!              \tfetch = +refs/heads/*:refs/remotes/origin/*\n";
//! let cfg = gitconfig::parse(text).unwrap();
//! assert_eq!(cfg.get_bool("core.bare"), Some(Ok(false)));
//! assert_eq!(cfg.get("Core.Editor").unwrap().value(), Some(&b"vim -f"[..]));
//! assert_eq!(cfg.get("remote.origin.url").unwrap().line(), 5);
//!
//! let edited = gitconfig::edit::set(Some(text), "core.bare", b"true").unwrap();
//! assert!(edited.starts_with(b"[core]\n\tbare = true\n\teditor = \"vim -f\" ; quoted\n"));
//! ```
//!
//! Why not a generic INI parser: git's format has its own rules for line
//! continuation, quoting inside values, escapes, inline comments, case
//! (section and name are case-insensitive, subsections are not) and
//! whitespace, and each of them is a place where other readers silently
//! return different values (see `FINDINGS.md`). This crate is a line-by-line
//! port of git's tokenizer instead of a re-derivation, and its `make verify`
//! replays a recorded differential run against git over a generated corpus.
//!
//! `no_std` + `alloc`, no dependencies, no `unsafe`.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod color;
pub mod credential;
pub mod edit;
pub mod fix;
pub mod ident;
pub mod include;
mod key;
pub mod lint;
mod parse;
pub mod remote;
pub mod urlmatch;
pub mod value;
pub mod wildmatch;
pub mod write;

pub use key::{Key, KeyError};
pub use parse::{Dialect, EventKind, Fail, Reason};

use alloc::vec::Vec;
use core::ops::Range;

use key::split3;
use parse::cstr;

/// One variable assignment, as git's config callback sees it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    key: Vec<u8>,
    value: Option<Vec<u8>>,
    line: usize,
    span: Range<usize>,
}

impl Entry {
    /// The canonical name, as `git config --list` prints it: section and
    /// name lower-cased, subsection kept, joined with dots.
    ///
    /// Like git, this is a C string: if the subsection held a NUL byte,
    /// the name stops there.
    pub fn key(&self) -> &[u8] {
        &self.key
    }

    /// The section (lower-cased). Empty for a variable that comes before
    /// any section header.
    pub fn section(&self) -> &[u8] {
        split3(&self.key).0
    }

    /// The subsection, case kept, if the header had one (`[remote "x"]`) or
    /// used the deprecated `[section.subsection]` form (lower-cased then).
    pub fn subsection(&self) -> Option<&[u8]> {
        split3(&self.key).1
    }

    /// The variable name (lower-cased).
    pub fn name(&self) -> &[u8] {
        split3(&self.key).2
    }

    /// The value after unquoting and unescaping, or `None` for a variable
    /// written without `=` (which means "true" to booleans). Like git, the
    /// value stops at a NUL byte.
    pub fn value(&self) -> Option<&[u8]> {
        self.value.as_deref()
    }

    /// The value as UTF-8 text, if it is valid UTF-8.
    pub fn value_str(&self) -> Option<&str> {
        self.value().and_then(|v| core::str::from_utf8(v).ok())
    }

    /// git's line number for this entry: the line on which it *ends* (a
    /// value continued with `\` over three lines reports the third).
    pub fn line(&self) -> usize {
        self.line
    }

    /// Byte range in the input, from the first byte of the name up to the
    /// start of whatever follows the entry (normally just past its line
    /// end). This is the range git's editor replaces.
    pub fn span(&self) -> Range<usize> {
        self.span.clone()
    }

    /// `--type=bool`.
    pub fn as_bool(&self) -> Result<bool, value::BoolError> {
        value::boolean(self.value())
    }

    /// `--type=int` (64-bit, `k`/`m`/`g` units).
    pub fn as_int(&self) -> Result<i64, value::NumError> {
        value::int64(self.value())
    }
}

/// A parsed config file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    entries: Vec<Entry>,
    dialect: Dialect,
}

/// A file git refuses to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    fail: Fail,
    before: Vec<Entry>,
}

impl Error {
    /// The line number git reports (`fatal: bad config line N in file F`).
    pub fn line(&self) -> usize {
        self.fail.line
    }

    /// Byte offset just past where git stopped reading.
    pub fn offset(&self) -> usize {
        self.fail.offset
    }

    /// What is wrong (git does not say; this is for diagnostics).
    pub fn reason(&self) -> Reason {
        self.fail.reason
    }

    /// The low-level failure record.
    pub fn fail(&self) -> Fail {
        self.fail
    }

    /// Entries git had already delivered (and `git config --list` had
    /// already printed) when it hit the error.
    pub fn entries_before(&self) -> &[Entry] {
        &self.before
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "bad config line {} ({:?})",
            self.fail.line, self.fail.reason
        )
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

fn build_entries(doc: &parse::Doc, len: usize) -> Vec<Entry> {
    doc.entries
        .iter()
        .map(|e| {
            let span = match doc.events.get(e.event) {
                Some(ev) => ev.begin..ev.end,
                // Not flushed (the parse failed right after it).
                None => 0..len,
            };
            Entry {
                key: cstr(&e.var).to_vec(),
                value: e.value.as_deref().map(|v| cstr(v).to_vec()),
                line: e.line,
                span,
            }
        })
        .collect()
}

/// Parse with the current git rules ([`Dialect::Git245`]).
pub fn parse(input: &[u8]) -> Result<Config, Error> {
    parse_with(input, Dialect::default())
}

/// Parse following a given git release's value whitespace rule.
pub fn parse_with(input: &[u8], dialect: Dialect) -> Result<Config, Error> {
    let (doc, result) = parse::parse_doc(input, dialect);
    let entries = build_entries(&doc, input.len());
    match result {
        Ok(()) => Ok(Config { entries, dialect }),
        Err(fail) => Err(Error {
            fail,
            before: entries,
        }),
    }
}

/// Exactly what `git config --file F --list` writes to standard output for
/// a file with these contents (`-z` form when `nul` is true), plus the error
/// git dies with, if any. On error, git has already printed the entries
/// before the bad line, and so does this.
pub fn list(input: &[u8], dialect: Dialect, nul: bool) -> (Vec<u8>, Result<(), Error>) {
    match parse_with(input, dialect) {
        Ok(cfg) => (cfg.list(nul), Ok(())),
        Err(e) => (list_entries(&e.before, nul), Err(e)),
    }
}

fn list_entries(entries: &[Entry], nul: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for e in entries {
        push_listed(&mut out, e, nul);
    }
    out
}

pub(crate) fn push_listed(out: &mut Vec<u8>, e: &Entry, nul: bool) {
    out.extend_from_slice(&e.key);
    match &e.value {
        Some(v) => {
            out.push(if nul { b'\n' } else { b'=' });
            out.extend_from_slice(v);
            out.push(if nul { 0 } else { b'\n' });
        }
        None => out.push(if nul { 0 } else { b'\n' }),
    }
}

impl Config {
    /// All entries, in file order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The dialect this was parsed with.
    pub fn dialect(&self) -> Dialect {
        self.dialect
    }

    /// `git config --list` output (`-z` form when `nul` is true).
    pub fn list(&self, nul: bool) -> Vec<u8> {
        list_entries(&self.entries, nul)
    }

    /// All entries for `key`, in file order (`git config --get-all`).
    /// The key is matched like git matches it: section and name in any
    /// case, subsection exactly. An invalid key matches nothing.
    pub fn get_all<'a>(&'a self, key: impl AsRef<[u8]>) -> impl Iterator<Item = &'a Entry> + 'a {
        let k = Key::parse(key.as_ref()).ok();
        self.entries
            .iter()
            .filter(move |e| k.as_ref().is_some_and(|k| e.key == k.as_bytes()))
    }

    /// The last entry for `key` (git's "last one wins", `git config --get`).
    pub fn get(&self, key: impl AsRef<[u8]>) -> Option<&Entry> {
        self.get_all(key).last()
    }

    /// The last value for `key` as a boolean (`git config --type=bool`).
    pub fn get_bool(&self, key: impl AsRef<[u8]>) -> Option<Result<bool, value::BoolError>> {
        self.get(key).map(Entry::as_bool)
    }

    /// The last value for `key` as a 64-bit integer (`git config --type=int`).
    pub fn get_int(&self, key: impl AsRef<[u8]>) -> Option<Result<i64, value::NumError>> {
        self.get(key).map(Entry::as_int)
    }

    /// The last value for `key` as UTF-8 text. `None` if missing, valueless
    /// or not UTF-8.
    pub fn get_str(&self, key: impl AsRef<[u8]>) -> Option<&str> {
        self.get(key).and_then(Entry::value_str)
    }

    /// Serialize with [`write::write_canonical`].
    pub fn to_canonical(&self) -> Result<Vec<u8>, write::Unrepresentable> {
        write::write_canonical(&self.entries)
    }
}
