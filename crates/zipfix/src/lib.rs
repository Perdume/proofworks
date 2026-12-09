//! # zipfix
//!
//! Fixes the names inside ZIP archives that travel between macOS and Windows
//! in Korean: names a Mac wrote as decomposed UTF-8 without the UTF-8 flag
//! (Windows shows them garbled or as separated jamo, `ㅂㅗㄱㅗㅅㅓ`), names
//! Korean Windows wrote in CP949 (garbled on a Mac), and the `__MACOSX`,
//! `._*`, `.DS_Store`, `Thumbs.db` files that come along.
//!
//! [`analyze`] reads every name the way it was most likely written and says
//! what a wrong guess shows; [`fix`] rewrites only the names (composed UTF-8
//! with the UTF-8 flag, or CP949 for old Windows tools) and copies every data
//! byte untouched; [`make`] builds a new archive from files with safe names.
//!
//! Engines: `zipkit` (archive reading and rewriting) and `hanenc` (CP949,
//! Unicode normalization, Windows name rules). This crate adds the decisions.
#![deny(unsafe_code)]

pub mod json;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use hanenc::cp949;
use hanenc::normalize::{is_nfc, nfc};
use hanenc::winname::{self, Replacement};
use std::collections::BTreeSet;
use zipkit::read::Archive;
use zipkit::rewrite::{rewrite, Edit, Host, RewriteOptions};
use zipkit::write::{dos_datetime, FileOptions, Method, Writer};

/// How a name's bytes were read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// UTF-8, and the archive says so (bit 11).
    Utf8Flag,
    /// The Info-ZIP Unicode Path field (`0x7075`) holds the UTF-8 name.
    UnicodePath,
    /// Only ASCII: every reader agrees.
    Ascii,
    /// UTF-8 without the flag (macOS Finder, Info-ZIP on Linux).
    Utf8,
    /// CP949 without the flag (Korean Windows Explorer, ALZip, old tools).
    Cp949,
    /// Neither: shown as CP437, the ZIP default.
    Cp437,
}

impl Source {
    /// Short stable id for JSON.
    pub fn id(self) -> &'static str {
        match self {
            Source::Utf8Flag => "utf8-flag",
            Source::UnicodePath => "unicode-path",
            Source::Ascii => "ascii",
            Source::Utf8 => "utf8",
            Source::Cp949 => "cp949",
            Source::Cp437 => "cp437",
        }
    }
}

/// Name encoding to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Composed (NFC) UTF-8 with the UTF-8 flag: Windows 7 and later, macOS,
    /// Linux, 7-Zip, Bandizip all read it.
    Utf8,
    /// CP949 without the flag, for old Windows tools and ALZip versions that
    /// ignore the flag. Characters CP949 lacks become a look-alike or `_`.
    Cp949,
}

/// What to fix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Name encoding to write.
    pub target: Target,
    /// Leave out `__MACOSX/`, `._*`, `.DS_Store`, `Thumbs.db`, `desktop.ini` and friends.
    pub drop_junk: bool,
    /// Make every path component a name Windows accepts.
    pub windows_safe: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { target: Target::Utf8, drop_junk: true, windows_safe: true }
    }
}

/// Why a name changed (or an entry was dropped).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    /// Decomposed Hangul (macOS) composed to NFC.
    Composed,
    /// Bytes were not UTF-8 / CP949 as the flag or a guess claimed; read another way.
    FlagWrong,
    /// Valid both as UTF-8 and as CP949; the likelier reading was taken.
    Ambiguous,
    /// macOS or Windows housekeeping file (the kind).
    Junk(&'static str),
    /// `..` components removed (the entry tried to escape the folder).
    ParentRemoved,
    /// Leading `/`, `\` or drive letter removed.
    AbsoluteRemoved,
    /// Backslashes turned into `/`.
    Backslash,
    /// A character Windows refuses was replaced.
    WindowsChar,
    /// A Windows device name (`CON`, `NUL`, ...) got a `_` in front.
    WindowsReserved,
    /// A trailing space or period was removed.
    WindowsTrailing,
    /// A component was longer than Windows allows and was shortened.
    TooLong,
    /// Another entry already had this name; numbered.
    Renumbered,
    /// A directory entry repeated another one and was dropped.
    DuplicateDir,
    /// Nothing was left of the name; dropped.
    Empty,
    /// CP949 target: characters CP949 lacks were replaced.
    Cp949Lossy(String),
}

