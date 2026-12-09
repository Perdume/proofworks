//! What a scan finds: places where content sits ([`Place`]), findings per place
//! ([`Finding`]), and every piece of text with where it lives ([`TextItem`]), so a
//! personal-data detector can run over it and a masker can rewrite it.

use alloc::string::String;
use alloc::vec::Vec;

/// Where content sits in a document, from the point of view of someone looking at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    /// Cells someone opening the file sees.
    VisibleCells,
    /// Body text of a document or slide (Word, PowerPoint).
    VisibleText,
    HiddenSheet,
    VeryHiddenSheet,
    HiddenRows,
    HiddenColumns,
    FilteredRows,
    CollapsedGroup,
    /// A number format such as `;;;` that displays nothing.
    InvisibleFormat,
    /// Font colour (almost) the same as the cell background.
    FadedText,
    TinyText,
    /// Values in cells covered by a merged range (only the top-left one shows).
    MergedAway,
    OutsidePrintArea,
    HeaderFooter,
    Comments,
    ThreadedComments,
    PivotCache,
    ChartCache,
    ExternalLink,
    Revisions,
    UnusedStrings,
    HiddenName,
    DefinedName,
    DocProperties,
    CustomProperties,
    People,
    Embedded,
    ImageMetadata,
    Thumbnail,
    ShapeText,
    HiddenShape,
    AltText,
    Hyperlinks,
    DataConnections,
    CustomXml,
    PrinterSettings,
    DataValidation,
    Macros,
    Signature,
    WebExtension,
    RichData,
    /// Parts in the container that nothing refers to: no program shows them.
    OrphanParts,
    Unreadable,
    // Word
    TrackedChanges,
    HiddenText,
    DocVariables,
    TemplatePath,
    // PowerPoint
    SpeakerNotes,
    HiddenSlide,
    OffSlide,
}

/// UI grouping of places.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    Visible,
    Sheets,
    Cells,
    Notes,
    Copies,
    Names,
    Info,
    Objects,
    Risk,
}

impl Group {
    pub fn id(self) -> &'static str {
        match self {
            Group::Visible => "visible",
            Group::Sheets => "sheets",
            Group::Cells => "cells",
            Group::Notes => "notes",
            Group::Copies => "copies",
            Group::Names => "names",
            Group::Info => "info",
            Group::Objects => "objects",
            Group::Risk => "risk",
        }
    }
    pub fn label_ko(self) -> &'static str {
        match self {
            Group::Visible => "보이는 곳",
            Group::Sheets => "숨긴 시트·슬라이드",
            Group::Cells => "안 보이게 한 칸·글",
            Group::Notes => "메모·변경 기록",
            Group::Copies => "다른 곳에 남은 데이터 사본",
            Group::Names => "이름 정의",
            Group::Info => "문서 정보",
            Group::Objects => "그림·도형·포함 파일",
            Group::Risk => "기타 확인할 것",
        }
    }
}

pub const ALL_PLACES: &[Place] = &[
    Place::VisibleCells,
    Place::VisibleText,
    Place::HiddenSheet,
    Place::VeryHiddenSheet,
    Place::HiddenRows,
    Place::HiddenColumns,
    Place::FilteredRows,
    Place::CollapsedGroup,
    Place::InvisibleFormat,
    Place::FadedText,
    Place::TinyText,
    Place::MergedAway,
    Place::OutsidePrintArea,
    Place::HeaderFooter,
    Place::Comments,
    Place::ThreadedComments,
    Place::PivotCache,
    Place::ChartCache,
    Place::ExternalLink,
    Place::Revisions,
    Place::UnusedStrings,
    Place::HiddenName,
    Place::DefinedName,
    Place::DocProperties,
    Place::CustomProperties,
    Place::People,
    Place::Embedded,
    Place::ImageMetadata,
    Place::Thumbnail,
    Place::ShapeText,
    Place::HiddenShape,
    Place::AltText,
    Place::Hyperlinks,
    Place::DataConnections,
    Place::CustomXml,
    Place::PrinterSettings,
    Place::DataValidation,
    Place::Macros,
    Place::Signature,
    Place::WebExtension,
    Place::RichData,
    Place::OrphanParts,
    Place::Unreadable,
    Place::TrackedChanges,
    Place::HiddenText,
    Place::DocVariables,
    Place::TemplatePath,
    Place::SpeakerNotes,
    Place::HiddenSlide,
    Place::OffSlide,
];

