//! In-place editing that produces the same bytes as `git config`.
//!
//! [`set_multivar`] is a port of `git_config_set_multivar_in_file_gently`
//! and [`rename_section`] / [`remove_section`] / [`copy_section`] port
//! `git_config_copy_or_rename_section_in_file`. Everything you did not
//! touch (comments, blank lines, indentation, quoting, other sections) is
//! copied through byte for byte, and the parts git rewrites are rewritten
//! the way git rewrites them, including its choices of where a new variable
//! goes and when an emptied section header is dropped.
//!
//! git's section rename/remove works line by line instead of through its
//! parser and gets some files wrong (`FINDINGS.md` §1).
//! [`rename_section_parsed`] and [`remove_section_parsed`] do the same job
//! through the parser: byte-identical to git where git is right, and
//! correct where it is not.
//!
//! Inputs are whole file contents (`None` for a file that does not exist);
//! outputs are the new contents. Nothing here touches the file system.
//!
//! Two places differ from git 2.43 on purpose, both following later git:
//! a valueless variable never crashes `ValuePattern::Fixed` (git 2.43
//! dereferences NULL there; current git treats it as a match), and values
//! with a carriage return are quoted (CVE-2025-48384; git 2.43.7 and later).

use alloc::vec::Vec;

use crate::key::{Key, KeyError};
use crate::parse::{self, Dialect, EventKind, Fail, cstr, is_space};
use crate::write::{push_pair, push_section};

/// Which existing values of the key an edit applies to.
#[derive(Clone, Copy)]
pub enum ValuePattern<'a> {
    /// All of them (no `value-pattern` argument).
    Any,
    /// None of them: only add (`git config --add`).
    Nothing,
    /// Exactly this value (`--fixed-value`).
    Fixed(&'a [u8]),
    /// Your own test, for example a regular expression (git's default
    /// pattern syntax is POSIX ERE, with a leading `!` negating it).
    /// It receives `None` for a variable written without `=`.
    Custom(&'a dyn Fn(Option<&[u8]>) -> bool),
}

impl core::fmt::Debug for ValuePattern<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ValuePattern::Any => f.write_str("Any"),
            ValuePattern::Nothing => f.write_str("Nothing"),
            ValuePattern::Fixed(v) => f.debug_tuple("Fixed").field(v).finish(),
            ValuePattern::Custom(_) => f.write_str("Custom(..)"),
        }
    }
}

/// Why an edit was refused. [`EditError::exit_code`] gives the status
/// `git config` exits with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// The key is not a valid variable name (exit 1 or 2).
    Key(KeyError),
    /// The value holds a NUL byte, which a command line cannot carry.
    NulInValue,
    /// The file does not parse: git dies with `bad config line N` (exit 128).
    BadConfigLine(Fail),
    /// The file does not parse and the bad part is a section header: git
    /// says `invalid section name` and `invalid config file` (exit 3).
    InvalidFile(Fail),
    /// Unset found no match, or set found more than one match without
    /// `multi_replace` (exit 5).
    NothingSet,
    /// `rename_section` / `copy_section` to a name that is empty or has a
    /// byte other than ASCII letters, digits and `-` before its first dot
    /// (exit 255).
    InvalidSectionName,
    /// No section header matched the old name (`no such section`, exit 128).
    NoSuchSection,
    /// A line is 512 KiB or longer; git refuses to rewrite the file
    /// (exit 255).
    LineTooLong {
        /// 1-based line number.
        line: usize,
    },
}

impl EditError {
    /// The exit status of the corresponding `git config` command.
    pub fn exit_code(&self) -> i32 {
        match self {
            EditError::Key(k) => k.exit_code(),
            EditError::NulInValue => 128,
            EditError::BadConfigLine(_) => 128,
            EditError::InvalidFile(_) => 3,
            EditError::NothingSet => 5,
            EditError::InvalidSectionName => 255,
            EditError::NoSuchSection => 128,
            EditError::LineTooLong { .. } => 255,
        }
    }
}

