//! What [`crate::read`] reports: one [`Check`] per kind of problem.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

/// How much a problem matters to a person turning an API answer into a
/// spreadsheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Worth knowing; the table is complete and correct.
    Low,
    /// The cells are correct but the table is not the whole answer once:
    /// values or rows are missing or there twice, or a limit was reached.
    Medium,
    /// No table: the file could not be read, or the API answered with an
    /// error instead of data.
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
        /// command line's `--json` output (`treeflat/<id>`).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Check { $($v,)* }

        impl Check {
            /// Every check, in the order of this table.
            pub const ALL: &'static [Check] = &[$(Check::$v,)*];

            /// The kebab-case name, e.g. `api-error`.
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
    ApiError "api-error" High,
    ParseError "parse-error" High,
    NotUtf8 "not-utf8" High,
    NotJsonXml "not-json-xml" High,
    HtmlPage "html-page" High,
    Empty "empty" High,
    TooDeep "too-deep" High,
    PathNotFound "path-not-found" High,
    PartialPage "partial-page" Medium,
    RepeatedPage "repeated-page" Medium,
    OutsideList "outside-list" Medium,
    ExplodeCapped "explode-capped" Medium,
    JoinCapped "join-capped" Medium,
    BadUtf16 "bad-utf16" Medium,
    NoData "no-data" Low,
    SingleRecordObject "single-record-object" Low,
    DuplicateKey "duplicate-key" Low,
    SameColumn "same-column" Low,
    ControlChar "control-char" Low,
    BadEscape "bad-escape" Low,
    LoneSurrogate "lone-surrogate" Low,
    LeadingZeroNumber "leading-zero-number" Low,
    NonStandardNumber "non-standard-number" Low,
    UnknownEntity "unknown-entity" Low,
    BareAmpersand "bare-ampersand" Low,
    Dtd "dtd" Low,
    DeclaredEncoding "declared-encoding" Low,
    DifferentPaths "different-paths" Low,
}

impl Check {
    /// What the check means, in Korean, for a list of checks.
    pub fn about(self) -> &'static str {
        match self {
            Check::ApiError => "API가 데이터 대신 오류를 돌려줌(인증키 미등록, 요청 한도 초과, 잘못된 요청 변수 등)",
            Check::ParseError => "JSON·XML 문법 오류: 표를 만들 수 없음",
            Check::NotUtf8 => "UTF-8이 아닌 파일(옛 한글 EUC-KR·CP949 등): 먼저 UTF-8로 바꿔야 함",
            Check::NotJsonXml => "JSON도 XML도 아닌 응답(오류 문구 등)",
            Check::HtmlPage => "데이터 대신 웹 페이지(HTML)가 옴: 주소나 인증키 문제",
            Check::Empty => "빈 파일",
            Check::TooDeep => "중첩이 너무 깊음(256단계 초과)",
            Check::PathNotFound => "지정한 경로(--path)가 문서에 없음",
            Check::PartialPage => "전체 건수(totalCount)보다 적게 받음: 다른 페이지가 더 있음",
            Check::RepeatedPage => "여러 파일에 같은 페이지가 두 번 있거나 전체 건수(totalCount)보다 많이 모임: 행이 겹쳤을 수 있음",
            Check::OutsideList => "찾은 목록 밖에 있는 값이 표에 없음: 목록 위치(--path)를 $로 하면 문서 전체를 담음",
            Check::ExplodeCapped => "배열 펼치기(--explode)로 행이 너무 많아져 일부는 펼치지 않음",
            Check::JoinCapped => "배열 합치기(--join)로 빈 자리가 너무 많아져 일부는 번호를 붙인 열로 둠",
            Check::BadUtf16 => "깨진 UTF-16: 일부 글자를 �로 바꿈",
            Check::NoData => "결과가 0건",
            Check::SingleRecordObject => "결과가 1건이라 목록 대신 객체 하나로 옴: 1행으로 읽음",
            Check::DuplicateKey => "JSON 객체에 같은 키가 두 번 이상: 마지막 값을 씀",
            Check::SameColumn => "열 이름이 겹침(키에 점이 들어 있음): 뒤의 값을 씀",
            Check::ControlChar => "문자열에 제어 문자: 그대로 둠",
            Check::BadEscape => "규격에 없는 \\ 이스케이프: 글자 그대로 둠",
            Check::LoneSurrogate => "짝 없는 \\uD800~\\uDFFF: �로 바꿈",
            Check::LeadingZeroNumber => "JSON 숫자 앞에 0(00123): 쓴 그대로 둠",
            Check::NonStandardNumber => "JSON 규격에 없는 NaN·Infinity: 쓴 그대로 둠",
            Check::UnknownEntity => "XML에 정의되지 않은 엔티티(&nbsp; 등): 쓴 그대로 둠",
            Check::BareAmpersand => "XML 글에 이스케이프하지 않은 &: 그대로 둠",
            Check::Dtd => "XML DOCTYPE 안의 정의는 쓰지 않음",
            Check::DeclaredEncoding => "선언한 인코딩(EUC-KR 등)과 달리 UTF-8로 읽음",
            Check::DifferentPaths => "여러 파일의 목록 위치가 서로 다름",
        }
    }
}

