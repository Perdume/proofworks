//! Package parts: content types, relationships, settings, core and app
//! properties.

use crate::document::FIRST_LINK_RID;
use crate::xml::{push_attr, push_text};
use alloc::string::String;
use core::fmt::Write;

const DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n";

pub const CT_MAIN: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
pub const CT_STYLES: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml";
pub const CT_NUMBERING: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml";
pub const CT_SETTINGS: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml";
pub const CT_CORE: &str = "application/vnd.openxmlformats-package.core-properties+xml";
pub const CT_APP: &str = "application/vnd.openxmlformats-officedocument.extended-properties+xml";
pub const CT_RELS: &str = "application/vnd.openxmlformats-package.relationships+xml";

pub const REL_DOC: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
pub const REL_CORE: &str = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
pub const REL_APP: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties";
pub const REL_STYLES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
pub const REL_NUMBERING: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering";
pub const REL_SETTINGS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings";
pub const REL_LINK: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
pub const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// `[Content_Types].xml` (with a default content type per picture format used).
pub fn content_types(media: &[crate::image::Format]) -> String {
    let mut o = String::from(DECL);
    let _ = write!(
        o,
        concat!(
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">"#,
            r#"<Default Extension="rels" ContentType="{}"/><Default Extension="xml" ContentType="application/xml"/>{}"#,
            r#"<Override PartName="/word/document.xml" ContentType="{}"/>"#,
            r#"<Override PartName="/word/styles.xml" ContentType="{}"/>"#,
            r#"<Override PartName="/word/numbering.xml" ContentType="{}"/>"#,
            r#"<Override PartName="/word/settings.xml" ContentType="{}"/>"#,
            r#"<Override PartName="/docProps/core.xml" ContentType="{}"/>"#,
            r#"<Override PartName="/docProps/app.xml" ContentType="{}"/></Types>"#
        ),
        CT_RELS,
        media_defaults(media),
        CT_MAIN,
        CT_STYLES,
        CT_NUMBERING,
        CT_SETTINGS,
        CT_CORE,
        CT_APP
    );
    o
}

