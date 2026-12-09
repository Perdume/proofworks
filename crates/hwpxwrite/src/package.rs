//! The fixed parts of the package around the header and the section.

use crate::header::{NAMESPACES, XML_DECL};
use crate::image::Format;
use crate::options::Options;
use crate::xml::push_text;
use alloc::string::String;

/// The `mimetype` part: first entry of the ZIP, stored (not compressed).
pub const MIMETYPE: &str = "application/hwp+zip";

/// `version.xml`: the format version (OWPML 1.5) exactly as Hangul 2024 writes
/// it, typo `tagetApplication` included (python-hwpx measured 47 of 47 Hangul
/// files with these attributes).
pub(crate) const VERSION_XML: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes" ?>"#,
    r#"<hv:HCFVersion xmlns:hv="http://www.hancom.co.kr/hwpml/2011/version" tagetApplication="WORDPROCESSOR" major="5" minor="1" micro="1""#,
    r#" buildNumber="0" os="1" xmlVersion="1.5" application="Hancom Office Hangul" appVersion="13, 0, 0, 1408 WIN32LEWindows_10"/>"#
);

pub(crate) const SETTINGS_XML: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes" ?>"#,
    r#"<ha:HWPApplicationSetting xmlns:ha="http://www.hancom.co.kr/hwpml/2011/app" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0">"#,
    r#"<ha:CaretPosition listIDRef="0" paraIDRef="0" pos="0"/></ha:HWPApplicationSetting>"#
);

pub(crate) const CONTAINER_XML: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes" ?>"#,
    r#"<ocf:container xmlns:ocf="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:hpf="http://www.hancom.co.kr/schema/2011/hpf">"#,
    r#"<ocf:rootfiles><ocf:rootfile full-path="Contents/content.hpf" media-type="application/hwpml-package+xml"/>"#,
    r#"<ocf:rootfile full-path="Preview/PrvText.txt" media-type="text/plain"/>"#,
    r#"<ocf:rootfile full-path="META-INF/container.rdf" media-type="application/rdf+xml"/></ocf:rootfiles></ocf:container>"#
);

pub(crate) const CONTAINER_RDF: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes" ?>"#,
    r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">"#,
    r#"<rdf:Description rdf:about=""><ns0:hasPart xmlns:ns0="http://www.hancom.co.kr/hwpml/2016/meta/pkg#" rdf:resource="Contents/header.xml"/></rdf:Description>"#,
    r#"<rdf:Description rdf:about="Contents/header.xml"><rdf:type rdf:resource="http://www.hancom.co.kr/hwpml/2016/meta/pkg#HeaderFile"/></rdf:Description>"#,
    r#"<rdf:Description rdf:about=""><ns0:hasPart xmlns:ns0="http://www.hancom.co.kr/hwpml/2016/meta/pkg#" rdf:resource="Contents/section0.xml"/></rdf:Description>"#,
    r#"<rdf:Description rdf:about="Contents/section0.xml"><rdf:type rdf:resource="http://www.hancom.co.kr/hwpml/2016/meta/pkg#SectionFile"/></rdf:Description>"#,
    r#"<rdf:Description rdf:about=""><rdf:type rdf:resource="http://www.hancom.co.kr/hwpml/2016/meta/pkg#Document"/></rdf:Description></rdf:RDF>"#
);

pub(crate) const MANIFEST_XML: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes" ?>"#,
    r#"<odf:manifest xmlns:odf="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"/>"#
);

/// `Contents/content.hpf`: metadata, manifest and spine. `pictures` are the
/// formats of `BinData/image1..`, listed between the header and the section
/// as Hangul does.
pub(crate) fn content_hpf(title: &str, opts: &Options, pictures: &[Format]) -> String {
    let mut o = String::with_capacity(2048);
    o.push_str(XML_DECL);
    o.push_str("<opf:package");
    o.push_str(NAMESPACES);
    o.push_str(r#" version="" unique-identifier="" id=""><opf:metadata>"#);
    if title.is_empty() {
        o.push_str("<opf:title/>");
    } else {
        o.push_str("<opf:title>");
        push_text(&mut o, title);
        o.push_str("</opf:title>");
    }
    o.push_str("<opf:language>ko</opf:language>");
    let meta = |o: &mut String, name: &str, value: &str| {
        o.push_str(r#"<opf:meta name=""#);
        o.push_str(name);
        if value.is_empty() {
            o.push_str(r#"" content="text"/>"#);
        } else {
            o.push_str(r#"" content="text">"#);
            push_text(o, value);
            o.push_str("</opf:meta>");
        }
    };
    meta(&mut o, "creator", &opts.creator);
    meta(&mut o, "subject", "");
    meta(&mut o, "description", "");
    meta(&mut o, "lastsaveby", &opts.creator);
    meta(&mut o, "CreatedDate", &opts.created);
    meta(&mut o, "ModifiedDate", &opts.created);
    meta(&mut o, "date", "");
    meta(&mut o, "keyword", "");
    o.push_str(concat!(
        "</opf:metadata><opf:manifest>",
        r#"<opf:item id="header" href="Contents/header.xml" media-type="application/xml"/>"#,
    ));
    for (i, f) in pictures.iter().enumerate() {
        let n = i + 1;
        o.push_str(&alloc::format!(
            r#"<opf:item id="image{n}" href="BinData/image{n}.{}" media-type="{}" isEmbeded="1"/>"#,
            f.ext(),
            f.mime()
        ));
    }
    o.push_str(concat!(
        r#"<opf:item id="section0" href="Contents/section0.xml" media-type="application/xml"/>"#,
        r#"<opf:item id="settings" href="settings.xml" media-type="application/xml"/>"#,
        "</opf:manifest><opf:spine>",
        r#"<opf:itemref idref="header" linear="yes"/><opf:itemref idref="section0" linear="yes"/>"#,
        "</opf:spine></opf:package>"
    ));
    o
}