impl core::fmt::Display for EditError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            EditError::Key(k) => write!(f, "{k}"),
            EditError::NulInValue => f.write_str("value contains a NUL byte"),
            EditError::BadConfigLine(e) => write!(f, "bad config line {}", e.line),
            EditError::InvalidFile(e) => {
                write!(
                    f,
                    "invalid config file (bad section header, line {})",
                    e.line
                )
            }
            EditError::NothingSet => f.write_str("nothing set: no match, or several matches"),
            EditError::InvalidSectionName => f.write_str("invalid section name"),
            EditError::NoSuchSection => f.write_str("no such section"),
            EditError::LineTooLong { line } => write!(f, "overly long line {line}"),
        }
    }
}

/// `git config [--file F] <key> <value>`: set a single-valued variable.
/// Refuses (with [`EditError::NothingSet`]) when the key already has several
/// values.
pub fn set(
    contents: Option<&[u8]>,
    key: impl AsRef<[u8]>,
    value: &[u8],
) -> Result<Vec<u8>, EditError> {
    set_multivar(
        contents,
        key,
        Some(value),
        ValuePattern::Any,
        false,
        Dialect::default(),
    )
}

/// `git config --add <key> <value>`: append one more value.
pub fn add(
    contents: Option<&[u8]>,
    key: impl AsRef<[u8]>,
    value: &[u8],
) -> Result<Vec<u8>, EditError> {
    set_multivar(
        contents,
        key,
        Some(value),
        ValuePattern::Nothing,
        false,
        Dialect::default(),
    )
}

/// `git config --replace-all <key> <value> [<pattern>]`: replace every
/// matching value with one.
pub fn replace_all(
    contents: Option<&[u8]>,
    key: impl AsRef<[u8]>,
    value: &[u8],
    pattern: ValuePattern<'_>,
) -> Result<Vec<u8>, EditError> {
    set_multivar(
        contents,
        key,
        Some(value),
        pattern,
        true,
        Dialect::default(),
    )
}

/// `git config --unset <key> [<pattern>]`: remove the single matching value.
pub fn unset(
    contents: Option<&[u8]>,
    key: impl AsRef<[u8]>,
    pattern: ValuePattern<'_>,
) -> Result<Vec<u8>, EditError> {
    set_multivar(contents, key, None, pattern, false, Dialect::default())
}

/// `git config --unset-all <key> [<pattern>]`: remove every matching value.
pub fn unset_all(
    contents: Option<&[u8]>,
    key: impl AsRef<[u8]>,
    pattern: ValuePattern<'_>,
) -> Result<Vec<u8>, EditError> {
    set_multivar(contents, key, None, pattern, true, Dialect::default())
}

#[derive(Clone, Copy)]
struct Parsed {
    begin: usize,
    end: usize,
    kind: EventKind,
    is_keys_section: bool,
}

struct Store<'p> {
    key: Vec<u8>,
    baselen: usize,
    pattern: ValuePattern<'p>,
    multi_replace: bool,
    parsed: Vec<Parsed>,
    seen: Vec<usize>,
    seen_nr: usize,
    seen_alloc: bool,
    key_seen: bool,
    section_seen: bool,
    is_keys_section: bool,
    /// git 2.43 would have called strcmp(fixed_value, NULL) here.
    null_fixed_compare: bool,
}

