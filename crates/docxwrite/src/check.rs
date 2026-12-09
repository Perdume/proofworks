//! Package and schema rules checked on written parts: what Word needs to open
//! a file without "unreadable content" (well-formed parts, content types,
//! relationships, defined styles and numbering, table shape, child order in
//! the property elements this writer uses).

use crate::Part;
use crate::package::{
    CT_APP, CT_CORE, CT_MAIN, CT_NUMBERING, CT_RELS, CT_SETTINGS, CT_STYLES, REL_APP, REL_CORE, REL_DOC, REL_IMAGE,
    REL_LINK, w3cdtf,
};
use crate::xml::{Element, Node, parse};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Child order of the elements written, from the ECMA-376 schema sequences.
const ORDER: &[(&str, &[&str])] = &[
    (
        "w:pPr",
        &[
            "w:pStyle",
            "w:keepNext",
            "w:keepLines",
            "w:pageBreakBefore",
            "w:framePr",
            "w:widowControl",
            "w:numPr",
            "w:suppressLineNumbers",
            "w:pBdr",
            "w:shd",
            "w:tabs",
            "w:suppressAutoHyphens",
            "w:kinsoku",
            "w:wordWrap",
            "w:overflowPunct",
            "w:topLinePunct",
            "w:autoSpaceDE",
            "w:autoSpaceDN",
            "w:bidi",
            "w:adjustRightInd",
            "w:snapToGrid",
            "w:spacing",
            "w:ind",
            "w:contextualSpacing",
            "w:mirrorIndents",
            "w:suppressOverlap",
            "w:jc",
            "w:textDirection",
            "w:textAlignment",
            "w:textboxTightWrap",
            "w:outlineLvl",
            "w:divId",
            "w:cnfStyle",
            "w:rPr",
            "w:sectPr",
            "w:pPrChange",
        ],
    ),
    (
        "w:rPr",
        &[
            "w:rStyle",
            "w:rFonts",
            "w:b",
            "w:bCs",
            "w:i",
            "w:iCs",
            "w:caps",
            "w:smallCaps",
            "w:strike",
            "w:dstrike",
            "w:outline",
            "w:shadow",
            "w:emboss",
            "w:imprint",
            "w:noProof",
            "w:snapToGrid",
            "w:vanish",
            "w:webHidden",
            "w:color",
            "w:spacing",
            "w:w",
            "w:kern",
            "w:position",
            "w:sz",
            "w:szCs",
            "w:highlight",
            "w:u",
            "w:effect",
            "w:bdr",
            "w:shd",
            "w:fitText",
            "w:vertAlign",
            "w:rtl",
            "w:cs",
            "w:em",
            "w:lang",
            "w:eastAsianLayout",
            "w:specVanish",
            "w:oMath",
        ],
    ),
    ("w:pBdr", &["w:top", "w:left", "w:bottom", "w:right", "w:between", "w:bar"]),
    (
        "w:tblPr",
        &[
            "w:tblStyle",
            "w:tblpPr",
            "w:tblOverlap",
            "w:bidiVisual",
            "w:tblStyleRowBandSize",
            "w:tblStyleColBandSize",
            "w:tblW",
            "w:jc",
            "w:tblCellSpacing",
            "w:tblInd",
            "w:tblBorders",
            "w:shd",
            "w:tblLayout",
            "w:tblCellMar",
            "w:tblLook",
        ],
    ),
    ("w:tblBorders", &["w:top", "w:left", "w:start", "w:bottom", "w:right", "w:end", "w:insideH", "w:insideV"]),
    ("w:tblCellMar", &["w:top", "w:left", "w:start", "w:bottom", "w:right", "w:end"]),
    (
        "w:tcPr",
        &[
            "w:cnfStyle",
            "w:tcW",
            "w:gridSpan",
            "w:hMerge",
            "w:vMerge",
            "w:tcBorders",
            "w:shd",
            "w:noWrap",
            "w:tcMar",
            "w:textDirection",
            "w:tcFitText",
            "w:vAlign",
            "w:hideMark",
        ],
    ),
    (
        "w:sectPr",
        &[
            "w:headerReference",
            "w:footerReference",
            "w:footnotePr",
            "w:endnotePr",
            "w:type",
            "w:pgSz",
            "w:pgMar",
            "w:paperSrc",
            "w:pgBorders",
            "w:lnNumType",
            "w:pgNumType",
            "w:cols",
            "w:formProt",
            "w:vAlign",
            "w:noEndnote",
            "w:titlePg",
            "w:textDirection",
            "w:bidi",
            "w:rtlGutter",
            "w:docGrid",
            "w:printerSettings",
        ],
    ),
    (
        "w:style",
        &[
            "w:name",
            "w:aliases",
            "w:basedOn",
            "w:next",
            "w:link",
            "w:autoRedefine",
            "w:hidden",
            "w:uiPriority",
            "w:semiHidden",
            "w:unhideWhenUsed",
            "w:qFormat",
            "w:locked",
            "w:personal",
            "w:personalCompose",
            "w:personalReply",
            "w:rsid",
            "w:pPr",
            "w:rPr",
            "w:tblPr",
            "w:trPr",
            "w:tcPr",
            "w:tblStylePr",
        ],
    ),
    (
        "w:lvl",
        &[
            "w:start",
            "w:numFmt",
            "w:lvlRestart",
            "w:pStyle",
            "w:isLgl",
            "w:suff",
            "w:lvlText",
            "w:lvlPicBulletId",
            "w:legacy",
            "w:lvlJc",
            "w:pPr",
            "w:rPr",
        ],
    ),
    ("w:abstractNum", &["w:nsid", "w:multiLevelType", "w:tmpl", "w:name", "w:styleLink", "w:numStyleLink", "w:lvl"]),
    ("w:numbering", &["w:numPicBullet", "w:abstractNum", "w:num", "w:numIdMacAtCleanup"]),
    ("w:numPr", &["w:ilvl", "w:numId", "w:numberingChange", "w:ins"]),
    ("w:tc", &["w:tcPr", "w:p", "w:tbl"]),
    ("w:tr", &["w:tblPrEx", "w:trPr", "w:tc"]),
    ("w:tbl", &["w:tblPr", "w:tblGrid", "w:tr"]),
    ("w:r", &["w:rPr", "w:t", "w:br", "w:tab", "w:drawing"]),
    ("w:docDefaults", &["w:rPrDefault", "w:pPrDefault"]),
    ("w:styles", &["w:docDefaults", "w:latentStyles", "w:style"]),
];