fn media_defaults(media: &[crate::image::Format]) -> String {
    let mut o = String::new();
    let mut seen: alloc::vec::Vec<&str> = alloc::vec::Vec::new();
    for f in media {
        if !seen.contains(&f.ext()) {
            seen.push(f.ext());
            let _ = write!(o, r#"<Default Extension="{}" ContentType="{}"/>"#, f.ext(), f.mime());
        }
    }
    o
}

/// `_rels/.rels`.
pub fn package_rels() -> String {
    let mut o = String::from(DECL);
    let _ = write!(
        o,
        concat!(
            r#"<Relationships xmlns="{}"><Relationship Id="rId1" Type="{}" Target="word/document.xml"/>"#,
            r#"<Relationship Id="rId2" Type="{}" Target="docProps/core.xml"/>"#,
            r#"<Relationship Id="rId3" Type="{}" Target="docProps/app.xml"/></Relationships>"#
        ),
        RELS_NS, REL_DOC, REL_CORE, REL_APP
    );
    o
}

/// `word/_rels/document.xml.rels`: styles, numbering, settings, one
/// external relationship per distinct link address, then the pictures
/// (`rImg1` → `media/image1.png`, ...).
pub fn document_rels(links: &[String], media: &[crate::image::Format]) -> String {
    let mut o = String::from(DECL);
    let _ = write!(
        o,
        concat!(
            r#"<Relationships xmlns="{}"><Relationship Id="rId1" Type="{}" Target="styles.xml"/>"#,
            r#"<Relationship Id="rId2" Type="{}" Target="numbering.xml"/>"#,
            r#"<Relationship Id="rId3" Type="{}" Target="settings.xml"/>"#
        ),
        RELS_NS, REL_STYLES, REL_NUMBERING, REL_SETTINGS
    );
    for (i, url) in links.iter().enumerate() {
        let _ = write!(o, r#"<Relationship Id="rId{}" Type="{}" Target=""#, FIRST_LINK_RID + i, REL_LINK);
        push_attr(&mut o, url);
        o.push_str(r#"" TargetMode="External"/>"#);
    }
    for (i, f) in media.iter().enumerate() {
        let _ = write!(o, r#"<Relationship Id="rImg{n}" Type="{REL_IMAGE}" Target="media/image{n}.{}"/>"#, f.ext(), n = i + 1);
    }
    o.push_str("</Relationships>");
    o
}

/// `word/settings.xml`: Word 2013+ layout (no compatibility mode), 40 pt
/// default tab stops, Korean as the East Asian theme language.
pub fn settings() -> String {
    let mut o = String::from(DECL);
    o.push_str(concat!(
        r#"<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
        r#"<w:zoom w:percent="100"/><w:defaultTabStop w:val="800"/>"#,
        r#"<w:characterSpacingControl w:val="doNotCompress"/><w:compat>"#,
        r#"<w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/>"#,
        r#"</w:compat><w:themeFontLang w:val="en-US" w:eastAsia="ko-KR"/></w:settings>"#
    ));
    o
}

/// Whether `s` is a W3CDTF time Word accepts: `YYYY-MM-DDThh:mm:ss` with
/// optional `.s+`, then `Z` or `±hh:mm`.
pub fn w3cdtf(s: &str) -> bool {
    let b = s.as_bytes();
    let d = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    if b.len() < 20 || !(0..4).all(d) || b[4] != b'-' || !d(5) || !d(6) || b[7] != b'-' || !d(8) || !d(9) {
        return false;
    }
    if b[10] != b'T' || !d(11) || !d(12) || b[13] != b':' || !d(14) || !d(15) || b[16] != b':' || !d(17) || !d(18) {
        return false;
    }
    let num = |i: usize| (b[i] - b'0') as u32 * 10 + (b[i + 1] - b'0') as u32;
    if !(1..=12).contains(&num(5)) || !(1..=31).contains(&num(8)) || num(11) > 23 || num(14) > 59 || num(17) > 60 {
        return false;
    }
    let mut i = 19;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let st = i;
        while d(i) {
            i += 1;
        }
        if i == st {
            return false;
        }
    }
    match &b[i..] {
        [b'Z'] => true,
        [b'+' | b'-', h1, h2, b':', m1, m2] => [h1, h2, m1, m2].iter().all(|c| c.is_ascii_digit()),
        _ => false,
    }
}

/// `docProps/core.xml`: title when given, author and creation time only when
/// set in the options (a creation time that is not W3CDTF is left out, because
/// Word refuses the file).
pub fn core(title: &str, creator: &str, created: &str) -> String {
    let mut o = String::from(DECL);
    o.push_str(concat!(
        r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties""#,
        r#" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/""#,
        r#" xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">"#
    ));
    if title.chars().any(|c| crate::xml::keep_char(c) && !c.is_whitespace()) {
        o.push_str("<dc:title>");
        push_text(&mut o, title);
        o.push_str("</dc:title>");
    }
    if creator.chars().any(|c| crate::xml::keep_char(c) && !c.is_whitespace()) {
        o.push_str("<dc:creator>");
        push_text(&mut o, creator);
        o.push_str("</dc:creator>");
    }
    if w3cdtf(created) {
        o.push_str(r#"<dcterms:created xsi:type="dcterms:W3CDTF">"#);
        o.push_str(created);
        o.push_str("</dcterms:created>");
    }
    o.push_str("</cp:coreProperties>");
    o
}

/// `docProps/app.xml`.
pub fn app() -> String {
    let mut o = String::from(DECL);
    o.push_str(concat!(
        r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties">"#,
        r#"<Application>docxwrite</Application></Properties>"#
    ));
    o
}