impl Store<'_> {
    /// `ALLOC_GROW(store->seen, store->seen_nr + 1, ...)` then
    /// `store->seen[store->seen_nr] = v`.
    fn put_seen(&mut self, v: usize) {
        self.seen_alloc = true;
        if self.seen.len() <= self.seen_nr {
            self.seen.resize(self.seen_nr + 1, 0);
        }
        self.seen[self.seen_nr] = v;
    }

    fn matches(&mut self, key: &[u8], value: Option<&[u8]>) -> bool {
        if key != self.key.as_slice() {
            return false;
        }
        match self.pattern {
            ValuePattern::Fixed(f) => match value {
                Some(v) => cstr(f) == v,
                None => {
                    self.null_fixed_compare = true;
                    true
                }
            },
            ValuePattern::Any => true,
            ValuePattern::Nothing => false,
            ValuePattern::Custom(test) => test(value),
        }
    }

    /// `store_aux_event`.
    fn event(&mut self, e: &parse::Event) {
        let mut p = Parsed {
            begin: e.begin,
            end: e.end,
            kind: e.kind,
            is_keys_section: false,
        };
        if e.kind == EventKind::Section {
            let n = self.baselen;
            let var = &e.var;
            let same_len = var.len().wrapping_sub(1) == n;
            let eq = same_len
                && if e.plain_header {
                    c_strncasecmp(var, &self.key, n)
                } else {
                    c_strncmp(var, &self.key, n)
                };
            self.is_keys_section = eq;
            p.is_keys_section = eq;
            if eq {
                self.section_seen = true;
                let idx = self.parsed.len();
                self.put_seen(idx);
            }
        }
        self.parsed.push(p);
    }

    /// `store_aux` (the per-variable callback).
    fn entry(&mut self, var: &[u8], value: Option<&[u8]>) {
        let key = cstr(var);
        let value = value.map(cstr);
        let parsed_nr = self.parsed.len();
        if self.key_seen {
            if self.matches(key, value) {
                self.put_seen(parsed_nr);
                self.seen_nr += 1;
            }
        } else if self.is_keys_section {
            self.put_seen(parsed_nr);
            self.section_seen = true;
            if self.matches(key, value) {
                self.seen_nr += 1;
                self.key_seen = true;
            }
        }
    }

    /// `maybe_remove_section`.
    fn maybe_remove_section(
        &self,
        begin_offset: &mut usize,
        end_offset: &mut usize,
        seen_ptr: &mut usize,
    ) {
        let mut seen = *seen_ptr;
        let mut section_seen = false;
        let mut i = self.seen[seen];
        while i > 0 {
            let p = self.parsed[i - 1];
            match p.kind {
                EventKind::Comment => return,
                EventKind::Entry => {
                    if !section_seen {
                        return;
                    }
                    break;
                }
                EventKind::Section => {
                    if !p.is_keys_section {
                        break;
                    }
                    section_seen = true;
                }
                EventKind::Whitespace => {}
            }
            i -= 1;
        }
        let begin = self.parsed[i].begin;

        let mut i = self.seen[seen] + 1;
        while i < self.parsed.len() {
            let p = self.parsed[i];
            match p.kind {
                EventKind::Comment => return,
                EventKind::Section => {
                    if !p.is_keys_section {
                        break;
                    }
                }
                EventKind::Entry => {
                    seen += 1;
                    if !(seen < self.seen_nr && i == self.seen[seen]) {
                        return;
                    }
                }
                EventKind::Whitespace => {}
            }
            i += 1;
        }
        *seen_ptr = seen;
        *begin_offset = begin;
        *end_offset = if i < self.parsed.len() {
            self.parsed[i].begin
        } else {
            self.parsed[self.parsed.len() - 1].end
        };
    }
}

/// C `strncmp(a, b, n) == 0` with both sides NUL-terminated at their ends
/// (and at any embedded NUL).
fn c_strncmp(a: &[u8], b: &[u8], n: usize) -> bool {
    for i in 0..n {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return false;
        }
        if x == 0 {
            return true;
        }
    }
    true
}

fn c_strncasecmp(a: &[u8], b: &[u8], n: usize) -> bool {
    for i in 0..n {
        let x = a.get(i).copied().unwrap_or(0).to_ascii_lowercase();
        let y = b.get(i).copied().unwrap_or(0).to_ascii_lowercase();
        if x != y {
            return false;
        }
        if x == 0 {
            return true;
        }
    }
    true
}

