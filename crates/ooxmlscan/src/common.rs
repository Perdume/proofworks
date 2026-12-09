//! Checks every Office Open XML package shares: document properties, pictures,
//! embedded files, custom XML, thumbnails, signatures, macros and parts nothing
//! refers to.

use crate::media;
use crate::package::Package;
use crate::report::{Action, Handle, Place, Where};
use crate::sink::{Sink, attr_handle, clip, examples, fmt_n, text_handle};
use crate::xml::{Element, ns};
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Core property elements worth showing, with Korean names.
const CORE_FIELDS: &[(&str, &str)] = &[
    ("creator", "만든 이"),
    ("lastModifiedBy", "마지막으로 수정한 사람"),
    ("title", "제목"),
    ("subject", "주제"),
    ("description", "설명"),
    ("keywords", "태그"),
    ("category", "범주"),
    ("contentStatus", "상태"),
    ("identifier", "식별자"),
    ("version", "버전"),
];

/// Extended (app.xml) property elements worth showing.
const APP_FIELDS: &[(&str, &str)] =
    &[("Company", "회사"), ("Manager", "관리자"), ("HyperlinkBase", "하이퍼링크 기준 주소"), ("Template", "서식 파일")];

pub(crate) fn scan_common(pkg: &Package, sink: &mut Sink) {
    doc_properties(pkg, sink);
    pictures(pkg, sink);
    embedded(pkg, sink);
    custom_xml(pkg, sink);
    signatures(pkg, sink);
    macros(pkg, sink);
    orphans(pkg, sink);
}

fn doc_properties(pkg: &Package, sink: &mut Sink) {
    let root_rels = pkg.rels("");
    let find = |kind: &str, fallback: &str| -> Option<String> {
        root_rels
            .iter()
            .find(|r| !r.external && r.kind() == kind)
            .map(|r| r.target.clone())
            .or_else(|| if pkg.contains(fallback) { Some(fallback.into()) } else { None })
    };
    // core.xml
    if let Some(part) = find("core-properties", "docProps/core.xml") {
        if let Some((_, root)) = sink.dom(pkg, &part) {
            let pi = sink.part(&part);
            let mut shown = Vec::new();
            let mut items: Vec<(&str, &Element)> = Vec::new();
            for e in root.elements() {
                if let Some((_, label)) = CORE_FIELDS.iter().find(|(k, _)| *k == e.local) {
                    let v = e.text();
                    if !v.trim().is_empty() {
                        shown.push(format!("{label}: {}", clip(&v, 40)));
                        items.push((label, e));
                    }
                }
            }
            if !items.is_empty() {
                let f = sink.finding(
                    Place::DocProperties,
                    &part,
                    None,
                    items.len() as u64,
                    format!("파일 속성에 {}", shown.join(", ")),
                    shown.clone(),
                    Action::ClearProperties,
                );
                for (label, e) in items {
                    sink.text(
                        Place::DocProperties,
                        Some(f),
                        pi,
                        Where::Label((*label).into()),
                        label,
                        &e.text(),
                        text_handle(pi, e),
                    );
                }
            }
        }
    }
    // app.xml
    if let Some(part) = find("extended-properties", "docProps/app.xml") {
        if let Some((_, root)) = sink.dom(pkg, &part) {
            let pi = sink.part(&part);
            let mut shown = Vec::new();
            let mut items: Vec<(&str, &Element)> = Vec::new();
            for e in root.elements() {
                if let Some((_, label)) = APP_FIELDS.iter().find(|(k, _)| *k == e.local) {
                    let v = e.text();
                    if !v.trim().is_empty() && !(e.local == "Template" && v.trim().eq_ignore_ascii_case("Normal.dotm"))
                    {
                        shown.push(format!("{label}: {}", clip(&v, 40)));
                        items.push((label, e));
                    }
                }
            }
            if !items.is_empty() {
                let f = sink.finding(
                    Place::DocProperties,
                    &part,
                    None,
                    items.len() as u64,
                    format!("파일 속성에 {}", shown.join(", ")),
                    shown.clone(),
                    Action::ClearProperties,
                );
                for (label, e) in items {
                    sink.text(
                        Place::DocProperties,
                        Some(f),
                        pi,
                        Where::Label((*label).into()),
                        label,
                        &e.text(),
                        text_handle(pi, e),
                    );
                }
            }
        }
    }
    // custom.xml
    if let Some(part) = find("custom-properties", "docProps/custom.xml") {
        if let Some((_, root)) = sink.dom(pkg, &part) {
            let pi = sink.part(&part);
            let props: Vec<&Element> = root.elements().filter(|e| e.local == "property").collect();
            if !props.is_empty() {
                let names: Vec<String> = props.iter().map(|p| String::from(p.attr("name").unwrap_or("?"))).collect();
                let f = sink.finding(
                    Place::CustomProperties,
                    &part,
                    None,
                    props.len() as u64,
                    format!("사용자 지정 속성 {}개: {}", props.len(), clip(&names.join(", "), 80)),
                    examples(&names, 5),
                    Action::ClearProperties,
                );
                for p in props {
                    let name = p.attr("name").unwrap_or("");
                    if let Some(v) = p.elements().next() {
                        sink.text(
                            Place::CustomProperties,
                            Some(f),
                            pi,
                            Where::Label(name.into()),
                            name,
                            &v.text(),
                            text_handle(pi, v),
                        );
                    }
                    sink.text(
                        Place::CustomProperties,
                        Some(f),
                        pi,
                        Where::Label(format!("{name} (이름)")),
                        name,
                        name,
                        attr_handle(pi, p, "name"),
                    );
                }
            }
        }
    }
    // thumbnail
    for r in root_rels.iter().filter(|r| !r.external && r.kind() == "thumbnail") {
        if let Some(b) = pkg.get(&r.target) {
            sink.finding(
                Place::Thumbnail,
                &r.target,
                None,
                1,
                format!(
                    "미리 보기 그림이 들어 있습니다 ({} 바이트). 저장할 때 화면 모습이 담깁니다.",
                    fmt_n(b.len() as u64)
                ),
                Vec::new(),
                Action::RemoveThumbnail,
            );
        }
    }
}

