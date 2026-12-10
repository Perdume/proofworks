//! `Contents/header.xml`: fonts, border fills, character and paragraph shapes,
//! numbering and bullet definitions, styles.
//!
//! Hangul finds a definition by its place in the list, not by its `id`
//! (python-hwpx 7.3.1 known-traps, checked in Hangul for Mac), so every list is
//! written with ids equal to places: character and paragraph shapes and styles
//! from 0, border fills, numberings and bullets from 1 (as Hangul writes them).

use crate::options::{ListNumbers, Options};
use crate::xml::{attr, push_text};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

/// Every namespace Hangul declares on its part roots (copied from a document
/// Hangul 2024 saved).
pub(crate) const NAMESPACES: &str = concat!(
    r#" xmlns:ha="http://www.hancom.co.kr/hwpml/2011/app""#,
    r#" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph""#,
    r#" xmlns:hp10="http://www.hancom.co.kr/hwpml/2016/paragraph""#,
    r#" xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section""#,
    r#" xmlns:hc="http://www.hancom.co.kr/hwpml/2011/core""#,
    r#" xmlns:hh="http://www.hancom.co.kr/hwpml/2011/head""#,
    r#" xmlns:hhs="http://www.hancom.co.kr/hwpml/2011/history""#,
    r#" xmlns:hm="http://www.hancom.co.kr/hwpml/2011/master-page""#,
    r#" xmlns:hpf="http://www.hancom.co.kr/schema/2011/hpf""#,
    r#" xmlns:dc="http://purl.org/dc/elements/1.1/""#,
    r#" xmlns:opf="http://www.idpf.org/2007/opf/""#,
    r#" xmlns:ooxmlchart="http://www.hancom.co.kr/hwpml/2016/ooxmlchart""#,
    r#" xmlns:hwpunitchar="http://www.hancom.co.kr/hwpml/2016/HwpUnitChar""#,
    r#" xmlns:epub="http://www.idpf.org/2007/ops""#,
    r#" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0""#,
);

pub(crate) const XML_DECL: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes" ?>"#;

/// Fixed border fills (ids from 1).
pub(crate) mod bf {
    /// No lines (page border, paragraphs).
    pub const NONE: u16 = 1;
    /// No lines, empty brush (what Hangul gives character shapes).
    pub const CHAR: u16 = 2;
    /// Table cell: thin solid lines.
    pub const CELL: u16 = 3;
    /// Table header cell: thin solid lines, light gray fill.
    pub const HEAD_CELL: u16 = 4;
    /// Code block: light gray lines and fill.
    pub const CODE: u16 = 5;
    /// Quote: a bar on the left.
    pub const QUOTE: u16 = 6;
    /// Horizontal rule: a line at the bottom.
    pub const RULE: u16 = 7;
    pub const COUNT: u16 = 7;
}

/// Which fonts a character shape uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum FontSet {
    Body,
    Heading,
    Code,
    /// A font named in the model ([`crate::Style::font`]): its place in the font list.
    Named(u16),
}

/// A character shape.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CharKey {
    pub font: FontSet,
    pub size: u32,
    pub color: u32,
    pub shade: Option<u32>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub sup: bool,
    pub sub: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum HAlign {
    Justify,
    Left,
    Center,
    Right,
    Distribute,
}

/// `hh:heading` of a paragraph shape. Levels are 0-based as in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Head {
    None,
    Outline(u8),
    Number(u16, u8),
    Bullet(u16, u8),
}

/// A paragraph shape.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ParaKey {
    pub align: HAlign,
    pub head: Head,
    pub left: i32,
    pub indent: i32,
    pub prev: i32,
    pub next: i32,
    pub line: u32,
    pub border: u16,
    /// left, right, top, bottom
    pub offsets: [i32; 4],
    pub connect: bool,
    pub keep_next: bool,
    /// Break Latin words anywhere (code).
    pub break_latin: bool,
}

/// A numbering definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Numbering {
    /// The outline numbering the section points at (`outlineShapeIDRef`).
    Outline { numbered: bool, style: ListNumbers },
    /// One numbered list: its start number at its level (1-based).
    List { level: u8, start: u32, style: ListNumbers },
}