impl Place {
    /// Stable identifier (JSON, tests, CLI).
    pub fn id(self) -> &'static str {
        match self {
            Place::VisibleCells => "visible-cells",
            Place::VisibleText => "visible-text",
            Place::HiddenSheet => "hidden-sheet",
            Place::VeryHiddenSheet => "very-hidden-sheet",
            Place::HiddenRows => "hidden-rows",
            Place::HiddenColumns => "hidden-columns",
            Place::FilteredRows => "filtered-rows",
            Place::CollapsedGroup => "collapsed-group",
            Place::InvisibleFormat => "invisible-format",
            Place::FadedText => "faded-text",
            Place::TinyText => "tiny-text",
            Place::MergedAway => "merged-away",
            Place::OutsidePrintArea => "outside-print-area",
            Place::HeaderFooter => "header-footer",
            Place::Comments => "comments",
            Place::ThreadedComments => "threaded-comments",
            Place::PivotCache => "pivot-cache",
            Place::ChartCache => "chart-cache",
            Place::ExternalLink => "external-link",
            Place::Revisions => "revisions",
            Place::UnusedStrings => "unused-strings",
            Place::HiddenName => "hidden-name",
            Place::DefinedName => "defined-name",
            Place::DocProperties => "doc-properties",
            Place::CustomProperties => "custom-properties",
            Place::People => "people",
            Place::Embedded => "embedded",
            Place::ImageMetadata => "image-metadata",
            Place::Thumbnail => "thumbnail",
            Place::ShapeText => "shape-text",
            Place::HiddenShape => "hidden-shape",
            Place::AltText => "alt-text",
            Place::Hyperlinks => "hyperlinks",
            Place::DataConnections => "data-connections",
            Place::CustomXml => "custom-xml",
            Place::PrinterSettings => "printer-settings",
            Place::DataValidation => "data-validation",
            Place::Macros => "macros",
            Place::Signature => "signature",
            Place::WebExtension => "web-extension",
            Place::RichData => "rich-data",
            Place::OrphanParts => "orphan-parts",
            Place::Unreadable => "unreadable",
            Place::TrackedChanges => "tracked-changes",
            Place::HiddenText => "hidden-text",
            Place::DocVariables => "doc-variables",
            Place::TemplatePath => "template-path",
            Place::SpeakerNotes => "speaker-notes",
            Place::HiddenSlide => "hidden-slide",
            Place::OffSlide => "off-slide",
        }
    }

    pub fn from_id(id: &str) -> Option<Place> {
        ALL_PLACES.iter().copied().find(|p| p.id() == id)
    }

    pub fn group(self) -> Group {
        use Place::*;
        match self {
            VisibleCells | VisibleText => Group::Visible,
            HiddenSheet | VeryHiddenSheet | HiddenSlide => Group::Sheets,
            HiddenRows | HiddenColumns | FilteredRows | CollapsedGroup | InvisibleFormat | FadedText | TinyText
            | MergedAway | OutsidePrintArea | HeaderFooter | HiddenText | OffSlide => Group::Cells,
            Comments | ThreadedComments | Revisions | TrackedChanges | SpeakerNotes => Group::Notes,
            PivotCache | ChartCache | ExternalLink | UnusedStrings | RichData | OrphanParts => Group::Copies,
            HiddenName | DefinedName => Group::Names,
            DocProperties | CustomProperties | People | Hyperlinks | DataConnections | CustomXml | PrinterSettings
            | DocVariables | TemplatePath => Group::Info,
            Embedded | ImageMetadata | Thumbnail | ShapeText | HiddenShape | AltText => Group::Objects,
            DataValidation | Macros | Signature | WebExtension | Unreadable => Group::Risk,
        }
    }

    /// Content someone opening the document does not see without looking for it.
    pub fn is_hidden(self) -> bool {
        !matches!(self, Place::VisibleCells | Place::VisibleText)
    }

    pub fn label_ko(self) -> &'static str {
        use Place::*;
        match self {
            VisibleCells => "보이는 칸",
            VisibleText => "본문",
            HiddenSheet => "숨긴 시트",
            VeryHiddenSheet => "아주 숨긴 시트",
            HiddenRows => "숨긴 행",
            HiddenColumns => "숨긴 열",
            FilteredRows => "필터로 가린 행",
            CollapsedGroup => "그룹으로 접은 행·열",
            InvisibleFormat => "표시 형식으로 지운 칸",
            FadedText => "배경과 같은 색 글씨",
            TinyText => "아주 작은 글씨",
            MergedAway => "병합으로 가려진 칸",
            OutsidePrintArea => "인쇄 영역 밖 칸",
            HeaderFooter => "머리글·바닥글",
            Comments => "메모",
            ThreadedComments => "대화형 메모",
            PivotCache => "피벗 표 원본 사본",
            ChartCache => "차트에 저장된 값",
            ExternalLink => "외부 파일 연결에 저장된 값",
            Revisions => "변경 내용 기록",
            UnusedStrings => "어느 칸에도 안 쓰인 글자",
            HiddenName => "숨긴 이름 정의",
            DefinedName => "이름 정의",
            DocProperties => "문서 속성(작성자 등)",
            CustomProperties => "사용자 지정 속성",
            People => "작성자·공동 작업자 정보",
            Embedded => "포함된 파일·개체",
            ImageMetadata => "사진 정보(촬영 위치 등)",
            Thumbnail => "미리 보기 그림",
            ShapeText => "도형·텍스트 상자 글",
            HiddenShape => "숨긴 도형",
            AltText => "대체 텍스트",
            Hyperlinks => "링크 주소",
            DataConnections => "데이터 연결(서버·경로)",
            CustomXml => "사용자 지정 XML",
            PrinterSettings => "프린터 설정",
            DataValidation => "입력 안내·목록",
            Macros => "매크로",
            Signature => "디지털 서명",
            WebExtension => "추가 기능 데이터",
            RichData => "데이터 형식에 저장된 값",
            OrphanParts => "연결 안 된 파일 조각",
            Unreadable => "읽을 수 없는 부분",
            TrackedChanges => "변경 내용 추적",
            HiddenText => "숨긴 글자",
            DocVariables => "문서 변수",
            TemplatePath => "서식 파일 경로",
            SpeakerNotes => "발표자 메모",
            HiddenSlide => "숨긴 슬라이드",
            OffSlide => "슬라이드 밖 개체",
        }
    }

    /// One plain sentence on why this place matters.
    pub fn explain_ko(self) -> &'static str {
        use Place::*;
        match self {
            VisibleCells => "파일을 열면 바로 보이는 칸입니다.",
            VisibleText => "파일을 열면 바로 보이는 글입니다.",
            HiddenSheet => "시트 탭이 숨겨져 있어 받은 사람이 '숨기기 취소'만 누르면 다 보입니다.",
            VeryHiddenSheet => {
                "엑셀 메뉴로는 숨기기 취소도 안 보이지만 파일 안에는 그대로 있고, 다른 프로그램이나 매크로로 쉽게 꺼낼 수 있습니다."
            }
            HiddenRows => "행 높이를 숨겼을 뿐 값은 그대로 있습니다.",
            HiddenColumns => "열을 숨기거나 너비를 0으로 했을 뿐 값은 그대로 있습니다.",
            FilteredRows => "필터로 걸러진 행은 필터를 풀면 다시 보입니다.",
            CollapsedGroup => "그룹 접기(+/-)로 접어 둔 행·열은 펼치면 보입니다.",
            InvisibleFormat => {
                "';;;' 같은 표시 형식으로 화면에만 안 보이게 한 칸입니다. 칸을 누르면 수식 입력줄에 값이 보입니다."
            }
            FadedText => "글자색을 배경색과 같게 해서 안 보이는 칸입니다.",
            TinyText => "글자 크기가 너무 작아 사실상 안 보이는 칸입니다.",
            MergedAway => "셀 병합 아래에 가려진 칸에 값이 남아 있습니다.",
            OutsidePrintArea => "인쇄·PDF로 내보내면 빠지지만 파일에는 있는 칸입니다.",
            HeaderFooter => "인쇄할 때만 보이는 머리글·바닥글입니다.",
            Comments => "칸에 단 메모입니다. 메모를 쓴 사람 이름도 함께 저장됩니다.",
            ThreadedComments => "대화형 메모와 답글입니다. 작성자 이름·계정이 함께 저장됩니다.",
            PivotCache => "피벗 표는 원본 데이터 전체를 파일 안에 따로 복사해 둡니다. 원본 시트를 지워도 남습니다.",
            ChartCache => "차트는 그린 값을 파일 안에 따로 복사해 둡니다.",
            ExternalLink => "다른 파일을 참조하면 그 파일의 값과 경로가 이 파일에 복사됩니다.",
            Revisions => "공유 통합 문서의 변경 기록에 예전 값과 사람 이름이 남아 있습니다.",
            UnusedStrings => "지금은 어느 칸에도 안 쓰이지만 파일 안 글자 목록에 남은 값입니다.",
            HiddenName => "이름 관리자에도 안 보이게 숨긴 이름 정의입니다.",
            DefinedName => "이름 관리자에 저장된 이름과 값입니다.",
            DocProperties => "파일 속성에 저장된 작성자·마지막 수정한 사람·회사 이름 등입니다.",
            CustomProperties => "파일 속성의 사용자 지정 항목입니다.",
            People => "메모 작성자·공동 작업자의 이름과 계정입니다.",
            Embedded => "파일 안에 다른 파일(엑셀·한글·PDF 등)이 통째로 들어 있습니다.",
            ImageMetadata => "사진 안에 촬영 위치(GPS)·촬영 기기·날짜가 저장돼 있습니다.",
            Thumbnail => "파일 탐색기에 보이는 미리 보기 그림이 저장돼 있습니다.",
            ShapeText => "도형·텍스트 상자에 적힌 글입니다.",
            HiddenShape => "선택 창에서 숨긴 도형·그림입니다.",
            AltText => "그림·도형의 대체 텍스트입니다.",
            Hyperlinks => "링크가 가리키는 주소입니다. 내 컴퓨터 경로나 메일 주소가 드러날 수 있습니다.",
            DataConnections => "데이터 연결에 서버 주소·파일 경로·계정이 저장될 수 있습니다.",
            CustomXml => "문서 관리 시스템 등이 넣은 XML 데이터입니다.",
            PrinterSettings => "마지막에 쓴 프린터 이름(사내 프린터 경로 등)이 저장돼 있습니다.",
            DataValidation => "데이터 유효성 검사의 안내 문구와 목록 값입니다.",
            Macros => "매크로(프로그램 코드)가 들어 있습니다.",
            Signature => "디지털 서명(서명한 사람 정보)이 들어 있습니다.",
            WebExtension => "추가 기능이 파일에 저장한 데이터입니다.",
            RichData => "주식·지리 같은 데이터 형식이나 셀 안 그림에 저장된 값입니다.",
            OrphanParts => {
                "파일 안에 있지만 어디에서도 쓰이지 않는 조각입니다. 엑셀은 안 보여 주지만 압축을 풀면 보입니다."
            }
            Unreadable => "형식이 깨져 읽지 못한 부분입니다. 안을 확인하지 못했습니다.",
            TrackedChanges => "변경 내용 추적으로 지운 글·고친 사람이 남아 있습니다.",
            HiddenText => "'숨김' 글꼴 효과로 화면·인쇄에서 감춘 글입니다.",
            DocVariables => "문서 변수에 저장된 값입니다.",
            TemplatePath => "서식 파일 경로에 컴퓨터 사용자 이름이 드러날 수 있습니다.",
            SpeakerNotes => "슬라이드 아래 발표자 메모입니다.",
            HiddenSlide => "슬라이드 쇼에서 건너뛰도록 숨긴 슬라이드입니다.",
            OffSlide => "슬라이드 밖(보이는 영역 바깥)에 놓인 개체입니다.",
        }
    }
}

