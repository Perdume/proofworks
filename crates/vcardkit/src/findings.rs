//! What [`crate::read`] reports: one [`Check`] per kind of problem.
use alloc::format;
use alloc::string::String;

/// How much a problem matters to a person importing the file into a phone
/// or into Google, Naver or Outlook contacts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Against the standard, but contact apps read the file the same way.
    Low,
    /// Some apps refuse a contact, lose a field, or import it twice.
    Medium,
    /// Contacts are lost or their names garbled in common apps.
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
        /// command line's `--json` output (`vcardkit/<id>`).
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
    Utf16 "utf16" High,
    NotUtf8 "not-utf8" High,
    SplitUtf8 "split-utf8" High,
    LegacyCharset "legacy-charset" High,
    NoVcard "no-vcard" High,
    Unbalanced "unbalanced" High,
    BadVersion "bad-version" High,
    BadQp "bad-qp" High,
    MissingVersion "missing-version" Medium,
    NoName "no-name" Medium,
    MissingFn "missing-fn" Medium,
    MissingN "missing-n" Medium,
    EmptyContact "empty-contact" Medium,
    BadPhone "bad-phone" Medium,
    DuplicateContact "duplicate-contact" Medium,
    NoCharset "no-charset" Medium,
    BadBday "bad-bday" Medium,
    BadEmail "bad-email" Medium,
    HugePhoto "huge-photo" Medium,
    BadLine "bad-line" Medium,
    StrayLine "stray-line" Medium,
    ControlChar "control-char" Medium,
    Bom "bom" Low,
    BareLf "bare-lf" Low,
    LongLine "long-line" Low,
    QpSplitChar "qp-split-char" Low,
    OldEncoding "old-encoding" Low,
    BareParam "bare-param" Low,
    BadEscape "bad-escape" Low,
    UnescapedText "unescaped-text" Low,
}

impl Check {
    /// What the check means, in Korean, for a list of checks.
    pub fn about(self) -> &'static str {
        match self {
            Check::Utf16 => "UTF-16으로 저장한 파일(메모장·엑셀의 '유니코드'): 안드로이드에서 가져오지 못함",
            Check::NotUtf8 => "UTF-8이 아닌 글자(옛 한글 CP949·EUC-KR 등): 휴대폰 연락처에서 이름이 깨짐",
            Check::SplitUtf8 => "줄 접기가 한글 글자를 바이트 중간에서 자름: 줄마다 읽는 앱에서 글자가 깨짐",
            Check::LegacyCharset => "CHARSET=EUC-KR·ks_c_5601-1987 같은 옛 문자 집합: 아이폰·구글에서 한글이 깨짐",
            Check::NoVcard => "BEGIN:VCARD 없음: 연락처 파일이 아님",
            Check::Unbalanced => "BEGIN:VCARD와 END:VCARD의 짝이 맞지 않음: 연락처가 빠짐",
            Check::BadVersion => "VERSION이 2.1·3.0·4.0이 아님: 휴대폰이 거부",
            Check::BadQp => "틀린 QUOTED-PRINTABLE 값: 글자가 빠지거나 깨짐",
            Check::MissingVersion => "VERSION 없는 연락처: 일부 앱이 거부",
            Check::NoName => "이름(FN·N)도 회사(ORG)도 없는 연락처: '이름 없음'으로 보임",
            Check::MissingFn => "표시 이름(FN) 없음: vCard 3.0·4.0의 필수 항목",
            Check::MissingN => "이름 칸(N) 없음: vCard 2.1·3.0의 필수 항목, 아이폰에서 이름이 빌 수 있음",
            Check::EmptyContact => "내용이 하나도 없는 빈 연락처",
            Check::BadPhone => "전화번호로 읽을 수 없는 값(글자, 자리 수, 없는 지역번호)",
            Check::DuplicateContact => "휴대폰 번호가 같은 연락처: 가져오면 중복됨",
            Check::NoCharset => "vCard 2.1에서 CHARSET 없이 쓴 한글: 옛 안드로이드·아웃룩에서 깨짐",
            Check::BadBday => "읽을 수 없는 생일 날짜: 생일이 표시되지 않음",
            Check::BadEmail => "이메일 주소가 아닌 값",
            Check::HugePhoto => "1MB가 넘는 사진: 사진이 빠지거나 가져오기가 실패할 수 있음",
            Check::BadLine => "형식이 틀린 줄: 읽지 않고 건너뜀",
            Check::StrayLine => "연락처 밖의 줄: 읽지 않고 건너뜀",
            Check::ControlChar => "값에 제어 문자: 일부 앱이 거부",
            Check::Bom => "파일 맨 앞의 BOM",
            Check::BareLf => "줄바꿈이 CRLF가 아님",
            Check::LongLine => "75바이트가 넘는 줄(접지 않음)",
            Check::QpSplitChar => "QUOTED-PRINTABLE 줄 나눔이 글자 하나를 가름",
            Check::OldEncoding => "vCard 3.0·4.0에서 쓴 2.1 방식(QUOTED-PRINTABLE·CHARSET)",
            Check::BareParam => "vCard 3.0·4.0에서 TYPE= 없이 쓴 매개변수(TEL;CELL)",
            Check::BadEscape => "규격에 없는 \\ 이스케이프",
            Check::UnescapedText => "글에 \\ 없이 쓴 쉼표·세미콜론",
        }
    }
}

/// One reported problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub check: Check,
    /// The first physical line it was seen on (1-based; 0 for the file).
    pub line: u32,
    /// How many times it was seen (lines, contacts or values).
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

    /// `vcardkit/<id>`.
    pub fn rule(&self) -> String {
        format!("vcardkit/{}", self.check.id())
    }
}
