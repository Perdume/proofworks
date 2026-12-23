//! What [`crate::read`] reports: one [`Check`] per kind of problem.
use alloc::format;
use alloc::string::String;

/// How much a problem matters to a person importing the file into a phone
/// or PC calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Against the standard, but calendar apps read the file the same way.
    Low,
    /// Some apps refuse the file, misread a time, or duplicate events.
    Medium,
    /// Events are lost, shifted or garbled in common apps.
    High,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
        }
    }

    /// `low`, `medium` or `high`.
    pub fn from_name(s: &str) -> Option<Severity> {
        match s {
            "low" => Some(Severity::Low),
            "medium" => Some(Severity::Medium),
            "high" => Some(Severity::High),
            _ => None,
        }
    }
}

macro_rules! checks {
    ($($v:ident $id:literal $sev:ident,)*) => {
        /// One kind of problem. [`Check::id`] is the rule name of the
        /// command line's `--json` output (`icskit/<id>`).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Check { $($v,)* }

        impl Check {
            /// Every check, in the order of this table.
            pub const ALL: &'static [Check] = &[$(Check::$v,)*];

            /// The kebab-case name, e.g. `split-utf8`.
            pub fn id(self) -> &'static str {
                match self { $(Check::$v => $id,)* }
            }

            pub fn severity(self) -> Severity {
                match self { $(Check::$v => Severity::$sev,)* }
            }
        }
    };
}

checks! {
    NotUtf8 "not-utf8" High,
    SplitUtf8 "split-utf8" High,
    NoCalendar "no-calendar" High,
    Unbalanced "unbalanced" High,
    MissingVersion "missing-version" High,
    MissingDtstart "missing-dtstart" High,
    BadValue "bad-value" High,
    EndNotAfterStart "end-not-after-start" High,
    MixedDateTypes "mixed-date-types" High,
    DtendAndDuration "dtend-and-duration" High,
    DuplicateUid "duplicate-uid" High,
    UnknownTzid "unknown-tzid" High,
    BadLine "bad-line" Medium,
    StrayLine "stray-line" Medium,
    MissingUid "missing-uid" Medium,
    MissingProdid "missing-prodid" Medium,
    MissingVtimezone "missing-vtimezone" Medium,
    NoEvents "no-events" Medium,
    ControlChar "control-char" Medium,
    Bom "bom" Low,
    BareLf "bare-lf" Low,
    LongLine "long-line" Low,
    MissingDtstamp "missing-dtstamp" Low,
    FloatingTime "floating-time" Low,
    UnescapedText "unescaped-text" Low,
    BadEscape "bad-escape" Low,
    EmptySummary "empty-summary" Low,
    OtherComponents "other-components" Low,
}

impl Check {
    /// What the check means, in Korean, for a list of checks.
    pub fn about(self) -> &'static str {
        match self {
            Check::NotUtf8 => "UTF-8이 아닌 글자(옛 한글 CP949 등): 휴대폰 달력에서 한글이 깨짐",
            Check::SplitUtf8 => "줄 접기가 한글 글자를 바이트 중간에서 자름: 줄마다 읽는 앱에서 글자가 깨짐",
            Check::NoCalendar => "BEGIN:VCALENDAR 없음: 달력 파일이 아님",
            Check::Unbalanced => "BEGIN과 END의 짝이 맞지 않음",
            Check::MissingVersion => "VERSION:2.0 없음: 아웃룩 등 일부 앱이 거부",
            Check::MissingDtstart => "시작(DTSTART) 없는 일정: 앱이 건너뜀",
            Check::BadValue => "날짜·시각·기간·반복 값의 형식이 틀림",
            Check::EndNotAfterStart => "끝이 시작보다 앞이거나 같음",
            Check::MixedDateTypes => "하루 종일(날짜)과 시각 있는 값이 섞임",
            Check::DtendAndDuration => "끝(DTEND)과 기간(DURATION)을 함께 씀",
            Check::DuplicateUid => "같은 UID를 쓰는 일정: 가져올 때 하나만 남음",
            Check::UnknownTzid => "알 수 없는 시간대 이름: 앱마다 시각을 다르게 읽음",
            Check::BadLine => "형식이 틀렸거나 한 번만 쓰는 속성을 또 쓴 줄: 읽지 않고 건너뜀",
            Check::StrayLine => "달력 밖의 줄: 읽지 않고 건너뜀",
            Check::MissingUid => "UID 없는 일정: 다시 가져오면 두 번 생김",
            Check::MissingProdid => "PRODID 없음: 규격상 필수",
            Check::MissingVtimezone => "시간대 정의(VTIMEZONE) 없음: 아웃룩에서 시각이 틀릴 수 있음",
            Check::NoEvents => "일정(VEVENT)이 하나도 없음",
            Check::ControlChar => "값에 제어 문자: 일부 앱이 거부",
            Check::Bom => "파일 맨 앞의 BOM",
            Check::BareLf => "줄바꿈이 CRLF가 아님",
            Check::LongLine => "75바이트가 넘는 줄(접지 않음)",
            Check::MissingDtstamp => "DTSTAMP 없거나 틀림: 규격상 필수",
            Check::FloatingTime => "시간대 없는 시각: 휴대폰의 현재 시간대로 읽음",
            Check::UnescapedText => "글에 \\ 없이 쓴 쉼표·세미콜론",
            Check::BadEscape => "규격에 없는 \\ 이스케이프",
            Check::EmptySummary => "제목(SUMMARY) 없는 일정",
            Check::OtherComponents => "할 일(VTODO)·일지(VJOURNAL): 휴대폰 달력 대부분이 안 가져옴",
        }
    }
}

/// One reported problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub check: Check,
    /// The first physical line it was seen on (1-based; 0 for the file).
    pub line: u32,
    /// How many times it was seen (lines, events or values).
    pub count: u32,
    /// What is wrong and what it does, in Korean.
    pub message: String,
}

impl Finding {
    pub fn new(check: Check, line: u32, count: u32, message: String) -> Finding {
        Finding { check, line, count, message }
    }

    pub fn severity(&self) -> Severity {
        self.check.severity()
    }

    /// `icskit/<id>`.
    pub fn rule(&self) -> String {
        format!("icskit/{}", self.check.id())
    }
}