impl Note {
    /// Stable id for JSON.
    pub fn id(&self) -> String {
        match self {
            Note::Composed => "composed".into(),
            Note::FlagWrong => "flag-wrong".into(),
            Note::Ambiguous => "ambiguous".into(),
            Note::Junk(k) => format!("junk:{k}"),
            Note::ParentRemoved => "parent-removed".into(),
            Note::AbsoluteRemoved => "absolute-removed".into(),
            Note::Backslash => "backslash".into(),
            Note::WindowsChar => "windows-char".into(),
            Note::WindowsReserved => "windows-reserved".into(),
            Note::WindowsTrailing => "windows-trailing".into(),
            Note::TooLong => "too-long".into(),
            Note::Renumbered => "renumbered".into(),
            Note::DuplicateDir => "duplicate-dir".into(),
            Note::Empty => "empty".into(),
            Note::Cp949Lossy(s) => format!("cp949-lossy:{s}"),
        }
    }
}

/// What happens to an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Name and flags stay.
    Keep,
    /// New name bytes.
    Rename,
    /// Left out.
    Drop,
}

/// One entry of the report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Index in the archive.
    pub index: usize,
    /// Name bytes as stored.
    pub raw: Vec<u8>,
    /// How they were read.
    pub source: Source,
    /// The name as read (before composing).
    pub read: String,
    /// What a reader that guesses wrong shows (Windows for macOS names,
    /// a Mac or Linux tool for CP949 names, separated jamo for decomposed
    /// names). Equal to `read` when every reader agrees.
    pub seen_elsewhere: String,
    /// The name written (or `read` when dropped).
    pub name: String,
    /// The bytes written for it.
    pub name_bytes: Vec<u8>,
    /// Keep, rename or drop.
    pub action: Action,
    /// Why.
    pub notes: Vec<Note>,
    /// A directory entry.
    pub is_dir: bool,
    /// Uncompressed size.
    pub size: u64,
    /// Encrypted (kept as is; the password still works).
    pub encrypted: bool,
}

/// What the archive looks like overall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Names as macOS Finder writes them.
    Mac,
    /// Names as Korean Windows writes them.
    Windows,
    /// Both kinds of broken names.
    Mixed,
    /// Every name already readable everywhere.
    Fine,
}

impl Origin {
    /// Stable id for JSON.
    pub fn id(self) -> &'static str {
        match self {
            Origin::Mac => "mac",
            Origin::Windows => "windows",
            Origin::Mixed => "mixed",
            Origin::Fine => "fine",
        }
    }
}

/// The analysis of a whole archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Entries in archive order.
    pub items: Vec<Item>,
    /// Overall shape.
    pub origin: Origin,
    /// Entries whose name changes.
    pub renamed: usize,
    /// Entries left out.
    pub dropped: usize,
    /// Entries whose name a wrong-guessing reader garbles.
    pub garbled: usize,
    /// Entries with decomposed (macOS) Hangul.
    pub decomposed: usize,
    /// Encrypted entries (kept; passwords keep working).
    pub encrypted: usize,
    /// Nothing to change.
    pub clean: bool,
}

// ---- reading names ------------------------------------------------------------------