fn order_errors(e: &Element, path: &str, out: &mut Vec<String>) {
    if let Some((_, seq)) = ORDER.iter().find(|(n, _)| *n == e.name) {
        // w:r children (t, br, tab) may repeat in any order after rPr
        let free = e.name == "w:r" || e.name == "w:tc";
        let mut last = 0;
        for c in e.elements() {
            match seq.iter().position(|s| *s == c.name) {
                None => out.push(format!("{path}: {} not allowed in {}", c.name, e.name)),
                Some(k) => {
                    let k = if free && k > 0 { 1 } else { k };
                    if k < last {
                        out.push(format!("{path}: {} out of schema order in {}", c.name, e.name));
                    }
                    last = k;
                }
            }
        }
    }
    for c in e.elements() {
        order_errors(c, path, out);
    }
}

fn walk<'a>(e: &'a Element, f: &mut impl FnMut(&'a Element)) {
    f(e);
    for c in e.elements() {
        walk(c, f);
    }
}

/// Every broken rule found in `parts` (empty when the package is sound).
pub fn check(parts: &[Part]) -> Vec<String> {
    let mut bad = Vec::new();
    let mut names = BTreeSet::new();
    for p in parts {
        if !names.insert(p.name.as_str()) {
            bad.push(format!("part {} twice", p.name));
        }
        if p.name.starts_with('/') || p.name.contains('\\') || p.name.is_empty() {
            bad.push(format!("bad part name {:?}", p.name));
        }
    }
    let mut xml: BTreeMap<&str, Element> = BTreeMap::new();
    for p in parts {
        if p.name.starts_with("word/media/") {
            // a picture: its format must match its extension
            let ext = p.name.rsplit('.').next().unwrap_or("");
            if crate::image::Format::sniff(&p.data).map(|f| f.ext()) != Some(ext) {
                bad.push(format!("{}: not a {ext} picture", p.name));
            }
            continue;
        }
        match parse(&p.data) {
            Ok(e) => {
                xml.insert(p.name.as_str(), e);
            }
            Err(e) => bad.push(format!("{}: {e}", p.name)),
        }
    }
    let get = |n: &str| xml.get(n);
    for need in ["[Content_Types].xml", "_rels/.rels", "word/document.xml", "word/_rels/document.xml.rels"] {
        if !names.contains(need) {
            bad.push(format!("missing part {need}"));
        }
    }

    // content types
    if let Some(ct) = get("[Content_Types].xml") {
        let mut defaults = BTreeMap::new();
        let mut overrides = BTreeMap::new();
        for e in ct.elements() {
            match (e.name.as_str(), e.attr("ContentType")) {
                ("Default", Some(t)) => {
                    defaults.insert(e.attr("Extension").unwrap_or("").to_ascii_lowercase(), t.to_string());
                }
                ("Override", Some(t)) => {
                    overrides.insert(e.attr("PartName").unwrap_or("").to_string(), t.to_string());
                }
                _ => bad.push(format!("[Content_Types].xml: bad {}", e.name)),
            }
        }
        for p in parts.iter().filter(|p| p.name != "[Content_Types].xml") {
            let key = format!("/{}", p.name);
            let ext = p.name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            let t = overrides.get(&key).or_else(|| defaults.get(&ext));
            let want = match p.name.as_str() {
                "word/document.xml" => Some(CT_MAIN),
                "word/styles.xml" => Some(CT_STYLES),
                "word/numbering.xml" => Some(CT_NUMBERING),
                "word/settings.xml" => Some(CT_SETTINGS),
                "docProps/core.xml" => Some(CT_CORE),
                "docProps/app.xml" => Some(CT_APP),
                n if n.ends_with(".rels") => Some(CT_RELS),
                _ => None,
            };
            match (t, want) {
                (None, _) => bad.push(format!("{}: no content type", p.name)),
                (Some(t), Some(w)) if t != w => bad.push(format!("{}: content type {t}, want {w}", p.name)),
                _ => {}
            }
        }
        for k in overrides.keys() {
            if !k.strip_prefix('/').is_some_and(|n| names.contains(n)) {
                bad.push(format!("[Content_Types].xml: override for missing part {k}"));
            }
        }
    }

    // package relationships
    if let Some(r) = get("_rels/.rels") {
        let mut have_doc = false;
        for e in r.elements() {
            let (t, target) = (e.attr("Type").unwrap_or(""), e.attr("Target").unwrap_or(""));
            let target = target.trim_start_matches('/');
            if [REL_DOC, REL_CORE, REL_APP].contains(&t) && !names.contains(target) {
                bad.push(format!("_rels/.rels: target {target} missing"));
            }
            have_doc |= t == REL_DOC && target == "word/document.xml";
        }
        if !have_doc {
            bad.push("_rels/.rels: no officeDocument relationship to word/document.xml".to_string());
        }
    }

    // document relationships
    let mut rel_ids: BTreeMap<String, (String, bool)> = BTreeMap::new();
    if let Some(r) = get("word/_rels/document.xml.rels") {
        for e in r.elements() {
            let id = e.attr("Id").unwrap_or("").to_string();
            let t = e.attr("Type").unwrap_or("").to_string();
            let external = e.attr("TargetMode") == Some("External");
            let target = e.attr("Target").unwrap_or("");
            if !external && !names.contains(format!("word/{target}").as_str()) {
                bad.push(format!("document.xml.rels: {id} target word/{target} missing"));
            }
            if t == REL_LINK && !external {
                bad.push(format!("document.xml.rels: hyperlink {id} not external"));
            }
            if external && target.bytes().any(|b| b <= b' ' || b >= 0x7F || b"\"<>\\^`{|}".contains(&b)) {
                bad.push(format!("document.xml.rels: {id} target is not a URI: {target:?}"));
            }
            if rel_ids.insert(id.clone(), (t, external)).is_some() {
                bad.push(format!("document.xml.rels: id {id} twice"));
            }
        }
    }

    // styles
    let mut style_types: BTreeMap<String, String> = BTreeMap::new();
    if let Some(s) = get("word/styles.xml") {
        order_errors(s, "styles.xml", &mut bad);
        for e in s.elements().filter(|e| e.name == "w:style") {
            let id = e.attr("w:styleId").unwrap_or("").to_string();
            if style_types.insert(id.clone(), e.attr("w:type").unwrap_or("paragraph").to_string()).is_some() {
                bad.push(format!("styles.xml: style {id} twice"));
            }
        }
        for e in s.elements().filter(|e| e.name == "w:style") {
            if let Some(b) = e.child_val("w:basedOn") {
                if !style_types.contains_key(b) {
                    bad.push(format!("styles.xml: basedOn missing style {b}"));
                }
            }
        }
        for l in 1..=6 {
            let id = format!("Heading{l}");
            let lvl = s
                .elements()
                .find(|e| e.attr("w:styleId") == Some(id.as_str()))
                .and_then(|e| e.child("w:pPr"))
                .and_then(|p| p.child_val("w:outlineLvl"))
                .map(String::from);
            if lvl != Some(format!("{}", l - 1)) {
                bad.push(format!("styles.xml: {id} without outline level {}", l - 1));
            }
        }
    }

    // numbering
    let mut num_ids = BTreeSet::new();
    if let Some(n) = get("word/numbering.xml") {
        order_errors(n, "numbering.xml", &mut bad);
        let mut abs = BTreeSet::new();
        for a in n.elements().filter(|e| e.name == "w:abstractNum") {
            if !abs.insert(a.attr("w:abstractNumId").unwrap_or("")) {
                bad.push("numbering.xml: abstractNum id twice".to_string());
            }
            let mut lv = BTreeSet::new();
            for l in a.elements().filter(|e| e.name == "w:lvl") {
                match l.attr("w:ilvl").and_then(|v| v.parse::<u8>().ok()) {
                    Some(k) if k <= 8 && lv.insert(k) => {}
                    _ => bad.push("numbering.xml: bad or repeated lvl".to_string()),
                }
                if let Some(s) = l.child_val("w:start").and_then(|v| v.parse::<i64>().ok()) {
                    if !(0..=32767).contains(&s) {
                        bad.push(format!("numbering.xml: start {s} out of Word's range"));
                    }
                }
                if let Some(p) = l.child_val("w:pStyle") {
                    if style_types.get(p).map(String::as_str) != Some("paragraph") {
                        bad.push(format!("numbering.xml: lvl pStyle {p} not a paragraph style"));
                    }
                }
            }
        }
        for m in n.elements().filter(|e| e.name == "w:num") {
            let id = m.attr("w:numId").unwrap_or("").to_string();
            if !abs.contains(m.child_val("w:abstractNumId").unwrap_or("")) {
                bad.push(format!("numbering.xml: num {id} names a missing abstractNum"));
            }
            if !num_ids.insert(id.clone()) {
                bad.push(format!("numbering.xml: num {id} twice"));
            }
        }
    }
    if let Some(s) = get("word/styles.xml") {
        walk(s, &mut |e| {
            if e.name == "w:numId" && !num_ids.contains(e.attr("w:val").unwrap_or("")) {
                bad.push(format!("styles.xml: numId {} not defined", e.attr("w:val").unwrap_or("")));
            }
        });
    }

    // body
    if let Some(d) = get("word/document.xml") {
        order_errors(d, "document.xml", &mut bad);
        match d.child("w:body") {
            None => bad.push("document.xml: no w:body".to_string()),
            Some(body) => {
                let kids: Vec<&Element> = body.elements().collect();
                if kids.last().map(|e| e.name.as_str()) != Some("w:sectPr") {
                    bad.push("document.xml: the body does not end with w:sectPr".to_string());
                }
                for w in kids.windows(2) {
                    if w[0].name == "w:tbl" && w[1].name == "w:tbl" {
                        bad.push("document.xml: two tables touch (Word joins them)".to_string());
                    }
                }
                if kids.len() >= 2 && kids[kids.len() - 2].name == "w:tbl" {
                    bad.push("document.xml: the body ends with a table".to_string());
                }
            }
        }
        let mut used_rels = BTreeSet::new();
        let mut drawing_ids = BTreeSet::new();
        walk(d, &mut |e| match e.name.as_str() {
            "w:tbl" => {
                let cols = e.child("w:tblGrid").map_or(0, |g| g.elements().filter(|c| c.name == "w:gridCol").count());
                let rows: Vec<&Element> = e.elements().filter(|c| c.name == "w:tr").collect();
                if rows.is_empty() || cols == 0 {
                    bad.push("document.xml: table without rows or columns".to_string());
                }
                for r in rows {
                    let n: usize = r
                        .elements()
                        .filter(|c| c.name == "w:tc")
                        .map(|c| {
                            c.child("w:tcPr")
                                .and_then(|p| p.child_val("w:gridSpan"))
                                .and_then(|v| v.parse::<usize>().ok())
                                .unwrap_or(1)
                        })
                        .sum();
                    if n != cols {
                        bad.push(format!("document.xml: row of {n} cells in a grid of {cols}"));
                    }
                }
            }
            "w:tc" => {
                if e.elements().last().map(|c| c.name.as_str()) != Some("w:p") {
                    bad.push("document.xml: cell does not end with a paragraph".to_string());
                }
            }
            "w:pStyle" | "w:rStyle" | "w:tblStyle" => {
                let want = match e.name.as_str() {
                    "w:pStyle" => "paragraph",
                    "w:rStyle" => "character",
                    _ => "table",
                };
                let v = e.attr("w:val").unwrap_or("");
                if style_types.get(v).map(String::as_str) != Some(want) {
                    bad.push(format!("document.xml: {} {v} is not a defined {want} style", e.name));
                }
            }
            "w:numId" => {
                if !num_ids.contains(e.attr("w:val").unwrap_or("")) {
                    bad.push(format!("document.xml: numId {} not defined", e.attr("w:val").unwrap_or("")));
                }
            }
            "w:ilvl" => {
                if !e.attr("w:val").and_then(|v| v.parse::<u8>().ok()).is_some_and(|v| v <= 8) {
                    bad.push("document.xml: ilvl out of 0..=8".to_string());
                }
            }
            "w:hyperlink" => {
                if let Some(id) = e.attr("r:id") {
                    used_rels.insert(id.to_string());
                    match rel_ids.get(id) {
                        Some((t, true)) if t == REL_LINK => {}
                        _ => bad.push(format!("document.xml: hyperlink {id} has no external hyperlink relationship")),
                    }
                }
                if e.attr("r:id").is_some() == e.attr("w:anchor").is_some() {
                    bad.push("document.xml: hyperlink needs exactly one of r:id and w:anchor".to_string());
                }
            }
            "a:blip" => match e.attr("r:embed") {
                Some(id) => match rel_ids.get(id) {
                    Some((t, false)) if t == REL_IMAGE => {}
                    _ => bad.push(format!("document.xml: picture {id} has no image relationship")),
                },
                None => bad.push("document.xml: a:blip without r:embed".to_string()),
            },
            "wp:docPr" => {
                if !e.attr("id").and_then(|v| v.parse::<u32>().ok()).is_some_and(|v| v > 0) {
                    bad.push("document.xml: drawing without a positive wp:docPr id".to_string());
                } else if !drawing_ids.insert(e.attr("id").unwrap_or("").to_string()) {
                    bad.push("document.xml: drawing id used twice".to_string());
                }
            }
            "w:t" => {
                let t = e.text();
                let edge = t.starts_with([' ', '\t', '\n']) || t.ends_with([' ', '\t', '\n']);
                if edge && e.attr("xml:space") != Some("preserve") {
                    bad.push("document.xml: w:t with edge spaces lacks xml:space=\"preserve\"".to_string());
                }
                if e.children.iter().any(|c| matches!(c, Node::Element(_))) {
                    bad.push("document.xml: element inside w:t".to_string());
                }
            }
            _ => {}
        });
        for (id, (t, _)) in &rel_ids {
            if t == REL_LINK && !used_rels.contains(id) {
                bad.push(format!("document.xml.rels: hyperlink {id} never used"));
            }
        }
    }

    // core properties
    if let Some(c) = get("docProps/core.xml") {
        for e in c.elements() {
            if e.name == "dcterms:created" && !w3cdtf(&e.text()) {
                bad.push("core.xml: created is not W3CDTF".to_string());
            }
            if e.name == "cp:lastModifiedBy" {
                bad.push("core.xml: lastModifiedBy written".to_string());
            }
        }
    }
    bad
}