/// How the cleaner can deal with a finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    RemoveComments,
    ClearProperties,
    DropPivotRecords,
    RemoveHiddenSheets,
    ClearHiddenCells,
    StripImageMetadata,
    RemoveThumbnail,
    RemovePrinterSettings,
    RemoveExternalCache,
    RemoveRevisions,
    RemoveCustomXml,
    RemoveUnusedStrings,
    RemoveOrphanParts,
    RemoveHiddenNames,
    /// Only masking (or the user) can deal with it.
    MaskOnly,
    /// Nothing to do automatically; shown for information.
    ReportOnly,
}

impl Action {
    pub fn id(self) -> &'static str {
        match self {
            Action::RemoveComments => "remove-comments",
            Action::ClearProperties => "clear-properties",
            Action::DropPivotRecords => "drop-pivot-records",
            Action::RemoveHiddenSheets => "remove-hidden-sheets",
            Action::ClearHiddenCells => "clear-hidden-cells",
            Action::StripImageMetadata => "strip-image-metadata",
            Action::RemoveThumbnail => "remove-thumbnail",
            Action::RemovePrinterSettings => "remove-printer-settings",
            Action::RemoveExternalCache => "remove-external-cache",
            Action::RemoveRevisions => "remove-revisions",
            Action::RemoveCustomXml => "remove-custom-xml",
            Action::RemoveUnusedStrings => "remove-unused-strings",
            Action::RemoveOrphanParts => "remove-orphan-parts",
            Action::RemoveHiddenNames => "remove-hidden-names",
            Action::MaskOnly => "mask-only",
            Action::ReportOnly => "report-only",
        }
    }
}