fn write_section_and_pair(
    out: &mut Vec<u8>,
    key: &[u8],
    baselen: usize,
    value: &[u8],
    section: bool,
) {
    if section {
        push_section(out, &key[..baselen]);
    }
    push_pair(out, &key[baselen + 1..], value);
}

/// The general form behind [`set`], [`add`], [`replace_all`], [`unset`] and
/// [`unset_all`]: `git_config_set_multivar_in_file_gently`.
///
/// - `value: None` removes; `Some` sets.
/// - `pattern` selects which existing values count as matches.
/// - `multi_replace` replaces (or removes) all matches instead of
///   requiring at most one.
///
/// Like git, a new section header and variable name are spelled as you
/// gave them in `key` (`Core.Bare` writes `[Core]` and `Bare = ...`), while
/// matching against existing variables is case-insensitive for the section
/// and the name.
pub fn set_multivar(
    contents: Option<&[u8]>,
    key: impl AsRef<[u8]>,
    value: Option<&[u8]>,
    pattern: ValuePattern<'_>,
    multi_replace: bool,
    dialect: Dialect,
) -> Result<Vec<u8>, EditError> {
    let mut crash = false;
    set_multivar_impl(
        contents,
        key.as_ref(),
        value,
        pattern,
        multi_replace,
        dialect,
        &mut crash,
    )
}

/// [`set_multivar`], also reporting whether git 2.43.x would have crashed
/// (NULL dereference comparing `--fixed-value` with a valueless variable).
/// For the differential tests.
#[doc(hidden)]
pub fn set_multivar_git243(
    contents: Option<&[u8]>,
    key: impl AsRef<[u8]>,
    value: Option<&[u8]>,
    pattern: ValuePattern<'_>,
    multi_replace: bool,
    dialect: Dialect,
) -> (Result<Vec<u8>, EditError>, bool) {
    let mut crash = false;
    let r = set_multivar_impl(
        contents,
        key.as_ref(),
        value,
        pattern,
        multi_replace,
        dialect,
        &mut crash,
    );
    (r, crash)
}

