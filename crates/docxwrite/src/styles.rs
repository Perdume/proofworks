//! `word/styles.xml` and `word/numbering.xml`.

use crate::document::{CODE_SHADE, FIRST_LIST_NUM, ListDef, sid};
use crate::options::{ListNumbers, Options};
use crate::text::STEP;
use crate::xml::{attr, val_str};
use alloc::string::String;
use core::fmt::Write;

const W_NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
const DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n";

/// Hyperlink colour (Word's own).
pub const LINK_COLOR: &str = "0563C1";
/// Quote text colour and bar colour.
pub const QUOTE_COLOR: &str = "595959";
pub const QUOTE_BAR: &str = "BFBFBF";
/// The heading numbering's `w:num`.
pub const HEADING_NUM: u32 = 1;

/// Number format and level text by depth, Korean order.
pub const KOREAN: [(&str, &str); 9] = [
    ("decimal", "%1."),
    ("ganada", "%2."),
    ("decimal", "%3)"),
    ("ganada", "%4)"),
    ("decimal", "(%5)"),
    ("ganada", "(%6)"),
    ("decimalEnclosedCircle", "%7"),
    ("chosung", "%8."),
    ("decimal", "%9."),
];

/// Bullets by depth (cycled).
pub const BULLETS: [&str; 3] = ["•", "◦", "▪"];

/// `(numFmt, lvlText)` of list level `k` for a numbered or bulleted list.
pub fn level_format(ordered: bool, numbers: ListNumbers, k: u8) -> (&'static str, String) {
    let k = k.min(8) as usize;
    if !ordered {
        return ("bullet", String::from(BULLETS[k % BULLETS.len()]));
    }
    match numbers {
        ListNumbers::Korean => (KOREAN[k].0, String::from(KOREAN[k].1)),
        ListNumbers::Arabic => {
            let mut s = String::new();
            let _ = write!(s, "%{}.", k + 1);
            ("decimal", s)
        }
    }
}

fn fonts(out: &mut String, name: &str, east: &str) {
    out.push_str("<w:rFonts");
    attr(out, "w:ascii", name);
    attr(out, "w:eastAsia", east);
    attr(out, "w:hAnsi", name);
    attr(out, "w:cs", name);
    out.push_str("/>");
}