/// The interned definitions of one document.
pub(crate) struct Defs {
    pub fonts: Vec<String>,
    pub chars: Vec<CharKey>,
    pub paras: Vec<ParaKey>,
    pub numberings: Vec<Numbering>,
    pub bullets: Vec<char>,
}

/// Fixed style ids: Hangul's 23 built-in styles in Hangul's order, then ours.
pub(crate) mod st {
    pub const NORMAL: u16 = 0; // 바탕글
    pub const BODY: u16 = 1; // 본문
    pub const OUTLINE1: u16 = 2; // 개요 1 .. 개요 10 = 2..=11
    pub const QUOTE: u16 = 23; // 인용
    pub const CODE: u16 = 24; // 코드
    pub const COUNT: u16 = 25;
}

/// Built-in style names (Korean, English), ids 0..=22, as Hangul writes them.
const BUILTIN: [(&str, &str, bool); 23] = [
    ("바탕글", "Normal", true),
    ("본문", "Body", true),
    ("개요 1", "Outline 1", true),
    ("개요 2", "Outline 2", true),
    ("개요 3", "Outline 3", true),
    ("개요 4", "Outline 4", true),
    ("개요 5", "Outline 5", true),
    ("개요 6", "Outline 6", true),
    ("개요 7", "Outline 7", true),
    ("개요 8", "Outline 8", true),
    ("개요 9", "Outline 9", true),
    ("개요 10", "Outline 10", true),
    ("쪽 번호", "Page Number", false),
    ("줄 번호", "Line Number", false),
    ("머리말", "Header", true),
    ("각주", "Footnote", true),
    ("미주", "Endnote", true),
    ("메모", "Memo", true),
    ("차례 제목", "TOC Heading", true),
    ("차례 1", "TOC 1", true),
    ("차례 2", "TOC 2", true),
    ("차례 3", "TOC 3", true),
    ("캡션", "Caption", true),
];

/// Hangul's default numbering levels 1..=10: (format, text).
const KOREAN_LEVELS: [(&str, &str, bool); 10] = [
    ("DIGIT", "^1.", false),
    ("HANGUL_SYLLABLE", "^2.", false),
    ("DIGIT", "^3)", false),
    ("HANGUL_SYLLABLE", "^4)", false),
    ("DIGIT", "(^5)", false),
    ("HANGUL_SYLLABLE", "(^6)", false),
    ("CIRCLED_DIGIT", "^7", true),
    ("CIRCLED_HANGUL_SYLLABLE", "^8", true),
    ("HANGUL_JAMO", "", false),
    ("ROMAN_SMALL", "", true),
];

/// List number text for levels 9 and 10, which Hangul's outline leaves empty.
const KOREAN_LIST_TAIL: [&str; 2] = ["^9.", "^10."];

pub(crate) const LANGS: [&str; 7] = ["HANGUL", "LATIN", "HANJA", "JAPANESE", "OTHER", "SYMBOL", "USER"];

/// A font face name as written: characters XML cannot carry, tabs and line
/// breaks dropped.
pub(crate) fn face(name: &str) -> String {
    name.chars().filter(|&c| crate::xml::keep_char(c) && c != '\t' && c != '\n').collect()
}

impl Defs {
    pub fn new(opts: &Options) -> Defs {
        let mut d = Defs {
            fonts: Vec::new(),
            chars: Vec::new(),
            paras: Vec::new(),
            numberings: Vec::new(),
            bullets: Vec::new(),
        };
        for f in [&opts.fonts.body, &opts.fonts.heading, &opts.fonts.code_hangul, &opts.fonts.code] {
            d.font(f);
        }
        d.numberings.push(Numbering::Outline { numbered: opts.heading_numbers, style: opts.list_numbers });
        d
    }

    fn font(&mut self, name: &str) -> usize {
        let name = face(name);
        if let Some(i) = self.fonts.iter().position(|f| *f == name) {
            return i;
        }
        self.fonts.push(name);
        self.fonts.len() - 1
    }

    /// The place of a font named in the model, added to the list if new.
    pub fn named_font(&mut self, name: &str) -> FontSet {
        FontSet::Named(self.font(name).min(u16::MAX as usize) as u16)
    }

    fn font_idx(&self, name: &str) -> usize {
        let name = face(name);
        self.fonts.iter().position(|f| *f == name).unwrap_or(0)
    }