fn set_multivar_impl(
    contents: Option<&[u8]>,
    raw_key: &[u8],
    value: Option<&[u8]>,
    pattern: ValuePattern<'_>,
    multi_replace: bool,
    dialect: Dialect,
    crash: &mut bool,
) -> Result<Vec<u8>, EditError> {
    let parsed_key = Key::parse(raw_key).map_err(EditError::Key)?;
    let baselen = parsed_key.baselen();
    if let Some(v) = value {
        if v.contains(&0) {
            return Err(EditError::NulInValue);
        }
    }

    let contents = match contents {
        None => {
            let Some(v) = value else {
                return Err(EditError::NothingSet);
            };
            let mut out = Vec::new();
            write_section_and_pair(&mut out, raw_key, baselen, v, true);
            return Ok(out);
        }
        Some(c) => c,
    };

    let (doc, result) = parse::parse_doc(contents, dialect);

    let mut store = Store {
        key: parsed_key.as_bytes().to_vec(),
        baselen,
        pattern,
        multi_replace,
        parsed: Vec::with_capacity(doc.events.len()),
        seen: Vec::new(),
        seen_nr: 0,
        seen_alloc: false,
        key_seen: false,
        section_seen: false,
        is_keys_section: false,
        null_fixed_compare: false,
    };
    // Replay the callbacks in the order git made them: a variable's
    // callback runs before its own Entry event is flushed.
    let mut entries = doc.entries.iter().peekable();
    for k in 0..=doc.events.len() {
        while let Some(e) = entries.peek() {
            if e.event != k {
                break;
            }
            store.entry(&e.var, e.value.as_deref());
            entries.next();
        }
        if k < doc.events.len() {
            store.event(&doc.events[k]);
        }
    }
    *crash = store.null_fixed_compare;
    if let Err(fail) = result {
        return Err(if doc.bad_section_flush {
            EditError::InvalidFile(fail)
        } else {
            EditError::BadConfigLine(fail)
        });
    }

    if (store.seen_nr == 0 && value.is_none()) || (store.seen_nr > 1 && !store.multi_replace) {
        return Err(EditError::NothingSet);
    }

    // git pre-sets parsed[0].end = 0 so that an empty file works.
    let parsed_end = |s: &Store<'_>, j: usize| s.parsed.get(j).map_or(0, |p| p.end);

    if store.seen_nr == 0 {
        if !store.seen_alloc {
            let n = store.parsed.len();
            store.seen_nr = 0;
            store.put_seen(n - usize::from(n != 0));
        }
        store.seen_nr = 1;
    }

    let len = contents.len();
    let mut out = Vec::with_capacity(len + 64);
    let mut copy_begin = 0usize;
    let mut i = 0usize;
    while i < store.seen_nr {
        let j = store.seen[i];
        let mut copy_end;
        let replace_end;
        if !store.key_seen {
            copy_end = parsed_end(&store, j);
            if copy_end > 0
                && copy_end < len
                && contents[copy_end - 1] != b'\n'
                && contents[copy_end] == b'\n'
            {
                copy_end += 1;
            }
            replace_end = copy_end;
        } else {
            let mut r_end = store.parsed[j].end;
            copy_end = store.parsed[j].begin;
            if value.is_none() {
                store.maybe_remove_section(&mut copy_end, &mut r_end, &mut i);
            }
            replace_end = r_end;
            while copy_end > 0 {
                let c = contents[copy_end - 1];
                if is_space(c) && c != b'\n' {
                    copy_end -= 1;
                } else {
                    break;
                }
            }
        }
        let new_line = copy_end > 0 && contents[copy_end - 1] != b'\n';
        if copy_end > copy_begin {
            out.extend_from_slice(&contents[copy_begin..copy_end]);
            if new_line {
                out.push(b'\n');
            }
        }
        copy_begin = replace_end;
        i += 1;
    }

    if let Some(v) = value {
        write_section_and_pair(&mut out, raw_key, baselen, v, !store.section_seen);
    }
    if copy_begin < len {
        out.extend_from_slice(&contents[copy_begin..]);
    }
    Ok(out)
}

/// git's `GIT_CONFIG_MAX_LINE_LEN`.
const MAX_LINE_LEN: usize = 512 * 1024;

/// What git 2.43 leaves in the file after a section rename or removal that
/// matched nothing: git has already rewritten the file and commits the
/// rewrite before reporting "no such section", so each line holding a NUL
/// byte is cut at the NUL (its line feed included). For the differential
/// tests; [`rename_section`] and [`remove_section`] do not modify anything
/// when they fail.
#[doc(hidden)]
pub fn git_rewrite_unmatched(contents: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(contents.len());
    for line in contents.split_inclusive(|&c| c == b'\n') {
        out.extend_from_slice(cstr(line));
    }
    out
}

/// `section_name_is_ok`.
fn section_name_is_ok(name: &[u8]) -> bool {
    if name.is_empty() {
        return false;
    }
    for &c in name {
        if c == b'.' {
            break;
        }
        if c != b'-' && !c.is_ascii_alphanumeric() {
            return false;
        }
    }
    true
}