/// One thing found in one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub place: Place,
    /// Part the content lives in.
    pub part: String,
    /// Sheet, slide or section name when there is one.
    pub sheet: Option<String>,
    /// Number of items (cells, comments, records, properties, files ...).
    pub count: u64,
    /// One plain Korean sentence.
    pub summary: String,
    /// A few locations, e.g. `B3`, `작성자`.
    pub examples: Vec<String>,
    pub action: Action,
}

/// Where a text item sits, for people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    /// Sheet index into [`Report::sheets`], zero-based row and column.
    Cell {
        sheet: u32,
        row: u32,
        col: u32,
    },
    Label(String),
}

/// How to rewrite a text item when masking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handle {
    /// Cannot be rewritten (binary metadata, derived values).
    None,
    /// Replace the bytes `start..end` of the part (the content of a text node or of an
    /// attribute value) with the escaped new text.
    Span { part: u32, start: u32, end: u32, attr: bool },
    /// Replace the content of an element (`start..end` is between its tags) with a
    /// single text run written as `<{tag} xml:space="preserve">...</{tag}>`, or
    /// plain escaped text when `tag` is empty.
    Inner { part: u32, start: u32, end: u32, tag: String },
    /// A worksheet cell. `cell_start..cell_end` is the whole `<c>` element,
    /// `prefix` the namespace prefix its tags use, `shared` the shared string index
    /// when the value is one.
    Cell { part: u32, cell_start: u32, cell_end: u32, shared: Option<u32>, formula: bool, prefix: String },
}