    pub fn char_id(&mut self, k: CharKey) -> u32 {
        if let Some(i) = self.chars.iter().position(|c| *c == k) {
            return i as u32;
        }
        self.chars.push(k);
        (self.chars.len() - 1) as u32
    }

    pub fn para_id(&mut self, k: ParaKey) -> u32 {
        if let Some(i) = self.paras.iter().position(|p| *p == k) {
            return i as u32;
        }
        self.paras.push(k);
        (self.paras.len() - 1) as u32
    }

    /// A new numbering for one numbered list; returns its id.
    pub fn list_numbering(&mut self, level: u8, start: u32, style: ListNumbers) -> u16 {
        self.numberings.push(Numbering::List { level, start: start.max(1), style });
        self.numberings.len() as u16
    }

    /// The bullet with this character; returns its id.
    pub fn bullet(&mut self, c: char) -> u16 {
        if let Some(i) = self.bullets.iter().position(|b| *b == c) {
            return (i + 1) as u16;
        }
        self.bullets.push(c);
        self.bullets.len() as u16
    }

    // ----------------------------------------------------------------- XML

    pub fn xml(&self, opts: &Options, style_refs: &StyleRefs) -> String {
        let mut o = String::with_capacity(16384);
        o.push_str(XML_DECL);
        o.push_str("<hh:head");
        o.push_str(NAMESPACES);
        o.push_str(r#" version="1.5" secCnt="1">"#);
        o.push_str(r#"<hh:beginNum page="1" footnote="1" endnote="1" pic="1" tbl="1" equation="1"/><hh:refList>"#);
        // fonts: the same list for every script
        let _ = write!(o, r#"<hh:fontfaces itemCnt="{}">"#, LANGS.len());
        for lang in LANGS {
            let _ = write!(o, r#"<hh:fontface lang="{lang}" fontCnt="{}">"#, self.fonts.len());
            for (i, f) in self.fonts.iter().enumerate() {
                let _ = write!(o, r#"<hh:font id="{i}""#);
                attr(&mut o, "face", f);
                o.push_str(r#" type="TTF" isEmbedded="0"/>"#);
            }
            o.push_str("</hh:fontface>");
        }
        o.push_str("</hh:fontfaces>");
        self.border_fills(&mut o);
        let _ = write!(o, r#"<hh:charProperties itemCnt="{}">"#, self.chars.len());
        for (i, c) in self.chars.iter().enumerate() {
            self.char_pr(&mut o, i, c, opts);
        }
        o.push_str("</hh:charProperties>");
        o.push_str(concat!(
            r#"<hh:tabProperties itemCnt="3">"#,
            r#"<hh:tabPr id="0" autoTabLeft="0" autoTabRight="0"/>"#,
            r#"<hh:tabPr id="1" autoTabLeft="1" autoTabRight="0"/>"#,
            r#"<hh:tabPr id="2" autoTabLeft="0" autoTabRight="1"/>"#,
            "</hh:tabProperties>"
        ));
        let _ = write!(o, r#"<hh:numberings itemCnt="{}">"#, self.numberings.len());
        for (i, n) in self.numberings.iter().enumerate() {
            numbering(&mut o, i + 1, n);
        }
        o.push_str("</hh:numberings>");
        if !self.bullets.is_empty() {
            let _ = write!(o, r#"<hh:bullets itemCnt="{}">"#, self.bullets.len());
            for (i, c) in self.bullets.iter().enumerate() {
                let _ = write!(o, r#"<hh:bullet id="{}""#, i + 1);
                let mut b = [0u8; 4];
                attr(&mut o, "char", c.encode_utf8(&mut b));
                o.push_str(concat!(
                    r#" useImage="0"><hh:paraHead level="0" align="LEFT" useInstWidth="0" autoIndent="1" widthAdjust="0""#,
                    r#" textOffsetType="PERCENT" textOffset="50" numFormat="DIGIT" charPrIDRef="4294967295" checkable="0"/></hh:bullet>"#
                ));
            }
            o.push_str("</hh:bullets>");
        }
        let _ = write!(o, r#"<hh:paraProperties itemCnt="{}">"#, self.paras.len());
        for (i, p) in self.paras.iter().enumerate() {
            para_pr(&mut o, i, p);
        }
        o.push_str("</hh:paraProperties>");
        let _ = write!(o, r#"<hh:styles itemCnt="{}">"#, st::COUNT);
        for (i, (name, eng, para)) in BUILTIN.iter().enumerate() {
            let (p, c) = style_refs.builtin[i];
            style(&mut o, i, if *para { "PARA" } else { "CHAR" }, name, eng, p, c);
        }
        style(&mut o, st::QUOTE as usize, "PARA", "인용", "Quote", style_refs.quote.0, style_refs.quote.1);
        style(&mut o, st::CODE as usize, "PARA", "코드", "Code", style_refs.code.0, style_refs.code.1);
        o.push_str("</hh:styles></hh:refList>");
        o.push_str(concat!(
            r#"<hh:compatibleDocument targetProgram="HWP201X"><hh:layoutCompatibility/></hh:compatibleDocument>"#,
            r#"<hh:docOption><hh:linkinfo path="" pageInherit="0" footnoteInherit="0"/></hh:docOption>"#,
            r#"<hh:trackchageConfig flags="56"/></hh:head>"#
        ));
        o
    }

    fn border_fills(&self, o: &mut String) {
        let _ = write!(o, r#"<hh:borderFills itemCnt="{}">"#, bf::COUNT);
        // (left, right, top, bottom) as (type, width, color); fill color
        const N: (&str, &str, &str) = ("NONE", "0.1 mm", "#000000");
        const T: (&str, &str, &str) = ("SOLID", "0.12 mm", "#000000");
        const G: (&str, &str, &str) = ("SOLID", "0.12 mm", "#BFBFBF");
        type Line = (&'static str, &'static str, &'static str);
        let fills: [([Line; 4], Option<&str>); 7] = [
            ([N, N, N, N], None),
            ([N, N, N, N], Some("none")),
            ([T, T, T, T], None),
            ([T, T, T, T], Some("#F2F2F2")),
            ([G, G, G, G], Some("#F5F5F5")),
            ([("SOLID", "1.0 mm", "#BFBFBF"), N, N, N], None),
            ([N, N, N, ("SOLID", "0.4 mm", "#808080")], None),
        ];
        for (i, (lines, fill)) in fills.iter().enumerate() {
            let _ = write!(
                o,
                r#"<hh:borderFill id="{}" threeD="0" shadow="0" centerLine="NONE" breakCellSeparateLine="0">"#,
                i + 1
            );
            o.push_str(r#"<hh:slash type="NONE" Crooked="0" isCounter="0"/><hh:backSlash type="NONE" Crooked="0" isCounter="0"/>"#);
            for (side, (t, w, c)) in ["leftBorder", "rightBorder", "topBorder", "bottomBorder"].iter().zip(lines.iter())
            {
                let _ = write!(o, r#"<hh:{side} type="{t}" width="{w}" color="{c}"/>"#);
            }
            o.push_str(r##"<hh:diagonal type="SOLID" width="0.1 mm" color="#000000"/>"##);
            if let Some(f) = fill {
                let _ = write!(
                    o,
                    r##"<hc:fillBrush><hc:winBrush faceColor="{f}" hatchColor="#999999" alpha="0"/></hc:fillBrush>"##
                );
            }
            o.push_str("</hh:borderFill>");
        }
        o.push_str("</hh:borderFills>");
    }

    fn char_pr(&self, o: &mut String, id: usize, c: &CharKey, opts: &Options) {
        let _ = write!(o, r#"<hh:charPr id="{id}" height="{}" textColor="{}""#, c.size, Rgb(c.color));
        match c.shade {
            Some(s) => {
                let _ = write!(o, r#" shadeColor="{}""#, Rgb(s));
            }
            None => o.push_str(r#" shadeColor="none""#),
        }
        let _ = write!(o, r#" useFontSpace="0" useKerning="0" symMark="NONE" borderFillIDRef="{}">"#, bf::CHAR);
        let (main, cjk) = match c.font {
            FontSet::Body => (self.font_idx(&opts.fonts.body), self.font_idx(&opts.fonts.body)),
            FontSet::Heading => (self.font_idx(&opts.fonts.heading), self.font_idx(&opts.fonts.heading)),
            FontSet::Code => (self.font_idx(&opts.fonts.code), self.font_idx(&opts.fonts.code_hangul)),
            FontSet::Named(i) => (i as usize, i as usize),
        };
        let _ = write!(
            o,
            r#"<hh:fontRef hangul="{cjk}" latin="{main}" hanja="{cjk}" japanese="{cjk}" other="{main}" symbol="{main}" user="{main}"/>"#
        );
        o.push_str(concat!(
            r#"<hh:ratio hangul="100" latin="100" hanja="100" japanese="100" other="100" symbol="100" user="100"/>"#,
            r#"<hh:spacing hangul="0" latin="0" hanja="0" japanese="0" other="0" symbol="0" user="0"/>"#,
            r#"<hh:relSz hangul="100" latin="100" hanja="100" japanese="100" other="100" symbol="100" user="100"/>"#,
            r#"<hh:offset hangul="0" latin="0" hanja="0" japanese="0" other="0" symbol="0" user="0"/>"#
        ));
        if c.italic {
            o.push_str("<hh:italic/>");
        }
        if c.bold {
            o.push_str("<hh:bold/>");
        }
        let _ = write!(
            o,
            r#"<hh:underline type="{}" shape="SOLID" color="{}"/>"#,
            if c.underline { "BOTTOM" } else { "NONE" },
            Rgb(c.color)
        );
        let _ = write!(
            o,
            r#"<hh:strikeout shape="{}" color="{}"/>"#,
            if c.strike { "SOLID" } else { "NONE" },
            Rgb(c.color)
        );
        o.push_str(r##"<hh:outline type="NONE"/><hh:shadow type="NONE" color="#C0C0C0" offsetX="10" offsetY="10"/>"##);
        if c.sup {
            o.push_str("<hh:supscript/>");
        } else if c.sub {
            o.push_str("<hh:subscript/>");
        }
        o.push_str("</hh:charPr>");
    }
}

/// Paragraph and character shape ids of each style.
pub(crate) struct StyleRefs {
    pub builtin: [(u32, u32); 23],
    pub quote: (u32, u32),
    pub code: (u32, u32),
}

pub(crate) struct Rgb(pub u32);

impl core::fmt::Display for Rgb {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "#{:06X}", self.0 & 0xFF_FFFF)
    }
}

fn style(o: &mut String, id: usize, kind: &str, name: &str, eng: &str, para: u32, chr: u32) {
    let _ = write!(o, r#"<hh:style id="{id}" type="{kind}""#);
    attr(o, "name", name);
    attr(o, "engName", eng);
    let next = if kind == "PARA" { id } else { 0 };
    let _ =
        write!(o, r#" paraPrIDRef="{para}" charPrIDRef="{chr}" nextStyleIDRef="{next}" langID="1042" lockForm="0"/>"#);
}

fn numbering(o: &mut String, id: usize, n: &Numbering) {
    let (start_attr, style) = match n {
        Numbering::Outline { style, .. } => (0, *style),
        Numbering::List { style, .. } => (1, *style),
    };
    let _ = write!(o, r#"<hh:numbering id="{id}" start="{start_attr}">"#);
    for (i, (fmt, text, checkable)) in KOREAN_LEVELS.iter().enumerate() {
        let level = (i + 1) as u8;
        let mut start = 1;
        let mut fmt: &str = fmt;
        let mut num_text = String::new();
        match n {
            Numbering::Outline { numbered, .. } => {
                if *numbered {
                    if style == ListNumbers::Arabic && !text.is_empty() {
                        fmt = "DIGIT";
                        let _ = write!(num_text, "^{level}.");
                    } else {
                        num_text.push_str(text);
                    }
                }
            }
            Numbering::List { level: l, start: s, .. } => {
                if *l == level {
                    start = *s;
                }
                match style {
                    ListNumbers::Korean if text.is_empty() => num_text.push_str(KOREAN_LIST_TAIL[i - 8]),
                    ListNumbers::Korean => num_text.push_str(text),
                    ListNumbers::Arabic => {
                        fmt = "DIGIT";
                        let _ = write!(num_text, "^{level}.");
                    }
                }
            }
        }
        let _ = write!(
            o,
            concat!(
                r#"<hh:paraHead start="{}" level="{}" align="LEFT" useInstWidth="1" autoIndent="1" widthAdjust="0""#,
                r#" textOffsetType="PERCENT" textOffset="50" numFormat="{}" charPrIDRef="4294967295" checkable="{}""#
            ),
            start,
            level,
            fmt,
            u8::from(*checkable)
        );
        if num_text.is_empty() {
            o.push_str("/>");
        } else {
            o.push('>');
            push_text(o, &num_text);
            o.push_str("</hh:paraHead>");
        }
    }
    o.push_str("</hh:numbering>");
}

fn para_pr(o: &mut String, id: usize, p: &ParaKey) {
    let tab = match p.head {
        Head::Outline(_) => 1,
        _ => 0,
    };
    let _ = write!(
        o,
        r#"<hh:paraPr id="{id}" tabPrIDRef="{tab}" condense="0" fontLineHeight="0" snapToGrid="1" suppressLineNumbers="0" checked="0" textDir="LTR">"#
    );
    let align = match p.align {
        HAlign::Justify => "JUSTIFY",
        HAlign::Left => "LEFT",
        HAlign::Center => "CENTER",
        HAlign::Right => "RIGHT",
        HAlign::Distribute => "DISTRIBUTE",
    };
    let _ = write!(o, r#"<hh:align horizontal="{align}" vertical="BASELINE"/>"#);
    match p.head {
        // Outline levels past 7 need the 2016 paragraph namespace; older readers get none.
        Head::Outline(l) if l >= 7 => {
            let _ = write!(
                o,
                concat!(
                    r#"<hp:switch><hp:case hp:required-namespace="http://www.hancom.co.kr/hwpml/2016/paragraph">"#,
                    r#"<hh:heading type="OUTLINE" idRef="0" level="{}"/></hp:case>"#,
                    r#"<hp:default><hh:heading type="NONE" idRef="0" level="0"/></hp:default></hp:switch>"#
                ),
                l
            );
        }
        Head::Outline(l) => {
            let _ = write!(o, r#"<hh:heading type="OUTLINE" idRef="0" level="{l}"/>"#);
        }
        Head::Number(n, l) => {
            let _ = write!(o, r#"<hh:heading type="NUMBER" idRef="{n}" level="{l}"/>"#);
        }
        Head::Bullet(n, l) => {
            let _ = write!(o, r#"<hh:heading type="BULLET" idRef="{n}" level="{l}"/>"#);
        }
        Head::None => o.push_str(r#"<hh:heading type="NONE" idRef="0" level="0"/>"#),
    }
    let latin = if p.break_latin { "BREAK_WORD" } else { "KEEP_WORD" };
    let _ = write!(
        o,
        concat!(
            r#"<hh:breakSetting breakLatinWord="{}" breakNonLatinWord="KEEP_WORD" widowOrphan="0" keepWithNext="{}""#,
            r#" keepLines="0" pageBreakBefore="0" lineWrap="BREAK"/>"#,
            r#"<hh:autoSpacing eAsianEng="0" eAsianNum="0"/>"#
        ),
        latin,
        u8::from(p.keep_next)
    );
    // Hangul reads the HwpUnitChar case; the default branch keeps the doubled
    // values older readers expect (what Hangul itself writes).
    o.push_str(r#"<hp:switch><hp:case hp:required-namespace="http://www.hancom.co.kr/hwpml/2016/HwpUnitChar">"#);
    margins(o, p, 1);
    o.push_str("</hp:case><hp:default>");
    margins(o, p, 2);
    o.push_str("</hp:default></hp:switch>");
    let _ = write!(
        o,
        r#"<hh:border borderFillIDRef="{}" offsetLeft="{}" offsetRight="{}" offsetTop="{}" offsetBottom="{}" connect="{}" ignoreMargin="0"/>"#,
        p.border,
        p.offsets[0],
        p.offsets[1],
        p.offsets[2],
        p.offsets[3],
        u8::from(p.connect)
    );
    o.push_str("</hh:paraPr>");
}

fn margins(o: &mut String, p: &ParaKey, k: i32) {
    o.push_str("<hh:margin>");
    for (name, v) in [("intent", p.indent), ("left", p.left), ("right", 0), ("prev", p.prev), ("next", p.next)] {
        let _ = write!(o, r#"<hc:{name} value="{}" unit="HWPUNIT"/>"#, v * k);
    }
    o.push_str("</hh:margin>");
    let _ = write!(o, r#"<hh:lineSpacing type="PERCENT" value="{}" unit="HWPUNIT"/>"#, p.line);
}