/// How plausible `s` is as a Korean file name: per character, Hangul
/// (syllables and jamo) and plain ASCII score high, Latin-1 letters low,
/// the symbols, Latin Extended, IPA, Greek and Cyrillic that CP949 bytes
/// turn into when read as UTF-8 (and the reverse) score negative.
pub fn plausibility(s: &str) -> i32 {
    let mut t = 0i32;
    let mut n = 0i32;
    for c in s.chars() {
        n += 1;
        let cp = c as u32;
        t += match cp {
            0xAC00..=0xD7A3 | 0x1100..=0x11FF | 0xA960..=0xA97F | 0xD7B0..=0xD7FF => 3,
            0x3130..=0x318F => 1,
            0x30..=0x39 | 0x41..=0x5A | 0x61..=0x7A | 0x20 | 0x2E | 0x2D | 0x5F | 0x28 | 0x29 | 0x2F | 0x5B | 0x5D => 1,
            0x21..=0x7E => 0,
            0x4E00..=0x9FFF => 0,
            0xC0..=0xFF => -1,
            0xFFFD => -5,
            _ => -3,
        };
    }
    if n == 0 { 0 } else { t * 100 / n }
}

/// Decomposed Hangul shown the way Windows draws it: conjoining jamo turned
/// into their stand-alone forms, so `보고서` in NFD reads `ㅂㅗㄱㅗㅅㅓ`.
pub fn separated_jamo(s: &str) -> String {
    const L: [char; 19] =
        ['ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];
    const V: [char; 21] = [
        'ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ', 'ㅞ', 'ㅟ', 'ㅠ', 'ㅡ', 'ㅢ', 'ㅣ',
    ];
    const T: [char; 27] = [
        'ㄱ', 'ㄲ', 'ㄳ', 'ㄴ', 'ㄵ', 'ㄶ', 'ㄷ', 'ㄹ', 'ㄺ', 'ㄻ', 'ㄼ', 'ㄽ', 'ㄾ', 'ㄿ', 'ㅀ', 'ㅁ', 'ㅂ', 'ㅄ', 'ㅅ', 'ㅆ', 'ㅇ',
        'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
    ];
    s.chars()
        .map(|c| match c as u32 {
            cp @ 0x1100..=0x1112 => L[(cp - 0x1100) as usize],
            cp @ 0x1161..=0x1175 => V[(cp - 0x1161) as usize],
            cp @ 0x11A8..=0x11C2 => T[(cp - 0x11A8) as usize],
            _ => c,
        })
        .collect()
}

fn has_decomposed(s: &str) -> bool {
    s.chars().any(|c| matches!(c as u32, 0x1100..=0x11FF))
}

fn lossy_cp949(b: &[u8]) -> String {
    cp949::decode(b).text
}

fn cp437(b: &[u8]) -> String {
    hanenc::cp437::decode(b)
}

/// Read one name. `lean` breaks ties between UTF-8 and CP949 readings that
/// score the same (the archive's majority).
fn read_name(e: &zipkit::read::Entry, lean: Option<Source>) -> (Source, String, bool, bool) {
    let raw = &e.name;
    let utf8 = std::str::from_utf8(raw).ok();
    let mut flag_wrong = false;
    if e.utf8_flag() {
        if let Some(s) = utf8 {
            return (Source::Utf8Flag, s.to_string(), false, false);
        }
        flag_wrong = true;
    }
    if let Some(u) = e.unicode_path() {
        if let Ok(s) = std::str::from_utf8(u) {
            return (Source::UnicodePath, s.to_string(), flag_wrong, false);
        }
    }
    if raw.is_ascii() {
        return (Source::Ascii, String::from_utf8_lossy(raw).into_owned(), flag_wrong, false);
    }
    let cp = cp949::decode_strict(raw).ok();
    match (utf8, cp) {
        (Some(u), None) => (Source::Utf8, u.to_string(), flag_wrong, false),
        (None, Some(c)) => (Source::Cp949, c, flag_wrong, false),
        (Some(u), Some(c)) => {
            let (pu, pc) = (plausibility(u), plausibility(&c));
            let pick_utf8 = pu > pc || (pu == pc && lean != Some(Source::Cp949));
            if pick_utf8 { (Source::Utf8, u.to_string(), flag_wrong, true) } else { (Source::Cp949, c, flag_wrong, true) }
        }
        (None, None) => (Source::Cp437, cp437(raw), flag_wrong, false),
    }
}

/// The housekeeping file kind, if `path` is one.
pub fn junk_kind(path: &str) -> Option<&'static str> {
    let trimmed = path.trim_end_matches('/');
    let first = trimmed.split('/').next().unwrap_or("");
    let base = trimmed.rsplit('/').next().unwrap_or("");
    if first == "__MACOSX" {
        return Some("macosx");
    }
    if base.starts_with("._") {
        return Some("appledouble");
    }
    match base {
        ".DS_Store" => return Some("ds-store"),
        ".Spotlight-V100" | ".Trashes" | ".fseventsd" | ".TemporaryItems" | ".DocumentRevisions-V100" => {
            return Some("mac-volume");
        }
        "Icon\r" => return Some("mac-icon"),
        _ => {}
    }
    let lower = base.to_lowercase();
    match lower.as_str() {
        "thumbs.db" | "ehthumbs.db" => Some("thumbs-db"),
        "desktop.ini" => Some("desktop-ini"),
        "$recycle.bin" => Some("recycle-bin"),
        _ => None,
    }
}