fn size(out: &mut String, half_points: u32) {
    let _ = write!(out, r#"<w:sz w:val="{half_points}"/><w:szCs w:val="{half_points}"/>"#);
}

/// `styles.xml`: document defaults (body font in every script slot, Korean as
/// the East Asian language), Normal, the six built-in headings (outline levels
/// 0..5), Quote, List Paragraph, No Spacing (table cells), Code, Hyperlink and
/// Table Grid.
pub fn styles_xml(opts: &Options) -> String {
    let mut o = String::with_capacity(8192);
    o.push_str(DECL);
    let _ = write!(o, "<w:styles {W_NS}><w:docDefaults><w:rPrDefault><w:rPr>");
    fonts(&mut o, &opts.fonts.body, &opts.fonts.body);
    size(&mut o, opts.body_size);
    o.push_str(r#"<w:lang w:val="en-US" w:eastAsia="ko-KR" w:bidi="ar-SA"/></w:rPr></w:rPrDefault>"#);
    let line = opts.line_spacing * 240 / 100;
    let _ = write!(
        o,
        concat!(
            r#"<w:pPrDefault><w:pPr><w:spacing w:after="{}" w:line="{}" w:lineRule="auto"/></w:pPr></w:pPrDefault>"#,
            r#"</w:docDefaults>"#
        ),
        opts.para_after, line
    );
    o.push_str(concat!(
        r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>"#,
        r#"<w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/>"#,
        r#"<w:uiPriority w:val="1"/><w:semiHidden/><w:unhideWhenUsed/></w:style>"#,
        r#"<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:uiPriority w:val="99"/>"#,
        r#"<w:semiHidden/><w:unhideWhenUsed/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/>"#,
        r#"<w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>"#,
        r#"<w:style w:type="numbering" w:default="1" w:styleId="NoList"><w:name w:val="No List"/><w:uiPriority w:val="99"/>"#,
        r#"<w:semiHidden/><w:unhideWhenUsed/></w:style>"#
    ));
    for level in 1..=6u8 {
        let k = level as usize - 1;
        let sz = opts.heading_size(level);
        // space before: 1.2 x the heading size (twips = half-points x 10); after: half of it
        let before = sz * 12;
        let after = sz * 6;
        let _ = write!(
            o,
            concat!(
                r#"<w:style w:type="paragraph" w:styleId="{}"><w:name w:val="heading {}"/><w:basedOn w:val="Normal"/>"#,
                r#"<w:next w:val="Normal"/><w:uiPriority w:val="9"/>{}<w:qFormat/><w:pPr><w:keepNext/><w:keepLines/>"#
            ),
            sid::HEADING[k],
            level,
            if level > 1 { r#"<w:unhideWhenUsed/>"# } else { "" }
        );
        if opts.heading_numbers {
            let _ = write!(o, r#"<w:numPr><w:ilvl w:val="{k}"/><w:numId w:val="{HEADING_NUM}"/></w:numPr>"#);
        }
        let _ = write!(
            o,
            r#"<w:spacing w:before="{before}" w:after="{after}"/><w:outlineLvl w:val="{k}"/></w:pPr><w:rPr>"#
        );
        fonts(&mut o, &opts.fonts.heading, &opts.fonts.heading);
        o.push_str("<w:b/><w:bCs/>");
        size(&mut o, sz);
        o.push_str("</w:rPr></w:style>");
    }
    let _ = write!(
        o,
        concat!(
            r#"<w:style w:type="paragraph" w:styleId="{q}"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/>"#,
            r#"<w:uiPriority w:val="29"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="{bar}"/></w:pBdr>"#,
            r#"<w:ind w:left="{step}"/></w:pPr><w:rPr><w:color w:val="{qc}"/></w:rPr></w:style>"#,
            r#"<w:style w:type="paragraph" w:styleId="{l}"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/>"#,
            r#"<w:uiPriority w:val="34"/><w:qFormat/><w:pPr><w:spacing w:after="60"/><w:ind w:left="{step}"/></w:pPr></w:style>"#,
            r#"<w:style w:type="paragraph" w:styleId="{c}"><w:name w:val="No Spacing"/><w:uiPriority w:val="1"/><w:qFormat/>"#,
            r#"<w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr></w:style>"#,
            r#"<w:style w:type="paragraph" w:customStyle="1" w:styleId="{code}"><w:name w:val="Code"/><w:basedOn w:val="Normal"/>"#,
            r#"<w:uiPriority w:val="30"/><w:qFormat/><w:pPr><w:keepLines/>"#,
            r#"<w:pBdr><w:top w:val="single" w:sz="4" w:space="4" w:color="D9D9D9"/><w:left w:val="single" w:sz="4" w:space="4" w:color="D9D9D9"/>"#,
            r#"<w:bottom w:val="single" w:sz="4" w:space="4" w:color="D9D9D9"/><w:right w:val="single" w:sz="4" w:space="4" w:color="D9D9D9"/></w:pBdr>"#,
            r#"<w:shd w:val="clear" w:color="auto" w:fill="{shade}"/><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr>"#
        ),
        q = sid::QUOTE,
        l = sid::LIST,
        c = sid::CELL,
        code = sid::CODE,
        step = STEP,
        bar = QUOTE_BAR,
        qc = QUOTE_COLOR,
        shade = CODE_SHADE,
    );
    fonts(&mut o, &opts.fonts.code, &opts.fonts.code_hangul);
    size(&mut o, opts.code_size());
    o.push_str("</w:rPr></w:style>");
    let _ = write!(
        o,
        concat!(
            r#"<w:style w:type="character" w:styleId="{h}"><w:name w:val="Hyperlink"/><w:basedOn w:val="DefaultParagraphFont"/>"#,
            r#"<w:uiPriority w:val="99"/><w:unhideWhenUsed/><w:rPr><w:color w:val="{lc}"/><w:u w:val="single"/></w:rPr></w:style>"#,
            r#"<w:style w:type="table" w:styleId="{t}"><w:name w:val="Table Grid"/><w:basedOn w:val="TableNormal"/><w:uiPriority w:val="39"/>"#,
            r#"<w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:tblPr><w:tblBorders>"#,
            r#"<w:top w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:left w:val="single" w:sz="4" w:space="0" w:color="auto"/>"#,
            r#"<w:bottom w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:right w:val="single" w:sz="4" w:space="0" w:color="auto"/>"#,
            r#"<w:insideH w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="auto"/>"#,
            r#"</w:tblBorders></w:tblPr></w:style></w:styles>"#
        ),
        h = sid::HYPERLINK,
        lc = LINK_COLOR,
        t = sid::TABLE,
    );
    o
}

#[allow(clippy::too_many_arguments)]
fn lvl(
    o: &mut String,
    k: u8,
    start: u32,
    fmt: &str,
    text: &str,
    suffix_space: bool,
    left: u32,
    hanging: u32,
    style: Option<&str>,
) {
    let _ = write!(o, r#"<w:lvl w:ilvl="{k}"><w:start w:val="{start}"/>"#);
    val_str(o, "w:numFmt", fmt);
    if let Some(s) = style {
        val_str(o, "w:pStyle", s);
    }
    if suffix_space {
        o.push_str(r#"<w:suff w:val="space"/>"#);
    }
    val_str(o, "w:lvlText", text);
    let _ =
        write!(o, r#"<w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{left}" w:hanging="{hanging}"/></w:pPr></w:lvl>"#);
}

/// `numbering.xml`: the heading numbering (abstract 0, `w:num` 1) when
/// [`Options::heading_numbers`] is on, then one abstract numbering and one
/// `w:num` per list (so every list numbers from its own start and Word keeps
/// numbering it on edits). All nine levels are defined; the list's own level
/// carries its start and its indent.
pub fn numbering_xml(opts: &Options, lists: &[ListDef]) -> String {
    let mut o = String::with_capacity(1024 + lists.len() * 2048);
    o.push_str(DECL);
    let _ = write!(o, "<w:numbering {W_NS}>");
    if opts.heading_numbers {
        o.push_str(r#"<w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="multilevel"/>"#);
        for k in 0..9u8 {
            let (fmt, text) = (KOREAN[k as usize].0, KOREAN[k as usize].1);
            let style = sid::HEADING.get(k as usize).copied();
            lvl(&mut o, k, 1, fmt, text, true, 0, 0, style);
        }
        o.push_str("</w:abstractNum>");
    }
    for (i, l) in lists.iter().enumerate() {
        let _ = write!(o, r#"<w:abstractNum w:abstractNumId="{}"><w:multiLevelType w:val="hybridMultilevel"/>"#, i + 1);
        for k in 0..9u8 {
            let (fmt, text) = level_format(l.ordered, opts.list_numbers, k);
            let (start, left) = if k == l.ilvl { (l.start, l.left) } else { (1, STEP * k as u32) };
            lvl(&mut o, k, start, fmt, &text, false, left + STEP, STEP, None);
        }
        o.push_str("</w:abstractNum>");
    }
    if opts.heading_numbers {
        let _ = write!(o, r#"<w:num w:numId="{HEADING_NUM}"><w:abstractNumId w:val="0"/></w:num>"#);
    }
    for i in 0..lists.len() {
        let _ = write!(
            o,
            r#"<w:num w:numId="{}"><w:abstractNumId w:val="{}"/></w:num>"#,
            FIRST_LIST_NUM as usize + i,
            i + 1
        );
    }
    o.push_str("</w:numbering>");
    o
}
