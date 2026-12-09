//! Package rules of HWPX, checked on parts before they are packed: what the
//! gate asserts on every written document, and what a product can run as a
//! last guard.

use crate::Part;
use crate::image::Format;
use crate::package::MIMETYPE;
use crate::xml::{Element, parse};
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Parts every package needs.
pub const REQUIRED: [&str; 7] = [
    "mimetype",
    "version.xml",
    "Contents/header.xml",
    "Contents/section0.xml",
    "Contents/content.hpf",
    "META-INF/container.xml",
    "settings.xml",
];

fn n(e: &Element, a: &str) -> Option<u64> {
    e.get(a)?.parse().ok()
}

/// Every rule a written package breaks (empty: all hold).
pub fn check(parts: &[Part]) -> Vec<String> {
    let mut bad = Vec::new();
    match parts.first() {
        Some(p) if p.name == "mimetype" => {
            if p.data != MIMETYPE.as_bytes() {
                bad.push(format!("mimetype is {:?}, not {MIMETYPE}", String::from_utf8_lossy(&p.data)));
            }
            if p.compress {
                bad.push("mimetype must be stored, not compressed".to_string());
            }
        }
        _ => bad.push("mimetype must be the first part".to_string()),
    }
    let mut names = BTreeSet::new();
    for p in parts {
        if !names.insert(p.name.as_str()) {
            bad.push(format!("part {} appears twice", p.name));
        }
        if p.name != "mimetype" && !p.name.starts_with("BinData/") && !p.compress {
            bad.push(format!("{} marked stored; only mimetype and pictures may be", p.name));
        }
    }
    for r in REQUIRED {
        if !names.contains(r) {
            bad.push(format!("missing part {r}"));
        }
    }
    let mut xml = alloc::collections::BTreeMap::new();
    for p in parts {
        if p.name.ends_with(".xml") || p.name.ends_with(".hpf") || p.name.ends_with(".rdf") {
            if !p.data.starts_with(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes" ?>"#) {
                bad.push(format!("{}: XML declaration is not Hangul's (standalone=\"yes\")", p.name));
            }
            match parse(&p.data) {
                Ok(e) => {
                    xml.insert(p.name.as_str(), e);
                }
                Err(e) => bad.push(format!("{}: not well-formed XML ({} at byte {})", p.name, e.what, e.at)),
            }
        }
    }
    if let Some(c) = xml.get("META-INF/container.xml") {
        let roots: Vec<&str> = c
            .descendants()
            .into_iter()
            .filter(|e| e.local() == "rootfile")
            .filter_map(|e| e.get("full-path"))
            .collect();
        if roots.first() != Some(&"Contents/content.hpf") {
            bad.push("container.xml: the first rootfile is not Contents/content.hpf".to_string());
        }
        for r in roots {
            if !names.contains(r) {
                bad.push(format!("container.xml names a missing part {r}"));
            }
        }
    }
    let mut sections = 0u64;
    let mut pictures: BTreeSet<String> = BTreeSet::new();
    let mut listed: BTreeSet<String> = BTreeSet::new();
    if let Some(hpf) = xml.get("Contents/content.hpf") {
        let all = hpf.descendants();
        let items: Vec<(&str, &str)> = all
            .iter()
            .filter(|e| e.name == "opf:item")
            .map(|e| (e.get("id").unwrap_or(""), e.get("href").unwrap_or("")))
            .collect();
        for (_, href) in &items {
            if !names.contains(href) {
                bad.push(format!("content.hpf manifest names a missing part {href}"));
            }
        }
        for e in all.iter().filter(|e| e.name == "opf:item") {
            let href = e.get("href").unwrap_or("");
            if !href.starts_with("BinData/") {
                continue;
            }
            let Some(p) = parts.iter().find(|p| p.name == href) else { continue };
            match Format::sniff(&p.data) {
                None => bad.push(format!("{href} is not a picture")),
                Some(f) => {
                    if e.get("media-type") != Some(f.mime()) {
                        bad.push(format!("{href}: media-type {:?}, the data is {}", e.get("media-type"), f.mime()));
                    }
                    if !href.ends_with(&format!(".{}", f.ext())) {
                        bad.push(format!("{href}: name does not end in .{}", f.ext()));
                    }
                }
            }
            if e.get("isEmbeded") != Some("1") {
                bad.push(format!("{href}: manifest item without isEmbeded=\"1\""));
            }
        }
        for (id, href) in items.iter().filter(|(_, h)| h.starts_with("BinData/")) {
            pictures.insert(id.to_string());
            listed.insert(href.to_string());
        }
        let spine: Vec<&str> = all.iter().filter(|e| e.name == "opf:itemref").filter_map(|e| e.get("idref")).collect();
        for id in &spine {
            if !items.iter().any(|(i, _)| i == id) {
                bad.push(format!("content.hpf spine names unknown item {id}"));
            }
        }
        if spine.first() != Some(&"header") {
            bad.push("content.hpf spine does not start with the header".to_string());
        }
        sections = items.iter().filter(|(_, h)| h.starts_with("Contents/section")).count() as u64;
    }
    let head = xml.get("Contents/header.xml");
    let sec = xml.get("Contents/section0.xml");
    if let Some(h) = head {
        if n(h, "secCnt") != Some(sections) {
            bad.push(format!("header secCnt {:?} but {sections} sections in the manifest", h.get("secCnt")));
        }
    }
    if let (Some(h), Some(s)) = (head, sec) {
        refs(h, s, &pictures, &mut bad);
    }
    for p in parts.iter().filter(|p| p.name.starts_with("BinData/")) {
        if !listed.contains(&p.name) {
            bad.push(format!("{} is not in the manifest", p.name));
        }
    }
    bad
}

