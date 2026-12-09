//! The format table. Every export shape KakaoTalk is known to write is one
//! entry here; SPEC.md gives the source of each line. When KakaoTalk changes a
//! shape, the fix is one line in this file: the parser, the detector and the
//! writer ([`crate::render`]) all read the same patterns.

use crate::pattern::T::{self, *};

/// An export format: device family and language setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Format {
    /// Windows PC, Korean: `[이름] [오후 3:04] 내용` under
    /// `--------------- 2024년 1월 1일 월요일 ---------------`.
    PcKo,
    /// Windows PC, English: `[Name] [3:04 PM] text` under
    /// `--------------- Monday, January 1, 2024 ---------------`.
    PcEn,
    /// Android, Korean: `2024년 1월 1일 오후 3:04, 이름 : 내용`.
    AndroidKo,
    /// Android, English: `January 1, 2024, 3:04 PM, Name : text`.
    AndroidEn,
    /// iPhone, Korean: `2024. 1. 1. 오후 3:04, 이름 : 내용` (or 24-hour `15:04`).
    IosKo,
    /// iPhone, English: `Jan 1, 2024 at 3:04 PM, Name : text` (or `Jan 1, 2024 15:04`).
    IosEn,
    /// Newer Korean mobile export seen once: `2024-01-01 오후 3:04, 이름 : 내용`.
    MobileKoDash,
    /// PC / Mac CSV: `Date,User,Message` with `2024-01-01 15:04:22` dates.
    Csv,
    /// Nothing matched.
    Unknown,
}

impl Format {
    /// Every format the reader knows, in detection tie-break order.
    pub const ALL: [Format; 8] = [
        Format::PcKo,
        Format::PcEn,
        Format::AndroidKo,
        Format::AndroidEn,
        Format::IosKo,
        Format::IosEn,
        Format::MobileKoDash,
        Format::Csv,
    ];
    /// The line-based (`.txt`) formats.
    pub const TXT: [Format; 7] = [
        Format::PcKo,
        Format::PcEn,
        Format::AndroidKo,
        Format::AndroidEn,
        Format::IosKo,
        Format::IosEn,
        Format::MobileKoDash,
    ];

    /// Stable id used by the CLI and JSON (`pc-ko`, `android-en`, `csv`, ...).
    pub fn id(self) -> &'static str {
        match self {
            Format::PcKo => "pc-ko",
            Format::PcEn => "pc-en",
            Format::AndroidKo => "android-ko",
            Format::AndroidEn => "android-en",
            Format::IosKo => "ios-ko",
            Format::IosEn => "ios-en",
            Format::MobileKoDash => "mobile-ko-dash",
            Format::Csv => "csv",
            Format::Unknown => "unknown",
        }
    }

    /// Inverse of [`Format::id`].
    pub fn from_id(id: &str) -> Option<Format> {
        Format::ALL
            .into_iter()
            .chain([Format::Unknown])
            .find(|f| f.id() == id)
    }

    /// Plain Korean name for a user interface.
    pub fn label_ko(self) -> &'static str {
        match self {
            Format::PcKo => "PC(윈도우) 한국어",
            Format::PcEn => "PC(윈도우) 영어",
            Format::AndroidKo => "안드로이드 한국어",
            Format::AndroidEn => "안드로이드 영어",
            Format::IosKo => "아이폰 한국어",
            Format::IosEn => "아이폰 영어",
            Format::MobileKoDash => "모바일 한국어(새 날짜 모양)",
            Format::Csv => "PC·맥 CSV",
            Format::Unknown => "알 수 없음",
        }
    }

    /// English-language setting (English titles and system phrases).
    pub fn english(self) -> bool {
        matches!(self, Format::PcEn | Format::AndroidEn | Format::IosEn)
    }

    /// Message lines carry their own date (every format but PC `.txt`).
    pub fn dated_lines(self) -> bool {
        !matches!(self, Format::PcKo | Format::PcEn)
    }

    pub(crate) fn spec(self) -> Option<&'static Spec> {
        Some(match self {
            Format::PcKo => &PC_KO,
            Format::PcEn => &PC_EN,
            Format::AndroidKo => &ANDROID_KO,
            Format::AndroidEn => &ANDROID_EN,
            Format::IosKo => &IOS_KO,
            Format::IosEn => &IOS_EN,
            Format::MobileKoDash => &MOBILE_KO_DASH,
            Format::Csv | Format::Unknown => return None,
        })
    }
}