/// `section_name_match`: does the header at the start of `buf` name
/// `name`? Returns the length of the header plus the whitespace after it,
/// or 0. Note that the comparison is case-sensitive, unlike the parser.
fn section_name_match(buf: &[u8], name: &[u8]) -> usize {
    let b = |i: usize| buf.get(i).copied().unwrap_or(0);
    let n = |j: usize| name.get(j).copied().unwrap_or(0);
    let mut j = 0usize;
    let mut dot = false;
    if b(0) != b'[' {
        return 0;
    }
    let mut i = 1usize;
    while b(i) != 0 && b(i) != b']' {
        if !dot && is_space(b(i)) {
            dot = true;
            let nj = n(j);
            j += 1;
            if nj != b'.' {
                break;
            }
            i += 1;
            while is_space(b(i)) {
                i += 1;
            }
            if b(i) != b'"' {
                break;
            }
            i += 1;
            continue;
        }
        if b(i) == b'\\' && dot {
            i += 1;
        } else if b(i) == b'"' && dot {
            i += 1;
            while is_space(b(i)) {
                i += 1;
            }
            break;
        }
        let nj = n(j);
        j += 1;
        if b(i) != nj {
            break;
        }
        i += 1;
    }
    if b(i) == b']' && n(j) == 0 {
        i += 1;
        while b(i) != 0 && is_space(b(i)) {
            i += 1;
        }
        return i;
    }
    0
}

/// `git config --rename-section <old> <new>`.
///
/// This is git's line-based rewrite, not a parse: a line whose first
/// non-blank byte is `[` is taken as a header, the old name is compared
/// case-sensitively, and a line holding a NUL byte is cut at the NUL. Those
/// are git's behaviours; see `FINDINGS.md` for where they disagree with the
/// parser, [`crate::lint`] to detect such files, and
/// [`rename_section_parsed`] / [`remove_section_parsed`] for versions that
/// use the parser.
pub fn rename_section(
    contents: Option<&[u8]>,
    old: impl AsRef<[u8]>,
    new: impl AsRef<[u8]>,
) -> Result<Vec<u8>, EditError> {
    copy_or_rename(contents, old.as_ref(), Some(new.as_ref()), false)
}

/// `git config --remove-section <name>`.
pub fn remove_section(
    contents: Option<&[u8]>,
    name: impl AsRef<[u8]>,
) -> Result<Vec<u8>, EditError> {
    copy_or_rename(contents, name.as_ref(), None, false)
}

/// git's `git_config_copy_section_in_file` (`git branch --copy` uses it):
/// keep `<old>` and append a copy of its lines under `<new>`.
pub fn copy_section(
    contents: Option<&[u8]>,
    old: impl AsRef<[u8]>,
    new: impl AsRef<[u8]>,
) -> Result<Vec<u8>, EditError> {
    copy_or_rename(contents, old.as_ref(), Some(new.as_ref()), true)
}

fn copy_or_rename(
    contents: Option<&[u8]>,
    old: &[u8],
    new: Option<&[u8]>,
    copy: bool,
) -> Result<Vec<u8>, EditError> {
    if let Some(n) = new {
        if !section_name_is_ok(cstr(n)) {
            return Err(EditError::InvalidSectionName);
        }
    }
    let old = cstr(old);
    let new = new.map(cstr);
    let Some(contents) = contents else {
        // No file: nothing renamed, and `git config` reports that.
        return Err(EditError::NoSuchSection);
    };
    let mut out = Vec::with_capacity(contents.len() + 32);
    let mut copystr: Vec<u8> = Vec::new();
    let mut count = 0usize;
    let mut remove = false;
    let mut line_nr = 0usize;
    let mut rest = contents;
    while !rest.is_empty() {
        let line_len = rest
            .iter()
            .position(|&c| c == b'\n')
            .map_or(rest.len(), |p| p + 1);
        let (line, tail) = rest.split_at(line_len);
        rest = tail;
        line_nr += 1;
        if line.len() >= MAX_LINE_LEN {
            return Err(EditError::LineTooLong { line: line_nr });
        }
        // git works on the C string: everything after a NUL is lost.
        let buf = cstr(line);
        let mut output: Vec<u8> = buf.to_vec();
        let mut is_section = false;
        let mut i = 0;
        while i < buf.len() && is_space(buf[i]) {
            i += 1;
        }
        if buf.get(i) == Some(&b'[') {
            is_section = true;
            if !copystr.is_empty() {
                out.extend_from_slice(&copystr);
                copystr.clear();
            }
            let offset = section_name_match(&buf[i..], old);
            if offset > 0 {
                count += 1;
                let Some(new) = new else {
                    remove = true;
                    continue;
                };
                let mut header = Vec::new();
                push_section(&mut header, new);
                if !copy {
                    out.extend_from_slice(&header);
                    let after = &buf[offset + i..];
                    output.clear();
                    if !after.is_empty() {
                        output.push(b'\t');
                        output.extend_from_slice(after);
                    }
                } else {
                    copystr = header;
                }
            }
            remove = false;
        }
        if remove {
            continue;
        }
        if !is_section && !copystr.is_empty() {
            copystr.extend_from_slice(&output);
        }
        out.extend_from_slice(&output);
    }
    if !copystr.is_empty() {
        out.extend_from_slice(&copystr);
    }
    if count == 0 {
        return Err(EditError::NoSuchSection);
    }
    Ok(out)
}

