//! What each operating system (and OneDrive) refuses in a file name, as data with sources.
//!
//! [`TABLE`] is the rule table: one row per rule, each naming the document it comes from
//! ([`SOURCES`]). [`check`] runs the rows that apply to a target, [`make_valid`] rewrites a
//! name until no error row fires, and [`key`] says when two names are the same file on the
//! target (Windows and OneDrive ignore case; macOS ignores case and normalization).
//!
//! All checks apply to one name (a path component), not a path.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::ko;
use crate::norm;

/// A target file system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Os {
    /// Windows (NTFS through the Win32 API and Explorer).
    Windows,
    /// macOS (APFS, case-insensitive by default).
    MacOs,
    /// Linux (ext4 and friends).
    Linux,
    /// OneDrive and SharePoint, synced to Windows PCs: Windows rules plus Microsoft 365's own.
    OneDrive,
    /// Every target above at once: the name works anywhere.
    All,
}

impl Os {
    /// Every target, in a fixed order.
    pub const EVERY: [Os; 5] = [Os::Windows, Os::MacOs, Os::Linux, Os::OneDrive, Os::All];

    /// Short lower-case name: `windows`, `macos`, `linux`, `onedrive`, `all`.
    pub fn name(self) -> &'static str {
        match self {
            Os::Windows => "windows",
            Os::MacOs => "macos",
            Os::Linux => "linux",
            Os::OneDrive => "onedrive",
            Os::All => "all",
        }
    }

    /// Name shown to people (Korean screens).
    pub fn label(self) -> &'static str {
        match self {
            Os::Windows => "윈도우",
            Os::MacOs => "맥",
            Os::Linux => "리눅스",
            Os::OneDrive => "OneDrive",
            Os::All => "모든 운영체제",
        }
    }

    /// Parses [`Os::name`] (ASCII case-insensitive; `mac`, `win` and `portable` also accepted).
    pub fn parse(s: &str) -> Option<Os> {
        let l = s.trim().to_ascii_lowercase();
        Some(match l.as_str() {
            "windows" | "win" => Os::Windows,
            "macos" | "mac" | "osx" => Os::MacOs,
            "linux" => Os::Linux,
            "onedrive" | "sharepoint" => Os::OneDrive,
            "all" | "portable" | "any" => Os::All,
            _ => return None,
        })
    }

    /// Whether rows written for `row` apply when checking for `self`.
    pub fn includes(self, row: Os) -> bool {
        self == row || self == Os::All || (self == Os::OneDrive && row == Os::Windows)
    }

    /// Whether two names that differ only in letter case are the same file.
    pub fn case_insensitive(self) -> bool {
        !matches!(self, Os::Linux)
    }
}

/// How serious an issue is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    /// The name cannot be used (or the operating system silently changes it).
    Error,
    /// The name works but something deserves a look.
    Warning,
    /// For information only.
    Info,
}

impl Level {
    /// `error`, `warning` or `info`.
    pub fn name(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warning => "warning",
            Level::Info => "info",
        }
    }
}

/// What an issue is about. [`Code::name`] is the stable machine name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Code {
    /// The name is empty.
    Empty,
    /// `.` or `..`.
    DotName,
    /// A character the target refuses.
    ForbiddenChar,
    /// A control character the target refuses.
    ControlChar,
    /// A Windows device name such as `CON` or `nul.txt`.
    Reserved,
    /// Ends in a space or a period.
    TrailingDotSpace,
    /// Starts with a space (OneDrive).
    LeadingSpace,
    /// Longer than the target allows.
    TooLong,
    /// The folder path plus the name is longer than the target likes.
    PathTooLong,
    /// A whole name OneDrive refuses (`.lock`, `desktop.ini`).
    OneDriveName,
    /// Starts with `~$` (OneDrive).
    OneDrivePrefix,
    /// Contains `_vti_` (OneDrive).
    OneDriveVti,
    /// `forms` at the root of a SharePoint library.
    OneDriveForms,
    /// Not in Unicode NFC (typically a decomposed Hangul name from a Mac).
    NotNfc,
    /// Starts with `.`, so macOS and Linux hide it.
    Hidden,
    // Plan issues.
    /// Two files would get the same new name; a later one got `_2`, `_3`, ...
    DuplicateName,
    /// The new name is taken by a file that is not being renamed.
    ExistingConflict,
    /// Two of the given names are the same file on the target.
    InputCollision,
    /// The same name was given twice.
    InputDuplicate,
    /// The rules left nothing of the name; the old name stays.
    EmptyResult,
    /// A date rule found no date for this file.
    NoDate,
    /// A rename cycle (a→b, b→a) goes through a temporary name.
    Cycle,
    /// A rename that only changes case or normalization goes through a temporary name.
    ViaTemp,
    /// No one on the roster matched.
    RosterNone,
    /// The roster match needs a person to confirm (two or more people, or a weak match).
    RosterCheck,
    /// Two or more files matched the same person.
    RosterDuplicate,
    /// A person on the roster has no file.
    RosterMissing,
    /// A mapping row names a file that is not there.
    MapUnused,
    /// A rule cannot be used as written.
    BadRule,
    /// A template placeholder is both built in and a roster column or user variable; the
    /// column or variable fills it.
    Shadowed,
}