/// A piece of text and where it lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextItem {
    pub place: Place,
    /// Index of the finding this text belongs to, if any.
    pub finding: Option<u32>,
    /// Index into [`Report::parts`].
    pub part: u32,
    pub at: Where,
    /// Nearby label that tells what the value is: column header, field or property name.
    pub context: String,
    pub text: String,
    pub handle: Handle,
}

/// Kind of document scanned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocKind {
    Spreadsheet,
    Word,
    Presentation,
    Unknown,
}

impl DocKind {
    pub fn id(self) -> &'static str {
        match self {
            DocKind::Spreadsheet => "xlsx",
            DocKind::Word => "docx",
            DocKind::Presentation => "pptx",
            DocKind::Unknown => "unknown",
        }
    }
}

/// Sheet summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetInfo {
    pub name: String,
    pub part: String,
    /// `visible`, `hidden` or `veryHidden`.
    pub state: String,
    /// Worksheet (false for chart sheets, dialog and macro sheets).
    pub worksheet: bool,
    pub cells: u64,
}

/// Everything a scan found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub kind: DocKind,
    pub findings: Vec<Finding>,
    pub texts: Vec<TextItem>,
    /// Part names referenced by [`TextItem::part`] and handles.
    pub parts: Vec<String>,
    pub sheets: Vec<SheetInfo>,
    /// Notes on things the scan could not do (limits hit, parts skipped).
    pub notes: Vec<String>,
}