/// The base (`section` or `section.subsection`) a name refers to, the way
/// the parser spells it: section lower-cased, the rest kept.
fn canonical_base(name: &[u8]) -> Vec<u8> {
    let dot = name.iter().position(|&c| c == b'.').unwrap_or(name.len());
    let mut out: Vec<u8> = name[..dot].iter().map(u8::to_ascii_lowercase).collect();
    out.extend_from_slice(&name[dot..]);
    out
}

/// A section header as the parser found it.
struct Header {
    /// `[` offset.
    begin: usize,
    /// Just past `]`.
    end: usize,
    /// Only whitespace between the start of the line and `[`.
    line_start: Option<usize>,
    /// `cs->var` without the final dot.
    base: Vec<u8>,
}

fn headers(contents: &[u8]) -> Result<Vec<Header>, EditError> {
    let (doc, result) = parse::parse_doc(contents, Dialect::default());
    if let Err(fail) = result {
        return Err(EditError::BadConfigLine(fail));
    }
    let mut out = Vec::new();
    for ev in doc.events.iter().filter(|e| e.kind == EventKind::Section) {
        let ls = contents[..ev.begin]
            .iter()
            .rposition(|&c| c == b'\n')
            .map_or(0, |p| p + 1);
        let at_line_start = contents[ls..ev.begin].iter().all(|&c| is_space(c));
        // The event runs to the next event; the header itself ends at `]`.
        let end = ev.begin
            + contents[ev.begin..ev.end]
                .iter()
                .rposition(|&c| c == b']')
                .map_or(ev.end - ev.begin, |p| p + 1);
        out.push(Header {
            begin: ev.begin,
            end,
            line_start: at_line_start.then_some(ls),
            base: ev.var[..ev.var.len() - 1].to_vec(),
        });
    }
    Ok(out)
}