/// Clean a path: `/` separators, no leading `/` or drive, no `.`/`..`
/// components, Windows-safe components (when asked). Keeps a trailing `/`.
fn clean_path(p: &str, windows: bool, notes: &mut Vec<Note>) -> String {
    let mut s = p.to_string();
    if s.contains('\\') {
        s = s.replace('\\', "/");
        notes.push(Note::Backslash);
    }
    let is_dir = s.ends_with('/');
    let bytes = s.as_bytes();
    if (bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic()) || s.starts_with('/') {
        if bytes.len() >= 2 && bytes[1] == b':' {
            s = s[2..].to_string();
        }
        notes.push(Note::AbsoluteRemoved);
    }
    let mut parts: Vec<String> = Vec::new();
    for comp in s.split('/') {
        match comp {
            "" | "." => {}
            ".." => {
                if !notes.contains(&Note::ParentRemoved) {
                    notes.push(Note::ParentRemoved);
                }
            }
            c => {
                let mut c = c.to_string();
                if windows {
                    for issue in winname::check(&c) {
                        let n = match issue.problem {
                            winname::Problem::ForbiddenChar(_) | winname::Problem::ControlChar(_) => Note::WindowsChar,
                            winname::Problem::Reserved => Note::WindowsReserved,
                            winname::Problem::TrailingDotOrSpace => Note::WindowsTrailing,
                            winname::Problem::TooLong(_) => Note::TooLong,
                            _ => continue,
                        };
                        if !notes.contains(&n) {
                            notes.push(n);
                        }
                    }
                    c = winname::sanitize(&c, Replacement::FullWidth);
                }
                parts.push(c);
            }
        }
    }
    let mut out = parts.join("/");
    if is_dir && !out.is_empty() {
        out.push('/');
    }
    out
}

/// Numbered variant of a path: `a/보고서.txt` -> `a/보고서 (2).txt`.
fn numbered(path: &str, k: usize) -> String {
    let (dir, base) = match path.rfind('/') {
        Some(i) => (&path[..=i], &path[i + 1..]),
        None => ("", path),
    };
    let (stem, ext) = match base.rfind('.') {
        Some(i) if i > 0 => (&base[..i], &base[i..]),
        _ => (base, ""),
    };
    format!("{dir}{stem} ({k}){ext}")
}

fn collision_key(path: &str, windows: bool) -> String {
    let p = path.trim_end_matches('/');
    if windows { p.to_lowercase() } else { p.to_string() }
}