fn is_image_name(n: &str) -> bool {
    let l = n.to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".tif", ".tiff", ".gif", ".bmp", ".webp", ".jfif"].iter().any(|e| l.ends_with(e))
}

fn pictures(pkg: &Package, sink: &mut Sink) {
    let names: Vec<String> = pkg.names().map(String::from).collect();
    for name in names {
        let Some(b) = pkg.get(&name) else { continue };
        if !is_image_name(&name) && media::image_kind(b).is_none() {
            continue;
        }
        let Some(meta) = media::read(b) else { continue };
        if meta.is_empty() {
            continue;
        }
        let pi = sink.part(&name);
        let mut shown = Vec::new();
        if let Some(g) = meta.gps {
            shown.push(format!("촬영 위치 {}", media::format_gps(g)));
        }
        for (k, v) in &meta.fields {
            shown.push(format!("{k}: {}", clip(v, 40)));
        }
        let summary = if shown.is_empty() {
            format!("그림 '{}'에 {} 정보가 들어 있습니다.", short(&name), meta.blocks.join("·"))
        } else {
            format!("그림 '{}'에 {}", short(&name), shown.join(", "))
        };
        let f = sink.finding(
            Place::ImageMetadata,
            &name,
            None,
            (meta.fields.len() + meta.gps.is_some() as usize).max(1) as u64,
            summary,
            shown.clone(),
            Action::StripImageMetadata,
        );
        if let Some(g) = meta.gps {
            sink.text(
                Place::ImageMetadata,
                Some(f),
                pi,
                Where::Label("촬영 위치".into()),
                "촬영 위치",
                &media::format_gps(g),
                Handle::None,
            );
        }
        for (k, v) in &meta.fields {
            sink.text(Place::ImageMetadata, Some(f), pi, Where::Label((*k).into()), k, v, Handle::None);
        }
    }
}

fn short(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

fn file_kind(b: &[u8]) -> &'static str {
    if b.starts_with(b"PK\x03\x04") {
        "압축(오피스·한글 HWPX 등) 파일"
    } else if b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        "OLE 개체(옛 오피스·한글 HWP 등)"
    } else if b.starts_with(b"%PDF") {
        "PDF"
    } else if media::image_kind(b).is_some() {
        "그림"
    } else {
        "파일"
    }
}

fn embedded(pkg: &Package, sink: &mut Sink) {
    let names: Vec<String> = pkg
        .names()
        .filter(|n| {
            let l = n.to_ascii_lowercase();
            l.contains("/embeddings/") || l.starts_with("embeddings/")
        })
        .map(String::from)
        .collect();
    for name in names {
        let Some(b) = pkg.get(&name) else { continue };
        let pi = sink.part(&name);
        let paths = media::paths_in(b, 8);
        let mut summary = format!(
            "{} '{}'이(가) 통째로 들어 있습니다 ({} 바이트).",
            file_kind(b),
            short(&name),
            fmt_n(b.len() as u64)
        );
        if !paths.is_empty() {
            summary.push_str(&format!(" 원본 경로: {}", clip(&paths[0], 80)));
        }
        let f = sink.finding(Place::Embedded, &name, None, 1, summary, examples(&paths, 3), Action::ReportOnly);
        for p in &paths {
            sink.text(Place::Embedded, Some(f), pi, Where::Label("원본 경로".into()), "원본 경로", p, Handle::None);
        }
    }
}