/// `git config --remove-section`, done with git's parser instead of git's
/// line scanner.
///
/// Removes every section whose header the parser reads as `name` (section
/// part in any case, subsection exact, the deprecated `[section.sub]` form
/// lower-cased): the header line and everything up to the next real header,
/// comments and blank lines included. On a file where
/// [`crate::lint::lint`] reports no `SectionScanner`, `NulByte`,
/// `HeaderCase` or `ByteOrderMark` and `name` has a lower-case section part,
/// the result is byte for byte what [`remove_section`] (and git) produce.
/// On the other files it removes exactly the variables of that section and
/// nothing else, where git breaks the file (`FINDINGS.md` §1).
///
/// ```
/// let text = b"[alias]\n\tsw = \"!f() { \\\n\t\t[ -z \\\"$1\\\" ] && exit 1; \\\n\t}; f\"\n[user]\n\tname = Ada\n";
/// let out = gitconfig::edit::remove_section_parsed(Some(text), "alias").unwrap();
/// assert_eq!(out, b"[user]\n\tname = Ada\n");
/// ```
pub fn remove_section_parsed(
    contents: Option<&[u8]>,
    name: impl AsRef<[u8]>,
) -> Result<Vec<u8>, EditError> {
    let Some(contents) = contents else {
        return Err(EditError::NoSuchSection);
    };
    let want = canonical_base(name.as_ref());
    let hs = headers(contents)?;
    let mut out = Vec::with_capacity(contents.len());
    let mut copy_from = 0usize;
    let mut count = 0usize;
    for (i, h) in hs.iter().enumerate() {
        if h.base != want {
            continue;
        }
        count += 1;
        let start = h.line_start.unwrap_or(h.begin);
        let stop = match hs.get(i + 1) {
            Some(next) => next.line_start.unwrap_or(next.begin),
            None => contents.len(),
        };
        out.extend_from_slice(&contents[copy_from..start.max(copy_from)]);
        // A header that shared its line with the previous one leaves that
        // line without its end.
        if h.line_start.is_none()
            && stop < contents.len()
            && hs.get(i + 1).is_some_and(|n| n.line_start.is_some())
        {
            out.push(b'\n');
        }
        copy_from = copy_from.max(stop);
    }
    if count == 0 {
        return Err(EditError::NoSuchSection);
    }
    out.extend_from_slice(&contents[copy_from..]);
    Ok(out)
}

/// `git config --rename-section`, done with git's parser instead of git's
/// line scanner. Same matching and the same guarantee as
/// [`remove_section_parsed`]: byte-identical to git on files without
/// scanner hazards, and on the others it renames exactly the sections the
/// parser sees, touching no value.
///
/// Like git, a header at the start of its line is rewritten as the new
/// header on a line of its own (indentation dropped) and anything after it
/// on the same line moves to the next line behind a tab.
pub fn rename_section_parsed(
    contents: Option<&[u8]>,
    old: impl AsRef<[u8]>,
    new: impl AsRef<[u8]>,
) -> Result<Vec<u8>, EditError> {
    let new = new.as_ref();
    if !section_name_is_ok(cstr(new)) {
        return Err(EditError::InvalidSectionName);
    }
    let Some(contents) = contents else {
        return Err(EditError::NoSuchSection);
    };
    let want = canonical_base(old.as_ref());
    let mut header = Vec::new();
    push_section(&mut header, cstr(new));
    let hs = headers(contents)?;
    let mut out = Vec::with_capacity(contents.len() + 32);
    let mut copy_from = 0usize;
    let mut count = 0usize;
    for h in &hs {
        if h.base != want {
            continue;
        }
        count += 1;
        match h.line_start {
            Some(ls) => {
                out.extend_from_slice(&contents[copy_from..ls]);
                out.extend_from_slice(&header);
                let line_end = contents[h.end..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .map_or(contents.len(), |p| h.end + p + 1);
                let mut r = h.end;
                while r < line_end && is_space(contents[r]) {
                    r += 1;
                }
                if r < line_end {
                    out.push(b'\t');
                    out.extend_from_slice(&contents[r..line_end]);
                }
                copy_from = line_end;
            }
            None => {
                out.extend_from_slice(&contents[copy_from..h.begin]);
                out.extend_from_slice(&header[..header.len() - 1]);
                copy_from = h.end;
            }
        }
    }
    if count == 0 {
        return Err(EditError::NoSuchSection);
    }
    out.extend_from_slice(&contents[copy_from..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_match() {
        assert_eq!(section_name_match(b"[core]\n", b"core"), 7);
        assert_eq!(section_name_match(b"[core] x\n", b"core"), 7);
        assert_eq!(section_name_match(b"[Core]\n", b"core"), 0);
        assert_eq!(section_name_match(b"[a \"b\"]\n", b"a.b"), 8);
        assert_eq!(section_name_match(b"[a.b]\n", b"a.b"), 6);
        assert_eq!(section_name_match(b"[a \"b\\\"c\"]", b"a.b\"c"), 10);
    }
}