impl Code {
    /// Stable machine name, such as `forbidden_char`.
    pub fn name(self) -> &'static str {
        match self {
            Code::Empty => "empty",
            Code::DotName => "dot_name",
            Code::ForbiddenChar => "forbidden_char",
            Code::ControlChar => "control_char",
            Code::Reserved => "reserved_name",
            Code::TrailingDotSpace => "trailing_dot_space",
            Code::LeadingSpace => "leading_space",
            Code::TooLong => "too_long",
            Code::PathTooLong => "path_too_long",
            Code::OneDriveName => "onedrive_name",
            Code::OneDrivePrefix => "onedrive_prefix",
            Code::OneDriveVti => "onedrive_vti",
            Code::OneDriveForms => "onedrive_forms",
            Code::NotNfc => "not_nfc",
            Code::Hidden => "hidden",
            Code::DuplicateName => "duplicate_name",
            Code::ExistingConflict => "existing_conflict",
            Code::InputCollision => "input_collision",
            Code::InputDuplicate => "input_duplicate",
            Code::EmptyResult => "empty_result",
            Code::NoDate => "no_date",
            Code::Cycle => "cycle",
            Code::ViaTemp => "via_temp",
            Code::RosterNone => "roster_none",
            Code::RosterCheck => "roster_check",
            Code::RosterDuplicate => "roster_duplicate",
            Code::RosterMissing => "roster_missing",
            Code::MapUnused => "map_unused",
            Code::BadRule => "bad_rule",
            Code::Shadowed => "shadowed_placeholder",
        }
    }
}

/// One finding about a name or a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    /// What it is about.
    pub code: Code,
    /// How serious.
    pub level: Level,
    /// The target whose rule fired (for name checks).
    pub os: Option<Os>,
    /// Index of the file in the plan input, for plan issues about one file.
    pub file: Option<usize>,
    /// Index of the roster person, for roster issues about a person.
    pub person: Option<usize>,
    /// Byte offset in the name, for issues about one character.
    pub at: Option<usize>,
    /// Plain Korean sentence for people.
    pub message: String,
}

impl Issue {
    pub(crate) fn new(code: Code, level: Level, message: String) -> Issue {
        Issue { code, level, os: None, file: None, person: None, at: None, message }
    }
}

/// A document a rule row comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    /// Short id used by [`NameRule::source`].
    pub id: &'static str,
    /// Title of the document.
    pub title: &'static str,
    /// Where it is.
    pub url: &'static str,
}

/// The documents behind [`TABLE`].
pub const SOURCES: &[Source] = &[
    Source {
        id: "ms-naming",
        title: "Microsoft Learn, Naming Files, Paths, and Namespaces",
        url: "https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file",
    },
    Source {
        id: "ms-pathlen",
        title: "Microsoft Support, What are the file path length limits?",
        url: "https://support.microsoft.com/en-us/onedrive/what-are-file-path-length-limits",
    },
    Source {
        id: "ms-onedrive",
        title: "Microsoft Support, Restrictions and limitations in OneDrive and SharePoint",
        url: "https://support.microsoft.com/office/restrictions-and-limitations-in-onedrive-and-sharepoint-64883a5d-228e-48f5-b3d2-eb39e07630fa",
    },
    Source {
        id: "py-ntpath",
        title: "Python 3.13 os.path.isreserved (Windows device names CONIN$ and CONOUT$)",
        url: "https://docs.python.org/3/library/os.path.html#os.path.isreserved",
    },
    Source {
        id: "posix",
        title: "POSIX.1-2024 Base Definitions, 3 Definitions: Filename (any bytes but slash and NUL)",
        url: "https://pubs.opengroup.org/onlinepubs/9799919799/basedefs/V1_chap03.html",
    },
    Source {
        id: "linux",
        title: "Linux include/uapi/linux/limits.h, NAME_MAX 255 (bytes in a file name)",
        url: "https://github.com/torvalds/linux/blob/master/include/uapi/linux/limits.h",
    },
    Source {
        id: "apple-rename",
        title: "Apple Mac User Guide, Rename files, folders, and disks on Mac (no colon, no leading period)",
        url: "https://support.apple.com/guide/mac-help/mchlp1144/mac",
    },
    Source {
        id: "apple-length",
        title: "Apple Developer Forums 726970, APFS names up to 255 Unicode characters",
        url: "https://developer.apple.com/forums/thread/726970",
    },
    Source {
        id: "unicode",
        title: "Unicode Standard Annex #15, Unicode Normalization Forms",
        url: "https://www.unicode.org/reports/tr15/",
    },
];