/// Encode a final name for the target. CP949: characters it lacks become a
/// look-alike CP949 holds, else `_` (never `?`, which Windows refuses).
fn encode_name(name: &str, target: Target, notes: &mut Vec<Note>) -> Vec<u8> {
    match target {
        Target::Utf8 => name.as_bytes().to_vec(),
        Target::Cp949 => {
            let runs = cp949::unmappable(name);
            if runs.is_empty() {
                return cp949::encode(name, cp949::Fallback::Question).bytes;
            }
            let mut fixed = String::new();
            let mut last = 0;
            let mut lost = String::new();
            for (off, run) in runs {
                fixed.push_str(&name[last..off]);
                let rep = cp949::similar(run).filter(|r| !r.contains('?') && r.chars().all(cp949::can_encode));
                fixed.push_str(rep.as_deref().unwrap_or("_"));
                lost.push_str(run);
                last = off + run.len();
            }
            fixed.push_str(&name[last..]);
            notes.push(Note::Cp949Lossy(lost));
            cp949::encode(&fixed, cp949::Fallback::Question).bytes
        }
    }
}

/// Decide the new names. The returned report is what [`fix`] applies.
pub fn analyze_archive(a: &Archive, opt: &Options) -> Report {
    // archive-level lean: which unambiguous non-ASCII reading dominates
    let (mut nu, mut nc) = (0, 0);
    for e in &a.entries {
        if e.utf8_flag() || e.name.is_ascii() {
            continue;
        }
        let u = std::str::from_utf8(&e.name).is_ok();
        let c = cp949::decode_strict(&e.name).is_ok();
        if u && !c {
            nu += 1;
        }
        if c && !u {
            nc += 1;
        }
    }
    let lean = if nc > nu { Some(Source::Cp949) } else if nu > nc { Some(Source::Utf8) } else { None };
    let mut items = Vec::with_capacity(a.entries.len());
    let mut used: BTreeSet<String> = BTreeSet::new();
    let (mut mac, mut win) = (0, 0);
    for (index, e) in a.entries.iter().enumerate() {
        let (source, read, flag_wrong, ambiguous) = read_name(e, lean);
        let mut notes = Vec::new();
        if flag_wrong {
            notes.push(Note::FlagWrong);
        }
        if ambiguous {
            notes.push(Note::Ambiguous);
        }
        let decomposed = has_decomposed(&read);
        let seen_elsewhere = match source {
            Source::Utf8 => lossy_cp949(&e.name),
            Source::Cp949 => cp437(&e.name),
            Source::UnicodePath => cp437(&e.name),
            _ if decomposed => separated_jamo(&read),
            _ => read.clone(),
        };
        match source {
            Source::Utf8 => mac += 1,
            Source::Cp949 | Source::UnicodePath => win += 1,
            _ if decomposed => mac += 1,
            _ => {}
        }
        let composed = if is_nfc(&read) { read.clone() } else { nfc(&read) };
        if composed != read {
            notes.push(Note::Composed);
        }
        let is_dir = e.is_dir() || composed.ends_with('\\');
        let junk = junk_kind(&composed.replace('\\', "/"));
        let mut action;
        let mut name = clean_path(&composed, opt.windows_safe, &mut notes);
        if is_dir && !name.ends_with('/') && !name.is_empty() {
            name.push('/');
        }
        if let Some(k) = junk {
            notes.push(Note::Junk(k));
        }
        if opt.drop_junk && junk.is_some() {
            action = Action::Drop;
        } else if name.is_empty() || name == "/" {
            notes.push(Note::Empty);
            action = Action::Drop;
        } else {
            let key = collision_key(&name, opt.windows_safe);
            if used.contains(&key) {
                if is_dir {
                    notes.push(Note::DuplicateDir);
                    action = Action::Drop;
                } else {
                    let mut k = 2;
                    while used.contains(&collision_key(&numbered(&name, k), opt.windows_safe)) {
                        k += 1;
                    }
                    name = numbered(&name, k);
                    notes.push(Note::Renumbered);
                    action = Action::Rename;
                }
            } else {
                action = Action::Rename;
            }
            if action != Action::Drop {
                used.insert(collision_key(&name, opt.windows_safe));
            }
        }
        let name_bytes = if action == Action::Drop { e.name.clone() } else { encode_name(&name, opt.target, &mut notes) };
        if action != Action::Drop && opt.target == Target::Cp949 {
            name = cp949::decode(&name_bytes).text;
        }
        if action == Action::Rename {
            let same_flag = match opt.target {
                Target::Utf8 => e.utf8_flag() || name_bytes.is_ascii(),
                Target::Cp949 => !e.utf8_flag(),
            };
            if name_bytes == e.name && e.local_name == e.name && same_flag && e.unicode_path().is_none() {
                action = Action::Keep;
            }
        }
        if action == Action::Drop {
            name = composed.clone();
        }
        items.push(Item {
            index,
            raw: e.name.clone(),
            source,
            read,
            seen_elsewhere,
            name,
            name_bytes,
            action,
            notes,
            is_dir,
            size: e.uncompressed_size,
            encrypted: e.is_encrypted(),
        });
    }
    let renamed = items.iter().filter(|i| i.action == Action::Rename).count();
    let dropped = items.iter().filter(|i| i.action == Action::Drop).count();
    let kept = || items.iter().filter(|i| i.action != Action::Drop);
    let garbled = kept().filter(|i| i.seen_elsewhere != i.read || i.notes.contains(&Note::Composed)).count();
    let decomposed = kept().filter(|i| i.notes.contains(&Note::Composed)).count();
    let encrypted = items.iter().filter(|i| i.encrypted).count();
    let origin = match (mac > 0, win > 0) {
        (true, false) => Origin::Mac,
        (false, true) => Origin::Windows,
        (true, true) => Origin::Mixed,
        (false, false) => Origin::Fine,
    };
    Report { clean: renamed == 0 && dropped == 0, items, origin, renamed, dropped, garbled, decomposed, encrypted }
}