impl Report {
    pub fn new(kind: DocKind) -> Self {
        Report {
            kind,
            findings: Vec::new(),
            texts: Vec::new(),
            parts: Vec::new(),
            sheets: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// Index of a part name in [`Report::parts`], adding it.
    pub fn part_index(&mut self, name: &str) -> u32 {
        if let Some(i) = self.parts.iter().position(|p| p == name) {
            return i as u32;
        }
        self.parts.push(name.into());
        (self.parts.len() - 1) as u32
    }

    /// Findings in a place.
    pub fn findings_in(&self, place: Place) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(move |f| f.place == place)
    }

    /// Total count of a place's findings.
    pub fn count(&self, place: Place) -> u64 {
        self.findings_in(place).map(|f| f.count).sum()
    }

    /// Findings in hidden places.
    pub fn hidden_findings(&self) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(|f| f.place.is_hidden())
    }

    /// Human label for where a text item sits, e.g. `명단!B3`.
    pub fn location(&self, t: &TextItem) -> String {
        match &t.at {
            Where::Cell { sheet, row, col } => {
                let name = self.sheets.get(*sheet as usize).map(|s| s.name.as_str()).unwrap_or("?");
                alloc::format!("{}!{}", quote_sheet(name), cell_ref(*row, *col))
            }
            Where::Label(s) => s.clone(),
        }
    }
}

/// `A1` reference from zero-based row and column.
pub fn cell_ref(row: u32, col: u32) -> String {
    let mut s = col_name(col);
    s.push_str(&alloc::format!("{}", row as u64 + 1));
    s
}

/// Column letters from a zero-based index.
pub fn col_name(col: u32) -> String {
    let mut n = col as u64 + 1;
    let mut buf = Vec::new();
    while n > 0 {
        let r = ((n - 1) % 26) as u8;
        buf.push(b'A' + r);
        n = (n - 1) / 26;
    }
    buf.reverse();
    String::from_utf8(buf).unwrap_or_default()
}

/// A sheet name as it appears in references: quoted when it needs to be.
pub fn quote_sheet(name: &str) -> String {
    let plain = !name.is_empty()
        && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        && !name.starts_with(|c: char| c.is_ascii_digit());
    if plain { name.into() } else { alloc::format!("'{}'", name.replace('\'', "''")) }
}