/// The test a [`NameRule`] runs on a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Test {
    /// The name is empty.
    Empty,
    /// The name is `.` or `..`.
    DotNames,
    /// Any of these characters.
    Chars(&'static [char]),
    /// Any character in this inclusive range of code points.
    CharRange(u32, u32),
    /// The part before the first `.`, trailing spaces removed, is one of these (ASCII
    /// case-insensitive): `NUL`, `nul.txt` and `NUL .tar.gz` all match `NUL`.
    DeviceStem(&'static [&'static str]),
    /// The whole name is one of these (ASCII case-insensitive).
    WholeName(&'static [&'static str]),
    /// The name starts with this text.
    Prefix(&'static str),
    /// The name contains this text (ASCII case-insensitive).
    Contains(&'static str),
    /// The name ends with one of these characters.
    EndsWith(&'static [char]),
    /// The name starts with one of these characters.
    StartsWith(&'static [char]),
    /// At most this many UTF-16 code units.
    MaxUtf16(usize),
    /// At most this many UTF-8 bytes.
    MaxUtf8(usize),
    /// Folder path + separator + name at most this many UTF-16 code units (only checked
    /// when the folder is known).
    MaxPathUtf16(usize),
    /// The name is in Unicode NFC.
    NotNfc,
    /// The name starts with `.` (and is not `.`/`..`).
    Hidden,
}

/// One row of the rule table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameRule {
    /// The target the row belongs to ([`Os::includes`] decides where else it applies).
    pub os: Os,
    /// The issue it raises.
    pub code: Code,
    /// How serious.
    pub level: Level,
    /// What it tests.
    pub test: Test,
    /// [`Source::id`] of the document.
    pub source: &'static str,
}

const WIN_CHARS: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
const WIN_DEVICES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "COM¹", "COM²",
    "COM³", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "LPT¹", "LPT²", "LPT³",
];
const WIN_CONSOLE: &[&str] = &["CONIN$", "CONOUT$"];
const ONEDRIVE_CHARS: &[char] = &['"', '*', ':', '<', '>', '?', '/', '\\', '|'];
const ONEDRIVE_DEVICES: &[&str] = &["COM0", "LPT0"];
const ONEDRIVE_NAMES: &[&str] = &[".lock", "desktop.ini"];

/// The rule table. Rows of [`Os::Windows`] also apply to [`Os::OneDrive`]; [`Os::All`] runs
/// every row.
pub const TABLE: &[NameRule] = &[
    // Every target.
    NameRule { os: Os::Linux, code: Code::Empty, level: Level::Error, test: Test::Empty, source: "posix" },
    NameRule { os: Os::Linux, code: Code::DotName, level: Level::Error, test: Test::DotNames, source: "posix" },
    NameRule { os: Os::MacOs, code: Code::Empty, level: Level::Error, test: Test::Empty, source: "posix" },
    NameRule { os: Os::MacOs, code: Code::DotName, level: Level::Error, test: Test::DotNames, source: "posix" },
    NameRule { os: Os::Windows, code: Code::Empty, level: Level::Error, test: Test::Empty, source: "ms-naming" },
    NameRule { os: Os::Windows, code: Code::DotName, level: Level::Error, test: Test::DotNames, source: "ms-naming" },
    // Windows.
    NameRule {
        os: Os::Windows,
        code: Code::ForbiddenChar,
        level: Level::Error,
        test: Test::Chars(WIN_CHARS),
        source: "ms-naming",
    },
    NameRule {
        os: Os::Windows,
        code: Code::ControlChar,
        level: Level::Error,
        test: Test::CharRange(0, 31),
        source: "ms-naming",
    },
    NameRule {
        os: Os::Windows,
        code: Code::Reserved,
        level: Level::Error,
        test: Test::DeviceStem(WIN_DEVICES),
        source: "ms-naming",
    },
    NameRule {
        os: Os::Windows,
        code: Code::Reserved,
        level: Level::Error,
        test: Test::DeviceStem(WIN_CONSOLE),
        source: "py-ntpath",
    },
    NameRule {
        os: Os::Windows,
        code: Code::TrailingDotSpace,
        level: Level::Error,
        test: Test::EndsWith(&[' ', '.']),
        source: "ms-naming",
    },
    NameRule {
        os: Os::Windows,
        code: Code::TooLong,
        level: Level::Error,
        test: Test::MaxUtf16(255),
        source: "ms-pathlen",
    },
    NameRule {
        os: Os::Windows,
        code: Code::PathTooLong,
        level: Level::Warning,
        test: Test::MaxPathUtf16(259),
        source: "ms-naming",
    },
    NameRule { os: Os::Windows, code: Code::NotNfc, level: Level::Warning, test: Test::NotNfc, source: "unicode" },
    // OneDrive and SharePoint (on top of the Windows rows).
    NameRule {
        os: Os::OneDrive,
        code: Code::ForbiddenChar,
        level: Level::Error,
        test: Test::Chars(ONEDRIVE_CHARS),
        source: "ms-onedrive",
    },
    NameRule {
        os: Os::OneDrive,
        code: Code::Reserved,
        level: Level::Error,
        test: Test::DeviceStem(ONEDRIVE_DEVICES),
        source: "ms-onedrive",
    },
    NameRule {
        os: Os::OneDrive,
        code: Code::OneDriveName,
        level: Level::Error,
        test: Test::WholeName(ONEDRIVE_NAMES),
        source: "ms-onedrive",
    },
    NameRule {
        os: Os::OneDrive,
        code: Code::OneDrivePrefix,
        level: Level::Error,
        test: Test::Prefix("~$"),
        source: "ms-onedrive",
    },
    NameRule {
        os: Os::OneDrive,
        code: Code::OneDriveVti,
        level: Level::Error,
        test: Test::Contains("_vti_"),
        source: "ms-onedrive",
    },
    NameRule {
        os: Os::OneDrive,
        code: Code::LeadingSpace,
        level: Level::Error,
        test: Test::StartsWith(&[' ']),
        source: "ms-onedrive",
    },
    NameRule {
        os: Os::OneDrive,
        code: Code::TrailingDotSpace,
        level: Level::Error,
        test: Test::EndsWith(&[' ']),
        source: "ms-onedrive",
    },
    NameRule {
        os: Os::OneDrive,
        code: Code::OneDriveForms,
        level: Level::Warning,
        test: Test::WholeName(&["forms"]),
        source: "ms-onedrive",
    },
    NameRule {
        os: Os::OneDrive,
        code: Code::PathTooLong,
        level: Level::Warning,
        test: Test::MaxPathUtf16(400),
        source: "ms-pathlen",
    },
    // macOS.
    NameRule {
        os: Os::MacOs,
        code: Code::ForbiddenChar,
        level: Level::Error,
        test: Test::Chars(&['/', ':']),
        source: "apple-rename",
    },
    NameRule {
        os: Os::MacOs,
        code: Code::ControlChar,
        level: Level::Error,
        test: Test::CharRange(0, 0),
        source: "posix",
    },
    NameRule {
        os: Os::MacOs,
        code: Code::TooLong,
        level: Level::Error,
        test: Test::MaxUtf16(255),
        source: "apple-length",
    },
    NameRule { os: Os::MacOs, code: Code::Hidden, level: Level::Warning, test: Test::Hidden, source: "apple-rename" },
    // Linux.
    NameRule {
        os: Os::Linux,
        code: Code::ForbiddenChar,
        level: Level::Error,
        test: Test::Chars(&['/']),
        source: "posix",
    },
    NameRule {
        os: Os::Linux,
        code: Code::ControlChar,
        level: Level::Error,
        test: Test::CharRange(0, 0),
        source: "posix",
    },
    NameRule { os: Os::Linux, code: Code::TooLong, level: Level::Error, test: Test::MaxUtf8(255), source: "linux" },
    NameRule { os: Os::Linux, code: Code::Hidden, level: Level::Warning, test: Test::Hidden, source: "posix" },
];

/// The rows that apply to `os`.
pub fn rows(os: Os) -> impl Iterator<Item = &'static NameRule> {
    TABLE.iter().filter(move |r| os.includes(r.os))
}