/// Read `zip` and decide every new name.
pub fn analyze(zip: &[u8], opt: &Options) -> Result<Report, zipkit::Error> {
    let a = Archive::open(zip)?;
    Ok(analyze_archive(&a, opt))
}

/// UTF-8 names are marked as made on Unix (Info-ZIP UnZip garbles UTF-8 names
/// of FAT-made entries on some builds); CP949 names as made on FAT, so that
/// OEM-aware readers (`unzip -O cp949`) decode them.
fn rewrite_options(target: Target) -> RewriteOptions {
    let host = match target {
        Target::Utf8 => Host::Unix,
        Target::Cp949 => Host::Dos,
    };
    RewriteOptions { host, ..RewriteOptions::default() }
}

/// Analyze and rewrite. Data bytes are copied untouched; only names, the
/// UTF-8 flag and the host byte (see `rewrite_options`) change.
pub fn fix(zip: &[u8], opt: &Options) -> Result<(Report, Vec<u8>), zipkit::Error> {
    let a = Archive::open(zip)?;
    let report = analyze_archive(&a, opt);
    let edits: Vec<Edit> = report
        .items
        .iter()
        .map(|i| match i.action {
            Action::Keep => Edit::Keep,
            Action::Drop => Edit::Drop,
            Action::Rename => Edit::Rename { name: i.name_bytes.clone(), utf8: opt.target == Target::Utf8 },
        })
        .collect();
    let out = rewrite(&a, &edits, &rewrite_options(opt.target))?.assemble(zip)?;
    Ok((report, out))
}

/// One file (or directory, with a trailing `/` and no data) for [`make`].
#[derive(Clone, Debug)]
pub struct InFile {
    /// Path relative to the archive root, `/`-separated (any normalization).
    pub path: String,
    /// Contents.
    pub data: Vec<u8>,
    /// Modification time, Unix seconds.
    pub mtime: Option<u64>,
}