struct Counts {
    chars: u64,
    paras: u64,
    styles: u64,
    fills: u64,
    numberings: u64,
    bullets: u64,
}

fn refs(h: &Element, s: &Element, pictures: &BTreeSet<String>, bad: &mut Vec<String>) {
    let mut c = Counts { chars: 0, paras: 0, styles: 0, fills: 0, numberings: 0, bullets: 0 };
    if let Some(rl) = h.child("hh:refList") {
        for list in rl.elements() {
            let (base, slot) = match list.name.as_str() {
                "hh:charProperties" => (0, &mut c.chars),
                "hh:paraProperties" => (0, &mut c.paras),
                "hh:styles" => (0, &mut c.styles),
                "hh:borderFills" => (1, &mut c.fills),
                "hh:numberings" => (1, &mut c.numberings),
                "hh:bullets" => (1, &mut c.bullets),
                _ => continue,
            };
            let items: Vec<&Element> = list.elements().collect();
            if n(list, "itemCnt") != Some(items.len() as u64) {
                bad.push(format!("{}: itemCnt {:?} but {} items", list.name, list.get("itemCnt"), items.len()));
            }
            for (i, e) in items.iter().enumerate() {
                if n(e, "id") != Some(i as u64 + base) {
                    bad.push(format!(
                        "{}: item {i} has id {:?} (Hangul finds definitions by place)",
                        list.name,
                        e.get("id")
                    ));
                }
            }
            *slot = items.len() as u64;
        }
    } else {
        bad.push("header.xml without hh:refList".to_string());
        return;
    }
    let fill_ok = |v: Option<u64>| v.is_some_and(|x| x >= 1 && x <= c.fills);
    for e in h.descendants() {
        match e.local() {
            "charPr" if !fill_ok(n(e, "borderFillIDRef")) => {
                bad.push("charPr borderFillIDRef out of range".to_string())
            }
            "border" if !fill_ok(n(e, "borderFillIDRef")) => bad.push("paraPr border out of range".to_string()),
            "heading" => {
                let id = n(e, "idRef");
                let ok = match e.get("type") {
                    Some("NUMBER") => id.is_some_and(|x| x >= 1 && x <= c.numberings),
                    Some("BULLET") => id.is_some_and(|x| x >= 1 && x <= c.bullets),
                    Some("NONE" | "OUTLINE") => true,
                    _ => false,
                };
                if !ok {
                    bad.push(format!("paraPr heading {:?} {:?} refers to nothing", e.get("type"), e.get("idRef")));
                }
            }
            "style" => {
                if !n(e, "paraPrIDRef").is_some_and(|x| x < c.paras)
                    || !n(e, "charPrIDRef").is_some_and(|x| x < c.chars)
                {
                    bad.push(format!("style {:?} refers to a missing shape", e.get("name")));
                }
                if !n(e, "nextStyleIDRef").is_some_and(|x| x < c.styles) {
                    bad.push(format!("style {:?} next style out of range", e.get("name")));
                }
            }
            _ => {}
        }
    }
    // section
    let mut para_ids = BTreeSet::new();
    let mut open_fields: Vec<String> = Vec::new();
    let paras: Vec<&Element> = s.elements().collect();
    match paras.first() {
        Some(p0) => {
            let r0 = p0.elements().find(|e| e.name == "hp:run");
            let has_sec = r0.is_some_and(|r| r.child("hp:secPr").is_some());
            let has_col = r0.is_some_and(|r| r.child("hp:ctrl").is_some_and(|c| c.child("hp:colPr").is_some()));
            if !has_sec || !has_col {
                bad.push("the first run of the first paragraph must hold hp:secPr and hp:ctrl/hp:colPr".to_string());
            }
        }
        None => bad.push("section without paragraphs".to_string()),
    }
    for e in s.descendants() {
        match e.name.as_str() {
            "hp:p" => {
                if !para_ids.insert(e.get("id").unwrap_or("").to_string()) {
                    bad.push(format!("paragraph id {:?} repeated", e.get("id")));
                }
                if !n(e, "paraPrIDRef").is_some_and(|x| x < c.paras)
                    || !n(e, "styleIDRef").is_some_and(|x| x < c.styles)
                {
                    bad.push(format!("paragraph {:?} refers to a missing shape or style", e.get("id")));
                }
                if !e.elements().any(|r| r.name == "hp:run") {
                    bad.push(format!("paragraph {:?} without a run", e.get("id")));
                }
            }
            "hp:run" if !n(e, "charPrIDRef").is_some_and(|x| x < c.chars) => {
                bad.push("run charPrIDRef out of range".to_string())
            }
            "hp:fieldBegin" => open_fields.push(e.get("id").unwrap_or("").to_string()),
            "hp:fieldEnd" => {
                let id = e.get("beginIDRef").unwrap_or("").to_string();
                if open_fields.pop() != Some(id) {
                    bad.push("hp:fieldEnd does not close the last field".to_string());
                }
            }
            "hp:tbl" => table(e, &c, bad),
            "hc:img" => {
                if !e.get("binaryItemIDRef").is_some_and(|id| pictures.contains(id)) {
                    bad.push(format!("picture {:?} is not a picture in the manifest", e.get("binaryItemIDRef")));
                }
            }
            "hp:secPr" if !std_secpr_ok(e) => bad.push("hp:secPr page size or margins missing".to_string()),
            _ => {}
        }
    }
    if !open_fields.is_empty() {
        bad.push("a field is never closed".to_string());
    }
}