/// Number of UTF-16 code units of `s`.
pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

fn device_stem(name: &str) -> &str {
    name.split('.').next().unwrap_or("").trim_end_matches(' ')
}

fn ascii_eq(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn contains_ascii_ci(hay: &str, needle: &str) -> Option<usize> {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

fn fmt_char(c: char) -> String {
    if (c as u32) < 0x20 || c == '\u{7f}' { format!("U+{:04X}", c as u32) } else { format!("'{c}'") }
}

/// Runs one row on `name`, pushing what it finds. `dir_len` is the folder path length in
/// UTF-16 units, if known.
fn run_row(row: &NameRule, name: &str, dir_len: Option<usize>, out: &mut Vec<Issue>) {
    let os = row.os;
    let mut push = |at: Option<usize>, message: String| {
        out.push(Issue { code: row.code, level: row.level, os: Some(os), file: None, person: None, at, message });
    };
    match row.test {
        Test::Empty => {
            if name.is_empty() {
                push(None, "이름이 비어 있어요".to_string());
            }
        }
        Test::DotNames => {
            if name == "." || name == ".." {
                push(None, "'.'이나 '..'은 이름으로 쓸 수 없어요".to_string());
            }
        }
        Test::Chars(set) => {
            for (i, c) in name.char_indices() {
                if set.contains(&c) {
                    push(Some(i), format!("{} 글자는 {}에서 쓸 수 없어요", fmt_char(c), os.label()));
                }
            }
        }
        Test::CharRange(lo, hi) => {
            for (i, c) in name.char_indices() {
                if (lo..=hi).contains(&(c as u32)) {
                    push(Some(i), format!("보이지 않는 제어 문자({})가 들어 있어요", fmt_char(c)));
                }
            }
        }
        Test::DeviceStem(list) => {
            let stem = device_stem(name);
            if list.iter().any(|d| ascii_eq(stem, d)) {
                push(
                    None,
                    format!(
                        "'{stem}'{} 윈도우가 장치 이름으로 쓰는 예약어라 (확장자가 붙어도) 쓸 수 없어요",
                        ko::eun(stem)
                    ),
                );
            }
        }
        Test::WholeName(list) => {
            if list.iter().any(|d| ascii_eq(name, d)) {
                let msg = if row.code == Code::OneDriveForms {
                    "'forms'는 SharePoint 문서 라이브러리 맨 위 폴더에서 쓸 수 없어요".to_string()
                } else {
                    format!("'{name}'{} OneDrive가 받지 않는 이름이에요", ko::eun(name))
                };
                push(None, msg);
            }
        }
        Test::Prefix(p) => {
            if name.starts_with(p) {
                push(Some(0), format!("'{p}'로 시작하는 이름은 OneDrive가 받지 않아요 (오피스 임시 파일 표시)"));
            }
        }
        Test::Contains(needle) => {
            if let Some(i) = contains_ascii_ci(name, needle) {
                push(Some(i), format!("'{needle}'{} 들어간 이름은 OneDrive가 받지 않아요", ko::i(needle)));
            }
        }
        Test::EndsWith(set) => {
            if let Some(c) = name.chars().last() {
                if set.contains(&c) && name != "." && name != ".." {
                    let what = if c == ' ' { "공백" } else { "마침표" };
                    let msg = if os == Os::OneDrive {
                        format!("이름 끝의 {what}{} OneDrive가 받지 않아요", ko::eun(what))
                    } else {
                        format!("이름 끝의 {what}{} 윈도우가 지워 버려요", ko::eun(what))
                    };
                    push(Some(name.len() - c.len_utf8()), msg);
                }
            }
        }
        Test::StartsWith(set) => {
            if name.chars().next().is_some_and(|c| set.contains(&c)) {
                push(Some(0), "이름 앞의 공백은 OneDrive가 받지 않아요".to_string());
            }
        }
        Test::MaxUtf16(max) => {
            let n = utf16_len(name);
            if n > max {
                push(None, format!("이름이 너무 길어요 ({n}자, {}에서는 {max}자까지)", os.label()));
            }
        }
        Test::MaxUtf8(max) => {
            if name.len() > max {
                push(None, format!("이름이 너무 길어요 ({}바이트, {}에서는 {max}바이트까지)", name.len(), os.label()));
            }
        }
        Test::MaxPathUtf16(max) => {
            if let Some(d) = dir_len {
                let n = d + 1 + utf16_len(name);
                if n > max {
                    push(
                        None,
                        format!(
                            "폴더 경로까지 합친 길이가 {n}자라 {}에서 열리지 않을 수 있어요 ({max}자까지)",
                            os.label()
                        ),
                    );
                }
            }
        }
        Test::NotNfc => {
            if !norm::is_nfc(name) {
                push(None, "맥에서 만든 이름처럼 한글 자모가 풀어져 있어요 (윈도우에서 ㅎㅏㄴ처럼 보임)".to_string());
            }
        }
        Test::Hidden => {
            if name.starts_with('.') && name != "." && name != ".." {
                push(Some(0), format!("마침표로 시작하는 이름은 {}에서 숨김 파일이 돼요", os.label()));
            }
        }
    }
}

/// Every issue with `name` as a file name on `os`; empty if there is nothing to say.
///
/// Rows of other targets that [`Os::includes`] pulls in report their own target in
/// [`Issue::os`]. Duplicate findings (the same character refused by two rows) are kept once.
pub fn check(name: &str, os: Os) -> Vec<Issue> {
    check_in(name, os, None)
}

/// [`check`] with the folder path known, so path-length rows run too. `dir` is the folder's
/// full path as the target writes it (for example `C:\Users\me\Desktop`).
pub fn check_in(name: &str, os: Os, dir: Option<&str>) -> Vec<Issue> {
    let dir_len = dir.map(utf16_len);
    let mut out = Vec::new();
    for row in rows(os) {
        run_row(row, name, dir_len, &mut out);
    }
    // One finding per (code, offset): Windows and OneDrive both refuse ':'.
    let mut seen: Vec<(Code, Option<usize>)> = Vec::new();
    out.retain(|i| {
        let k = (i.code, i.at);
        if seen.contains(&k) {
            false
        } else {
            seen.push(k);
            true
        }
    });
    out
}

/// Whether `name` has no error on `os`.
pub fn is_valid(name: &str, os: Os) -> bool {
    check(name, os).iter().all(|i| i.level != Level::Error)
}

/// The text two names share exactly when the target treats them as one file.
///
/// Linux compares bytes. Windows and OneDrive upcase each character that has a one-character
/// upper case in the Basic Multilingual Plane (NTFS's upcase table works on UTF-16 units and
/// has no `ß` → `SS`). macOS (and [`Os::All`]) also ignores normalization, so the key is
/// built from NFD. The keys err on the side of calling names equal.
pub fn key(name: &str, os: Os) -> String {
    match os {
        Os::Linux => name.to_string(),
        Os::Windows | Os::OneDrive => upcase(name),
        Os::MacOs | Os::All => upcase(&norm::nfd(name)),
    }
}

fn upcase(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let mut up = c.to_uppercase();
        match (up.next(), up.next()) {
            (Some(u), None) if (c as u32) < 0x10000 && (u as u32) < 0x10000 => out.push(u),
            _ => out.push(c),
        }
    }
    out
}

/// Limits on a name for `os`: (UTF-16 units, UTF-8 bytes).
pub fn limits(os: Os) -> (usize, usize) {
    let mut u16max = usize::MAX;
    let mut u8max = usize::MAX;
    for r in rows(os) {
        match r.test {
            Test::MaxUtf16(m) => u16max = u16max.min(m),
            Test::MaxUtf8(m) => u8max = u8max.min(m),
            _ => {}
        }
    }
    (u16max, u8max)
}

/// The character used in place of refused ones when `want` is itself refused on `os`.
pub const FALLBACK: char = '_';

fn refused_char(c: char, os: Os) -> bool {
    rows(os).any(|r| match r.test {
        Test::Chars(set) => r.level == Level::Error && set.contains(&c),
        Test::CharRange(lo, hi) => r.level == Level::Error && (lo..=hi).contains(&(c as u32)),
        _ => false,
    })
}

/// Whether `c` can be appended to a name and never pull in a following character
/// (combining marks, joiners, variation selectors, emoji modifiers and tags, Hangul vowel and
/// final jamo).
fn extends(c: char) -> bool {
    let cp = c as u32;
    norm::ccc(c) != 0
        || cp == 0x200D
        || cp == 0x200C
        || (0xFE00..=0xFE0F).contains(&cp)
        || (0xE0100..=0xE01EF).contains(&cp)
        || (0x1F3FB..=0x1F3FF).contains(&cp)
        || (0xE0020..=0xE007F).contains(&cp)
        || (0x1160..=0x11FF).contains(&cp)
        || (0xD7B0..=0xD7FF).contains(&cp)
        || (0x0300..=0x036F).contains(&cp)
}

/// The longest prefix of `stem` that fits in (`u16max`, `u8max`) and does not end in the
/// middle of a character sequence (a base and its combining marks, an emoji sequence).
pub(crate) fn cut(stem: &str, u16max: usize, u8max: usize) -> &str {
    let (mut n16, mut n8) = (0usize, 0usize);
    let mut end = 0usize;
    for (i, c) in stem.char_indices() {
        let (a, b) = (c.len_utf16(), c.len_utf8());
        if n16 + a > u16max || n8 + b > u8max {
            break;
        }
        n16 += a;
        n8 += b;
        end = i + b;
    }
    if end == stem.len() {
        return stem;
    }
    // Back off while the next character would have belonged to what we keep, or what we
    // keep ends in a joiner.
    let mut s = &stem[..end];
    loop {
        let next = stem[s.len()..].chars().next();
        let last = s.chars().last();
        let bad = next.is_some_and(extends) || last.is_some_and(|c| c == '\u{200D}');
        if !bad || s.is_empty() {
            break;
        }
        let l = last.map_or(0, char::len_utf8);
        s = &s[..s.len() - l];
    }
    s
}

/// Splits `name` into stem and extension (with its dot). The extension is the text after the
/// last `.` when it is 1 to 10 ASCII letters and digits with at least one letter, and the dot
/// is not the first character: `보고서.hwp` → (`보고서`, `.hwp`), `.bashrc` and `v1.2` and
/// `사진.001` have none.
pub fn split_ext(name: &str) -> (&str, &str) {
    if let Some(i) = name.rfind('.') {
        let ext = &name[i + 1..];
        if i > 0
            && (1..=10).contains(&ext.len())
            && ext.bytes().all(|b| b.is_ascii_alphanumeric())
            && ext.bytes().any(|b| b.is_ascii_alphabetic())
        {
            return (&name[..i], &name[i..]);
        }
    }
    (name, "")
}

/// A record of what [`make_valid`] changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    /// The rule that forced the change.
    pub code: Code,
    /// Plain Korean description.
    pub message: String,
}