fn custom_xml(pkg: &Package, sink: &mut Sink) {
    let names: Vec<String> = pkg
        .names()
        .filter(|n| {
            let l = n.to_ascii_lowercase();
            l.starts_with("customxml/") && l.ends_with(".xml") && !l.contains("itemprops") && !l.contains("/_rels/")
        })
        .map(String::from)
        .collect();
    for name in names {
        let Some((_, root)) = sink.dom(pkg, &name) else { continue };
        let pi = sink.part(&name);
        let mut texts: Vec<(String, (usize, usize), String)> = Vec::new();
        collect_texts(&root, &mut texts);
        // Bibliography and empty SharePoint shells carry nothing.
        if texts.is_empty() {
            continue;
        }
        let shown: Vec<String> = texts.iter().map(|(k, _, v)| format!("{k}: {}", clip(v, 30))).collect();
        let f = sink.finding(
            Place::CustomXml,
            &name,
            None,
            texts.len() as u64,
            format!("사용자 지정 XML '{}'에 값 {}개 ({})", short(&name), texts.len(), clip(&shown.join(", "), 80)),
            examples(&shown, 5),
            Action::RemoveCustomXml,
        );
        for (k, (s, e), v) in texts {
            sink.text(
                Place::CustomXml,
                Some(f),
                pi,
                Where::Label(k.clone()),
                &k,
                &v,
                Handle::Span { part: pi, start: s as u32, end: e as u32, attr: false },
            );
        }
    }
}

/// (element name, text span, text) of every non-blank text node.
pub(crate) fn collect_texts(e: &Element, out: &mut Vec<(String, (usize, usize), String)>) {
    for n in &e.children {
        match n {
            crate::xml::Node::Text { text, start, end, .. } => {
                if !text.trim().is_empty() {
                    out.push((e.local.clone(), (*start, *end), text.clone()));
                }
            }
            crate::xml::Node::Element(c) => collect_texts(c, out),
        }
    }
}

fn signatures(pkg: &Package, sink: &mut Sink) {
    let sigs: Vec<String> = pkg
        .names()
        .filter(|n| n.to_ascii_lowercase().starts_with("_xmlsignatures/") && n.ends_with(".xml"))
        .map(String::from)
        .collect();
    let sigs: Vec<String> = sigs.into_iter().filter(|n| !n.to_ascii_lowercase().ends_with("origin.sigs")).collect();
    if !sigs.is_empty() {
        sink.finding(
            Place::Signature,
            &sigs[0],
            None,
            sigs.len() as u64,
            format!("디지털 서명 {}개가 들어 있습니다. 서명한 사람의 인증서 정보가 담겨 있고, 사본을 만들면 서명은 풀립니다.", sigs.len()),
            examples(&sigs, 3),
            Action::ReportOnly,
        );
    }
}

fn macros(pkg: &Package, sink: &mut Sink) {
    let vba: Vec<String> =
        pkg.names().filter(|n| n.to_ascii_lowercase().ends_with("vbaproject.bin")).map(String::from).collect();
    for v in vba {
        let size = pkg.get(&v).map_or(0, <[u8]>::len);
        sink.finding(
            Place::Macros,
            &v,
            None,
            1,
            format!(
                "매크로(VBA 코드)가 들어 있습니다 ({} 바이트). 코드 안에 이름·경로가 있을 수 있습니다.",
                fmt_n(size as u64)
            ),
            Vec::new(),
            Action::ReportOnly,
        );
    }
}

fn orphans(pkg: &Package, sink: &mut Sink) {
    if pkg.get("[Content_Types].xml").is_none() || pkg.rels("").is_empty() {
        return;
    }
    let reachable: BTreeSet<String> = pkg.reachable();
    let names: Vec<String> = pkg
        .names()
        .filter(|n| {
            let l = n.to_ascii_lowercase();
            l != "[content_types].xml"
                && !l.ends_with(".rels")
                && !reachable.contains(*n)
                && !l.starts_with("_xmlsignatures/")
        })
        .map(String::from)
        .collect();
    for name in names {
        let pi = sink.part(&name);
        let size = pkg.get(&name).map_or(0, <[u8]>::len);
        let f = sink.finding(
            Place::OrphanParts,
            &name,
            None,
            1,
            format!("어디에서도 쓰지 않는 조각 '{}'({} 바이트)이 파일 안에 남아 있습니다.", name, fmt_n(size as u64)),
            Vec::new(),
            Action::RemoveOrphanParts,
        );
        let l = name.to_ascii_lowercase();
        if l.ends_with(".xml") || l.ends_with(".vml") {
            // Text of an orphan part is checked too; VML is often not well-formed XML,
            // so fall back to stripping tags.
            let Some(b) = pkg.get(&name) else { continue };
            let Ok((text, _)) = crate::xml::decode_part(b) else { continue };
            let mut texts = Vec::new();
            match crate::xml::parse(&text) {
                Ok(root) => collect_texts(&root, &mut texts),
                Err(_) => {
                    let s = strip_tags(&text);
                    if !s.trim().is_empty() {
                        texts.push((String::from("text"), (0, 0), s));
                    }
                }
            }
            for (k, _, v) in texts {
                sink.text(Place::OrphanParts, Some(f), pi, Where::Label(name.clone()), &k, &v, Handle::None);
            }
        }
    }
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    String::from(crate::xml::unescape(&out, false).trim())
}

/// Namespace URI is one of SpreadsheetML's.
pub(crate) fn is_sml(uri: &str) -> bool {
    uri == ns::SML || uri == ns::SML_STRICT
}