/// Line patterns of one `.txt` format. The first alternative of each list is
/// the canonical shape the writer produces.
pub(crate) struct Spec {
    /// Message lines: time, sender, first line of the text.
    pub msg: &'static [&'static [T]],
    /// System lines with a time stamp and no sender (mobile formats).
    pub sys: &'static [&'static [T]],
    /// Day dividers.
    pub day: &'static [&'static [T]],
}

// ---- day dividers -----------------------------------------------------------
const DAY_PC_KO: &[T] = &[
    Dash,
    Sp,
    Y,
    L("년 "),
    Mo,
    L("월 "),
    D,
    L("일 "),
    WdKo,
    Sp,
    Dash,
];
const DAY_PC_EN: &[T] = &[
    Dash,
    Sp,
    WdEn,
    L(", "),
    MonName,
    Sp,
    D,
    L(", "),
    Y,
    Sp,
    Dash,
];
const DAY_KO: &[T] = &[Y, L("년 "), Mo, L("월 "), D, L("일 "), WdKo];
const DAY_KO_DOTS: &[T] = &[Y, L(". "), Mo, L(". "), D, L(". "), WdKo];
const DAY_EN: &[T] = &[WdEn, L(", "), MonName, Sp, D, L(", "), Y];

// ---- Windows PC ---------------------------------------------------------------
const PC_KO: Spec = Spec {
    msg: &[&[L("["), Name("] ["), ApKo, Sp, H12, L(":"), Mi, L("]"), Text]],
    sys: &[],
    day: &[DAY_PC_KO],
};
const PC_EN: Spec = Spec {
    msg: &[&[L("["), Name("] ["), H12, L(":"), Mi, Sp, ApEn, L("]"), Text]],
    sys: &[],
    day: &[DAY_PC_EN],
};

// ---- Android -------------------------------------------------------------------
const ANDROID_KO: Spec = Spec {
    msg: &[&[
        Y,
        L("년 "),
        Mo,
        L("월 "),
        D,
        L("일 "),
        ApKo,
        Sp,
        H12,
        L(":"),
        Mi,
        L(", "),
        Name(" :"),
        Text,
    ]],
    sys: &[&[
        Y,
        L("년 "),
        Mo,
        L("월 "),
        D,
        L("일 "),
        ApKo,
        Sp,
        H12,
        L(":"),
        Mi,
        L(", "),
        Rest,
    ]],
    day: &[DAY_KO],
};
const ANDROID_EN: Spec = Spec {
    msg: &[&[
        MonName,
        Sp,
        D,
        L(", "),
        Y,
        L(", "),
        H12,
        L(":"),
        Mi,
        Sp,
        ApEn,
        L(", "),
        Name(" :"),
        Text,
    ]],
    sys: &[&[
        MonName,
        Sp,
        D,
        L(", "),
        Y,
        L(", "),
        H12,
        L(":"),
        Mi,
        Sp,
        ApEn,
        L(", "),
        Rest,
    ]],
    day: &[DAY_EN],
};