/// `stem + tail` rewritten until no error row of `os` fires. `tail` (a collision suffix such
/// as `_2` and the extension) is kept whole when it can be; the stem is cut to fit.
/// `replacement` stands in for refused characters ([`FALLBACK`] if it is refused itself).
pub fn make_valid(stem: &str, tail: &str, os: Os, replacement: char) -> (String, Vec<Fix>) {
    let rep = if refused_char(replacement, os) || (replacement as u32) < 0x20 { FALLBACK } else { replacement };
    let mut fixes: Vec<Fix> = Vec::new();
    let mut note = |code: Code, message: String| {
        if !fixes.iter().any(|f| f.code == code) {
            fixes.push(Fix { code, message });
        }
    };
    let clean = |s: &str, note: &mut dyn FnMut(Code, String)| -> String {
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            if refused_char(c, os) {
                let code = if (c as u32) < 0x20 { Code::ControlChar } else { Code::ForbiddenChar };
                note(code, format!("{os} 에서 쓸 수 없는 {} 글자를 '{rep}'로 바꿨어요", fmt_char(c), os = os.label()));
                out.push(rep);
            } else {
                out.push(c);
            }
        }
        out
    };
    let mut stem = clean(stem, &mut note);
    let mut tail = clean(tail, &mut note);
    let windowsish = os.includes(Os::Windows);
    let onedrive = os.includes(Os::OneDrive);
    let (u16max, u8max) = limits(os);
    for _round in 0..8 {
        // OneDrive: `_vti_` anywhere and `~$` at the start.
        if onedrive {
            for part in [&mut stem, &mut tail] {
                while let Some(i) = contains_ascii_ci(part, "_vti_") {
                    part.replace_range(i + 4..i + 5, "-");
                    note(Code::OneDriveVti, "OneDrive가 받지 않는 '_vti_'를 '_vti-'로 바꿨어요".to_string());
                }
            }
            if stem.starts_with("~$") || (stem.is_empty() && tail.starts_with("~$")) {
                let s = if stem.is_empty() { &mut tail } else { &mut stem };
                s.replace_range(0..1, "_");
                note(Code::OneDrivePrefix, "OneDrive가 받지 않는 '~$' 시작을 '_$'로 바꿨어요".to_string());
            }
        }
        // Spaces at the start (OneDrive), spaces and periods at the end (Windows, OneDrive).
        if onedrive && stem.starts_with(' ') {
            stem = stem.trim_start_matches(' ').to_string();
            note(Code::LeadingSpace, "이름 앞의 공백을 지웠어요".to_string());
        }
        if windowsish {
            if tail.is_empty() {
                let t = stem.trim_end_matches([' ', '.']);
                if t.len() != stem.len() {
                    stem = t.to_string();
                    note(Code::TrailingDotSpace, "이름 끝의 공백·마침표를 지웠어요".to_string());
                }
            } else if tail.ends_with([' ', '.']) {
                tail = tail.trim_end_matches([' ', '.']).to_string();
                note(Code::TrailingDotSpace, "이름 끝의 공백·마침표를 지웠어요".to_string());
            }
        }
        // Cut to length, keeping the tail.
        let whole = utf16_len(&stem) + utf16_len(&tail);
        if whole > u16max || stem.len() + tail.len() > u8max {
            let (t16, t8) = (utf16_len(&tail), tail.len());
            if t16 >= u16max || t8 >= u8max {
                // The tail alone is too long: keep only a short end of it.
                let keep = cut(&tail, u16max / 2, u8max / 2).to_string();
                tail = keep;
            }
            let (t16, t8) = (utf16_len(&tail), tail.len());
            let kept = cut(&stem, u16max - t16, u8max - t8).to_string();
            note(Code::TooLong, format!("이름이 너무 길어 앞에서부터 {}자만 남겼어요", kept.chars().count()));
            stem = kept;
            continue;
        }
        let name = format!("{stem}{tail}");
        // Empty and dot names.
        if name.is_empty() || name == "." || name == ".." {
            stem = format!("{rep}{stem}");
            note(Code::Empty, "이름이 비어 '_'로 채웠어요".to_string());
            continue;
        }
        // Device names and OneDrive's reserved whole names: put the replacement before the
        // first period.
        let reserved = rows(os).any(|r| {
            r.level == Level::Error
                && match r.test {
                    Test::DeviceStem(list) => list.iter().any(|d| ascii_eq(device_stem(&name), d)),
                    Test::WholeName(list) => list.iter().any(|d| ascii_eq(&name, d)),
                    _ => false,
                }
        });
        if reserved {
            let dot = name.find('.').unwrap_or(name.len());
            if dot <= stem.len() {
                stem.insert(dot, rep);
            } else {
                stem.push(rep);
            }
            let d = device_stem(&name);
            let r = rep.to_string();
            note(Code::Reserved, format!("'{d}'{} 예약된 이름이라 '{rep}'{} 붙였어요", ko::eun(d), ko::eul(&r)));
            continue;
        }
        if check(&name, os).iter().all(|i| i.level != Level::Error) {
            return (name, fixes);
        }
        // Anything else: start over from a replacement character.
        stem = rep.to_string();
    }
    let name = format!("{stem}{tail}");
    if is_valid(&name, os) {
        (name, fixes)
    } else {
        note(Code::Empty, "이름을 고칠 수 없어 '_'로 바꿨어요".to_string());
        (rep.to_string(), fixes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(name: &str, os: Os) -> Vec<&'static str> {
        check(name, os).iter().filter(|i| i.level == Level::Error).map(|i| i.code.name()).collect()
    }

    #[test]
    fn windows_basics() {
        assert_eq!(codes("보고서.hwp", Os::Windows), Vec::<&str>::new());
        assert_eq!(codes("CON", Os::Windows), ["reserved_name"]);
        assert_eq!(codes("con.txt", Os::Windows), ["reserved_name"]);
        assert_eq!(codes("NUL .tar.gz", Os::Windows), ["reserved_name"]);
        assert_eq!(codes("COM¹.txt", Os::Windows), ["reserved_name"]);
        assert_eq!(codes("COM0.txt", Os::Windows), Vec::<&str>::new());
        assert_eq!(codes("COM0.txt", Os::OneDrive), ["reserved_name"]);
        assert_eq!(codes("CONSOLE.txt", Os::Windows), Vec::<&str>::new());
        assert_eq!(codes("a.", Os::Windows), ["trailing_dot_space"]);
        assert_eq!(codes("a ", Os::Windows), ["trailing_dot_space"]);
        assert_eq!(codes("a.", Os::Linux), Vec::<&str>::new());
        assert_eq!(codes("a:b", Os::Windows), ["forbidden_char"]);
        assert_eq!(codes("a:b", Os::MacOs), ["forbidden_char"]);
        assert_eq!(codes("a:b", Os::Linux), Vec::<&str>::new());
        assert_eq!(codes("a:b", Os::All), ["forbidden_char"]);
    }

    #[test]
    fn fixes() {
        let (n, _) = make_valid("CON", ".txt", Os::Windows, '_');
        assert_eq!(n, "CON_.txt");
        let (n, _) = make_valid("a:b", "", Os::Windows, '_');
        assert_eq!(n, "a_b");
        let (n, _) = make_valid("a.", "", Os::Windows, '_');
        assert_eq!(n, "a");
        let (n, _) = make_valid("...", "", Os::Windows, '_');
        assert_eq!(n, "_");
        let (n, _) = make_valid(".lock", "", Os::OneDrive, '_');
        assert_eq!(n, "_.lock");
        let long: String = core::iter::repeat_n('가', 300).collect();
        let (n, _) = make_valid(&long, ".hwp", Os::Linux, '_');
        assert_eq!(n.len(), 83 * 3 + 4);
    }

    #[test]
    fn keys() {
        assert_eq!(key("a.TXT", Os::Windows), key("A.txt", Os::Windows));
        assert_ne!(key("a.TXT", Os::Linux), key("A.txt", Os::Linux));
        assert_eq!(key("한", Os::MacOs), key(&norm::nfd("한"), Os::MacOs));
        assert_ne!(key("한", Os::Windows), key(&norm::nfd("한"), Os::Windows));
    }
}
