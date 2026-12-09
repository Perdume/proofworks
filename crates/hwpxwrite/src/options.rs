//! Writer options and the three presets: [`Options::basic`] (Hangul's own
//! defaults), [`Options::report`] (numbered headings 1. 가. 1)) and
//! [`Options::gongmun`] (official document paper margins).

use alloc::string::String;

/// One HWPUNIT is 1/7200 inch; 100 HWPUNIT = 1 pt. Millimetres to HWPUNIT, rounded.
pub const fn mm(v: u32) -> u32 {
    (v * 72000 + 127) / 254
}

/// Fonts by role. Names are written as they are; Hangul substitutes a font that
/// is not installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fonts {
    /// Body text (all scripts).
    pub body: String,
    /// Headings.
    pub heading: String,
    /// Code, Latin script (and other non-Korean scripts).
    pub code: String,
    /// Code, Hangul / Hanja / Japanese.
    pub code_hangul: String,
}

/// Paper and margins in HWPUNIT. The body starts at `top + header` from the
/// top edge and ends `bottom + footer` above the bottom edge, as in Hangul.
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
    /// A4 portrait with Hangul's default margins (left/right 30 mm, top 20 mm,
    /// bottom 15 mm, header and footer 15 mm), exactly as Hangul writes them.
    pub const A4_HANGUL: Page = Page {
        width: 59528,
        height: 84186,
        landscape: false,
        left: 8504,
        right: 8504,
        top: 5668,
        bottom: 4252,
        header: 4252,
        footer: 4252,
    };

    /// Width of the text column.
    pub fn text_width(&self) -> u32 {
        let w = if self.landscape { self.height } else { self.width };
        w.saturating_sub(self.left + self.right).max(mm(20))
    }
}

/// How list numbers look by depth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListNumbers {
    /// Hangul's default and the official order: `1.` `가.` `1)` `가)` `(1)` `(가)` `①` `㉮`.
    #[default]
    Korean,
    /// `1.` at every depth (as Markdown renders).
    Arabic,
}

/// Writer options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub fonts: Fonts,
    /// Body character height in 1/100 pt (1000 = 10 pt).
    pub body_size: u32,
    /// Heading character heights, levels 1..6.
    pub heading_sizes: [u32; 6],
    /// Line spacing in percent of the font height (Hangul's default is 160).
    pub line_spacing: u32,
    pub page: Page,
    /// Number headings through Hangul's outline numbering (1. 가. 1) ...).
    /// A heading's level is then its depth among the open headings (see
    /// [`crate::Block::Heading`]), so no number sits under an invisible parent.
    pub heading_numbers: bool,
    pub list_numbers: ListNumbers,
    /// After a link whose text is not its address, add ` (address)` so a
    /// printed page still shows it.
    pub link_urls: bool,
    /// Package metadata: creator (empty by default, so nothing personal is written).
    pub creator: String,
    /// Package metadata: creation time, ISO 8601 (`2026-12-09T10:00:00Z`); empty = not written.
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
    /// Hangul's new-document look: 함초롬바탕 10 pt body, 함초롬돋움 headings,
    /// 160 % line spacing, A4 with Hangul's margins, headings unnumbered.
    pub fn basic() -> Options {
        Options {
            fonts: Fonts {
                body: s("함초롬바탕"),
                heading: s("함초롬돋움"),
                code: s("Courier New"),
                code_hangul: s("함초롬돋움"),
            },
            body_size: 1000,
            heading_sizes: [1600, 1400, 1300, 1200, 1100, 1000],
            line_spacing: 160,
            page: Page::A4_HANGUL,
            heading_numbers: false,
            list_numbers: ListNumbers::Korean,
            link_urls: true,
            creator: String::new(),
            created: String::new(),
        }
    }

    /// A report: 11 pt body, headings numbered `1.` `가.` `1)` `가)` ... by Hangul's
    /// outline numbering (renumbered by Hangul when headings move).
    pub fn report() -> Options {
        Options {
            body_size: 1100,
            heading_sizes: [1600, 1400, 1300, 1200, 1100, 1100],
            heading_numbers: true,
            ..Options::basic()
        }
    }

    /// An official document (공문서): A4, margins top 30 mm, left 20 mm, right and
    /// bottom 15 mm (행정업무의 운영 및 혁신에 관한 규정 시행규칙 제2조), item marks
    /// `1.` `가.` `1)` `가)` `(1)` `(가)` `①` `㉮` on headings and lists, 휴먼명조 15 pt
    /// body and HY헤드라인M headings (fonts installed with Hangul; change
    /// [`Options::fonts`] to use others).
    pub fn gongmun() -> Options {
        Options {
            fonts: Fonts {
                body: s("휴먼명조"),
                heading: s("HY헤드라인M"),
                code: s("Courier New"),
                code_hangul: s("함초롬돋움"),
            },
            body_size: 1500,
            heading_sizes: [2000, 1800, 1600, 1500, 1500, 1500],
            line_spacing: 160,
            page: Page {
                width: 59528,
                height: 84186,
                landscape: false,
                left: mm(20),
                right: mm(15),
                top: mm(20),
                header: mm(10),
                bottom: mm(10),
                footer: mm(5),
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

    /// Heading height for level 1..=10 (levels past 6 use level 6's).
    pub fn heading_size(&self, level: u8) -> u32 {
        self.heading_sizes[(level.clamp(1, 6) - 1) as usize]
    }
}