// ---- iPhone ----------------------------------------------------------------------
const IOS_KO: Spec = Spec {
    msg: &[
        &[
            Y,
            L(". "),
            Mo,
            L(". "),
            D,
            L(". "),
            ApKo,
            Sp,
            H12,
            L(":"),
            Mi,
            OptSec,
            L(", "),
            Name(" :"),
            Text,
        ],
        &[
            Y,
            L(". "),
            Mo,
            L(". "),
            D,
            L(". "),
            H24,
            L(":"),
            Mi,
            OptSec,
            L(", "),
            Name(" :"),
            Text,
        ],
    ],
    sys: &[
        &[
            Y,
            L(". "),
            Mo,
            L(". "),
            D,
            L(". "),
            ApKo,
            Sp,
            H12,
            L(":"),
            Mi,
            OptSec,
            L(": "),
            Rest,
        ],
        &[
            Y,
            L(". "),
            Mo,
            L(". "),
            D,
            L(". "),
            H24,
            L(":"),
            Mi,
            OptSec,
            L(": "),
            Rest,
        ],
        &[
            Y,
            L(". "),
            Mo,
            L(". "),
            D,
            L(". "),
            ApKo,
            Sp,
            H12,
            L(":"),
            Mi,
            OptSec,
            L(", "),
            Rest,
        ],
        &[
            Y,
            L(". "),
            Mo,
            L(". "),
            D,
            L(". "),
            H24,
            L(":"),
            Mi,
            OptSec,
            L(", "),
            Rest,
        ],
    ],
    day: &[DAY_KO, DAY_KO_DOTS],
};
const IOS_EN: Spec = Spec {
    msg: &[
        &[
            MonAbbr,
            Sp,
            D,
            L(", "),
            Y,
            L(" at "),
            H12,
            L(":"),
            Mi,
            Sp,
            ApEn,
            L(", "),
            Name(" :"),
            Text,
        ],
        &[
            MonAbbr,
            Sp,
            D,
            L(", "),
            Y,
            Sp,
            H24,
            L(":"),
            Mi,
            L(", "),
            Name(" :"),
            Text,
        ],
    ],
    sys: &[
        &[
            MonAbbr,
            Sp,
            D,
            L(", "),
            Y,
            L(" at "),
            H12,
            L(":"),
            Mi,
            Sp,
            ApEn,
            L(": "),
            Rest,
        ],
        &[
            MonAbbr,
            Sp,
            D,
            L(", "),
            Y,
            Sp,
            H24,
            L(":"),
            Mi,
            L(": "),
            Rest,
        ],
        &[
            MonAbbr,
            Sp,
            D,
            L(", "),
            Y,
            L(" at "),
            H12,
            L(":"),
            Mi,
            Sp,
            ApEn,
            L(", "),
            Rest,
        ],
        &[
            MonAbbr,
            Sp,
            D,
            L(", "),
            Y,
            Sp,
            H24,
            L(":"),
            Mi,
            L(", "),
            Rest,
        ],
    ],
    day: &[DAY_EN],
};

// ---- newer Korean mobile shape (one observed sample, see SPEC.md) ---------------
const MOBILE_KO_DASH: Spec = Spec {
    msg: &[&[
        Y,
        L("-"),
        Mo2,
        L("-"),
        D2,
        Sp,
        ApKo,
        Sp,
        H12,
        L(":"),
        Mi,
        L(", "),
        Name(" :"),
        Text,
    ]],
    sys: &[&[
        Y,
        L("-"),
        Mo2,
        L("-"),
        D2,
        Sp,
        ApKo,
        Sp,
        H12,
        L(":"),
        Mi,
        L(", "),
        Rest,
    ]],
    day: &[DAY_KO],
};

// ---- CSV dates ----------------------------------------------------------------------
/// Shapes of the `Date` column of CSV exports.
pub(crate) const CSV_DATES: &[&[T]] = &[
    &[Y, L("-"), Mo2, L("-"), D2, Sp, H24, L(":"), Mi, OptSec],
    &[
        Y,
        L("-"),
        Mo2,
        L("-"),
        D2,
        Sp,
        ApKo,
        Sp,
        H12,
        L(":"),
        Mi,
        OptSec,
    ],
    &[
        Y,
        L(". "),
        Mo,
        L(". "),
        D,
        L(". "),
        ApKo,
        Sp,
        H12,
        L(":"),
        Mi,
        OptSec,
    ],
    &[Y, L(". "), Mo, L(". "), D, L(". "), H24, L(":"), Mi, OptSec],
];

/// Export title line (first line of a `.txt` export): `<방> 님과 카카오톡 대화`.
/// Returns the room name.
pub(crate) fn title(line: &str) -> Option<&str> {
    for suf in [
        " 님과 카카오톡 대화",
        "님과 카카오톡 대화",
        "과 카카오톡 대화",
    ] {
        if let Some(room) = line.strip_suffix(suf) {
            if !room.is_empty() {
                return Some(room);
            }
        }
    }
    for pre in ["KakaoTalk Chats with ", "Chat with "] {
        if let Some(room) = line.strip_prefix(pre) {
            if !room.is_empty() {
                return Some(room);
            }
        }
    }
    None
}

/// Saved-date line under the title: `저장한 날짜 : ...` / `Date Saved : ...`.
pub(crate) fn saved(line: &str) -> Option<&str> {
    for pre in [
        "저장한 날짜 : ",
        "저장한 날짜: ",
        "저장한 날짜 :",
        "Date Saved : ",
        "Date Saved: ",
        "Date Saved :",
    ] {
        if let Some(rest) = line.strip_prefix(pre) {
            return Some(rest);
        }
    }
    None
}

/// The CSV header row.
pub(crate) fn csv_header(fields: &[&str]) -> bool {
    fields.len() == 3
        && ["date", "user", "message"]
            .iter()
            .zip(fields)
            .all(|(want, got)| got.trim().trim_matches('"').eq_ignore_ascii_case(want))
}