/// Build a new archive from files: composed names, housekeeping files left
/// out, Windows-safe names, collisions numbered, compressed unless the data
/// is already compressed.
pub fn make(files: &[InFile], opt: &Options) -> Result<(Report, Vec<u8>), zipkit::Error> {
    let mut w = Writer::new();
    let mut items = Vec::new();
    let mut used: BTreeSet<String> = BTreeSet::new();
    for (index, f) in files.iter().enumerate() {
        let mut notes = Vec::new();
        let composed = nfc(&f.path);
        if composed != f.path {
            notes.push(Note::Composed);
        }
        let is_dir = composed.ends_with('/');
        let junk = junk_kind(&composed.replace('\\', "/"));
        let mut name = clean_path(&composed, opt.windows_safe, &mut notes);
        let mut action = Action::Rename;
        if let Some(k) = junk {
            notes.push(Note::Junk(k));
            if opt.drop_junk {
                action = Action::Drop;
            }
        }
        if action != Action::Drop && name.is_empty() {
            notes.push(Note::Empty);
            action = Action::Drop;
        }
        if action != Action::Drop {
            let key = collision_key(&name, opt.windows_safe);
            if used.contains(&key) {
                if is_dir {
                    notes.push(Note::DuplicateDir);
                    action = Action::Drop;
                } else {
                    let mut k = 2;
                    while used.contains(&collision_key(&numbered(&name, k), opt.windows_safe)) {
                        k += 1;
                    }
                    name = numbered(&name, k);
                    notes.push(Note::Renumbered);
                }
            }
        }
        let mut name_bytes = Vec::new();
        if action != Action::Drop {
            used.insert(collision_key(&name, opt.windows_safe));
            name_bytes = encode_name(&name, opt.target, &mut notes);
            if opt.target == Target::Cp949 {
                name = cp949::decode(&name_bytes).text;
            }
            let (t, d) = f.mtime.map(dos_datetime).unwrap_or((0, (1 << 5) | 1));
            let fo = FileOptions {
                method: Method::Auto(6),
                utf8: opt.target == Target::Utf8,
                dos_time: t,
                dos_date: d,
                mtime: f.mtime.map(|m| m.min(u32::MAX as u64) as u32),
                unix_mode: None,
                comment: Vec::new(),
            };
            if is_dir {
                w.add_dir(&name_bytes, &fo)?;
            } else {
                w.add_file(&name_bytes, &f.data, &fo)?;
            }
        }
        items.push(Item {
            index,
            raw: f.path.as_bytes().to_vec(),
            source: Source::Utf8Flag,
            read: f.path.clone(),
            seen_elsewhere: if has_decomposed(&f.path) { separated_jamo(&f.path) } else { f.path.clone() },
            name: if action == Action::Drop { composed.clone() } else { name },
            name_bytes,
            action,
            notes,
            is_dir,
            size: f.data.len() as u64,
            encrypted: false,
        });
    }
    let renamed = items.iter().filter(|i| i.action == Action::Rename).count();
    let dropped = items.iter().filter(|i| i.action == Action::Drop).count();
    let decomposed = items.iter().filter(|i| i.notes.contains(&Note::Composed)).count();
    let report = Report {
        clean: dropped == 0 && decomposed == 0,
        origin: if decomposed > 0 { Origin::Mac } else { Origin::Fine },
        items,
        renamed,
        dropped,
        garbled: decomposed,
        decomposed,
        encrypted: 0,
    };
    let zip = w.finish(b"");
    if opt.target == Target::Cp949 {
        let a = Archive::open(&zip[..])?;
        let keep = vec![Edit::Keep; a.entries.len()];
        return Ok((report, rewrite(&a, &keep, &rewrite_options(Target::Cp949))?.assemble(&zip[..])?));
    }
    Ok((report, zip))
}