fn std_secpr_ok(e: &Element) -> bool {
    e.child("hp:pagePr")
        .is_some_and(|p| n(p, "width").is_some() && n(p, "height").is_some() && p.child("hp:margin").is_some())
}

fn table(t: &Element, c: &Counts, bad: &mut Vec<String>) {
    let width = n(t.child("hp:sz").unwrap_or(t), "width");
    let rows: Vec<&Element> = t.elements().filter(|e| e.name == "hp:tr").collect();
    if n(t, "rowCnt") != Some(rows.len() as u64) {
        bad.push("table rowCnt does not match its rows".to_string());
    }
    let nc = n(t, "colCnt").unwrap_or(0) as usize;
    let nr = rows.len();
    if nc == 0 || nr * nc > 1 << 24 {
        bad.push(format!("table of {nr} x {nc}"));
        return;
    }
    // every place of the grid covered by exactly one cell; every row's cells
    // (those reaching down into it included) as wide as the table
    let mut taken = alloc::vec![alloc::vec![false; nc]; nr];
    let mut row_width = alloc::vec![0u64; nr];
    for (r, tr) in rows.iter().enumerate() {
        for tc in tr.elements().filter(|e| e.name == "hp:tc") {
            if !n(tc, "borderFillIDRef").is_some_and(|x| x >= 1 && x <= c.fills) {
                bad.push("cell borderFillIDRef out of range".to_string());
            }
            let addr = tc.child("hp:cellAddr");
            let (ar, ac) = (addr.and_then(|a| n(a, "rowAddr")), addr.and_then(|a| n(a, "colAddr")));
            if ar != Some(r as u64) {
                bad.push(format!("cell in row {r} has rowAddr {ar:?}"));
                continue;
            }
            let span = tc.child("hp:cellSpan");
            let sr = span.and_then(|s| n(s, "rowSpan")).unwrap_or(1) as usize;
            let sc = span.and_then(|s| n(s, "colSpan")).unwrap_or(1) as usize;
            let col = ac.unwrap_or(u64::MAX) as usize;
            if sr == 0 || sc == 0 || col >= nc || r + sr > nr || col + sc > nc {
                bad.push(format!("cell {r},{col} spans {sr} x {sc} out of the table"));
                continue;
            }
            let w = tc.child("hp:cellSz").and_then(|s| n(s, "width")).unwrap_or(0);
            for (i, row) in taken[r..r + sr].iter_mut().enumerate() {
                row_width[r + i] += w;
                for x in &mut row[col..col + sc] {
                    if *x {
                        bad.push(format!("cell {r},{col} overlaps another cell"));
                    }
                    *x = true;
                }
            }
        }
    }
    if taken.iter().any(|row| row.iter().any(|x| !x)) {
        bad.push("table colCnt does not match a row (a place no cell covers)".to_string());
    }
    for (r, sum) in row_width.iter().enumerate() {
        if Some(*sum) != width {
            bad.push(format!("cell widths of row {r} sum to {sum}, table width {width:?}"));
        }
    }
}