/// One reported problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub check: Check,
    /// The line it was first seen on (1-based; 0 for the whole file).
    pub line: u32,
    /// How many times it was seen.
    pub count: u32,
    /// What is wrong and what was done about it, in Korean.
    pub message: String,
}

impl Finding {
    pub fn new(check: Check, line: u32, message: String) -> Finding {
        Finding { check, line, count: 1, message }
    }

    pub fn severity(&self) -> Severity {
        self.check.severity()
    }

    /// `treeflat/<id>`.
    pub fn rule(&self) -> String {
        format!("treeflat/{}", self.check.id())
    }

    /// The order findings are listed in: severity (high first), then line,
    /// then check.
    pub(crate) fn order(&self, other: &Finding) -> Ordering {
        other.severity().cmp(&self.severity()).then(self.line.cmp(&other.line)).then(self.check.cmp(&other.check))
    }
}

/// At most this many findings of one check are listed; the rest are
/// counted in one more finding of the same check.
pub const MAX_PER_CHECK: usize = 50;

/// Collects findings: the first [`MAX_PER_CHECK`] of each check, then a
/// count.
#[derive(Default)]
pub(crate) struct Sink {
    list: Vec<Finding>,
    listed: [u32; 32],
    extra: Vec<(Check, u32, u32)>,
}

impl Sink {
    pub fn add(&mut self, check: Check, line: u32, message: String) {
        self.add_lazy(check, line, || message);
    }

    /// Like [`Sink::add`], building the message only when it is listed.
    pub fn add_lazy(&mut self, check: Check, line: u32, message: impl FnOnce() -> String) {
        if self.full(check) {
            match self.extra.iter_mut().find(|e| e.0 == check) {
                Some(e) => e.2 += 1,
                None => self.extra.push((check, line, 1)),
            }
        } else {
            self.listed[check as usize] += 1;
            self.list.push(Finding::new(check, line, message()));
        }
    }

    /// True when another finding of `check` would only be counted.
    pub fn full(&self, check: Check) -> bool {
        self.listed[check as usize] as usize >= MAX_PER_CHECK
    }

    pub fn has(&self, check: Check) -> bool {
        self.listed[check as usize] > 0
    }

    /// Sorted by [`Finding::order`].
    pub fn finish(mut self) -> Vec<Finding> {
        for (check, line, n) in self.extra {
            let mut f = Finding::new(check, line, format!("같은 문제가 {n}건 더 있어요"));
            f.count = n;
            self.list.push(f);
        }
        self.list.sort_by(Finding::order);
        self.list
    }
}
