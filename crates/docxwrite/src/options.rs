//! Writer options and the three presets: [`Options::basic`] (Korean Word's new
//! document), [`Options::report`] (headings numbered 1. 가. 1)) and
//! [`Options::gongmun`] (official document paper margins).
//!
//! Units are Word's own: lengths in twips (1/20 pt, 1440 per inch), font sizes
//! in half-points (20 = 10 pt).

use alloc::string::String;

/// Millimetres to twips, rounded.
pub const fn mm(v: u32) -> u32 {
    (v * 14400 + 127) / 254
}

/// Fonts by role. Names are written as they are; Word substitutes a font that
/// is not installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fonts {
    /// Body text, every script (Latin, Hangul and complex script slots).
    pub body: String,
    /// Headings, every script.
    pub heading: String,
    /// Code, Latin script (`w:ascii`, `w:hAnsi`, `w:cs`).
    pub code: String,
    /// Code, Hangul / Hanja / Japanese (`w:eastAsia`).
    pub code_hangul: String,
}

/// Paper and margins in twips (`w:pgSz`, `w:pgMar`). `header` and `footer` are
/// the distances of the header and footer from the paper edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub width: u32,
    pub height: u32,
    pub landscape: bool,
    pub left: u32,
    pub right: u32,
    pub top: u32,
    pub bottom: u32,
    pub header: u32,
    pub footer: u32,
}

impl Page {
    /// A4 portrait with Korean Word's default margins (top 30 mm, bottom,
    /// left and right 25.4 mm, header 15 mm, footer 17.5 mm).
    pub const A4_WORD_KO: Page = Page {
        width: 11906,
        height: 16838,
        landscape: false,
        left: 1440,
        right: 1440,
        top: 1701,
        bottom: 1440,
        header: 851,
        footer: 992,
    };

    /// Width of the text column (at least 20 mm).
    pub fn text_width(&self) -> u32 {
        let w = if self.landscape { self.height } else { self.width };
        w.saturating_sub(self.left.saturating_add(self.right)).max(mm(20))
    }
}

/// How list numbers look by depth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListNumbers {
    /// The Korean official order: `1.` `가.` `1)` `가)` `(1)` `(가)` `①` `ㄱ.` `1.`
    /// (Word number formats `decimal`, `ganada`, `decimalEnclosedCircle`, `chosung`).
    #[default]
    Korean,
    /// `1.` at every depth (as Markdown renders).
    Arabic,
}

/// Writer options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub fonts: Fonts,
    /// Body font size in half-points (20 = 10 pt).
    pub body_size: u32,
    /// Heading font sizes in half-points, levels 1..6.
    pub heading_sizes: [u32; 6],
    /// Line spacing in percent of single spacing (Word's 1.08 is 108).
    pub line_spacing: u32,
    /// Space after a body paragraph, twips (Word's default 8 pt is 160).
    pub para_after: u32,
    pub page: Page,
    /// Number headings through a multilevel list linked to the heading styles
    /// (1. 가. 1) ...; Word renumbers when headings move).
    pub heading_numbers: bool,
    pub list_numbers: ListNumbers,
    /// After a link whose text is not its address, add ` (address)` so a
    /// printed page still shows it.
    pub link_urls: bool,
    /// Package metadata: author (empty by default, so nothing personal is written).
    pub creator: String,
    /// Package metadata: creation time, W3CDTF (`2026-12-09T10:00:00Z`); empty = not written.
    pub created: String,
}

impl Default for Options {
    fn default() -> Self {
        Options::basic()
    }
}

fn s(v: &str) -> String {
    String::from(v)
}

impl Options {
    /// Korean Word's new-document look: 맑은 고딕 10 pt everywhere (Latin and
    /// Hangul), headings 16 / 14 / 13 / 12 / 11 / 10 pt bold, line spacing 1.08,
    /// 8 pt after paragraphs, A4 with Word's margins, headings unnumbered.
    pub fn basic() -> Options {
        Options {
            fonts: Fonts {
                body: s("맑은 고딕"),
                heading: s("맑은 고딕"),
                code: s("Consolas"),
                code_hangul: s("맑은 고딕"),
            },
            body_size: 20,
            heading_sizes: [32, 28, 26, 24, 22, 20],
            line_spacing: 108,
            para_after: 160,
            page: Page::A4_WORD_KO,
            heading_numbers: false,
            list_numbers: ListNumbers::Korean,
            link_urls: true,
            creator: String::new(),
            created: String::new(),
        }
    }

    /// A report: 11 pt body, headings numbered `1.` `가.` `1)` `가)` `(1)` `(가)`.
    pub fn report() -> Options {
        Options { body_size: 22, heading_sizes: [32, 28, 26, 24, 22, 22], heading_numbers: true, ..Options::basic() }
    }

    /// An official document (공문서): A4 with margins top 30 mm, left 20 mm, right
    /// and bottom 15 mm (행정업무의 운영 및 혁신에 관한 규정 시행규칙 제2조), item marks
    /// `1.` `가.` `1)` `가)` `(1)` `(가)` on headings and lists, 바탕 15 pt body and
    /// 맑은 고딕 headings (fonts that ship with Korean Windows; set
    /// [`Options::fonts`] to 휴먼명조 when the readers have Hangul installed).
    pub fn gongmun() -> Options {
        Options {
            fonts: Fonts {
                body: s("바탕"), heading: s("맑은 고딕"), code: s("Consolas"), code_hangul: s("맑은 고딕")
            },
            body_size: 30,
            heading_sizes: [40, 36, 32, 30, 30, 30],
            line_spacing: 160,
            para_after: 0,
            page: Page {
                width: 11906,
                height: 16838,
                landscape: false,
                left: mm(20),
                right: mm(15),
                top: mm(30),
                bottom: mm(15),
                header: mm(10),
                footer: mm(10),
            },
            heading_numbers: true,
            list_numbers: ListNumbers::Korean,
            link_urls: true,
            creator: String::new(),
            created: String::new(),
        }
    }

    /// Preset by name: `basic`, `report`, `gongmun`.
    pub fn preset(name: &str) -> Option<Options> {
        match name {
            "basic" => Some(Options::basic()),
            "report" => Some(Options::report()),
            "gongmun" => Some(Options::gongmun()),
            _ => None,
        }
    }

    /// Heading size for level 1..=6 (clamped).
    pub fn heading_size(&self, level: u8) -> u32 {
        self.heading_sizes[(level.clamp(1, 6) - 1) as usize]
    }

    /// Code size: 90 % of the body size, in half-points, at least 2.
    pub fn code_size(&self) -> u32 {
        ((self.body_size * 9 + 5) / 10).max(2)
    }
}
