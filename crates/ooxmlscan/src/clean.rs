//! A copy that is safe to send: hidden content removed ([`clean`]) or chosen
//! text rewritten in place ([`mask`]).
//!
//! Edits are byte-span replacements on the parts' text, so everything the
//! cleaner does not touch stays exactly as it was (namespaces, extensions,
//! formatting). Parts that nothing refers to any more after an edit are dropped,
//! with their relationships and content-type entries.

use crate::common::is_sml;
use crate::media;
use crate::package::{self, Package, is_rel_ns};
use crate::report::{Action, Handle, Place, Report, quote_sheet};
use crate::sink::fmt_n;
use crate::xml::{self, Edits, Element, Event, Reader, escape_attr, escape_text};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

/// What to remove. Each field matches an [`Action`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub remove_comments: bool,
    pub clear_properties: bool,
    pub drop_pivot_records: bool,
    pub remove_hidden_sheets: bool,
    pub clear_hidden_cells: bool,
    pub strip_image_metadata: bool,
    pub remove_thumbnail: bool,
    pub remove_printer_settings: bool,
    pub remove_external_cache: bool,
    pub remove_revisions: bool,
    pub remove_custom_xml: bool,
    pub remove_unused_strings: bool,
    pub remove_orphan_parts: bool,
    pub remove_hidden_names: bool,
}

impl Options {
    /// Everything.
    pub fn all() -> Options {
        Options {
            remove_comments: true,
            clear_properties: true,
            drop_pivot_records: true,
            remove_hidden_sheets: true,
            clear_hidden_cells: true,
            strip_image_metadata: true,
            remove_thumbnail: true,
            remove_printer_settings: true,
            remove_external_cache: true,
            remove_revisions: true,
            remove_custom_xml: true,
            remove_unused_strings: true,
            remove_orphan_parts: true,
            remove_hidden_names: true,
        }
    }

    /// Nothing.
    pub fn none() -> Options {
        Options {
            remove_comments: false,
            clear_properties: false,
            drop_pivot_records: false,
            remove_hidden_sheets: false,
            clear_hidden_cells: false,
            strip_image_metadata: false,
            remove_thumbnail: false,
            remove_printer_settings: false,
            remove_external_cache: false,
            remove_revisions: false,
            remove_custom_xml: false,
            remove_unused_strings: false,
            remove_orphan_parts: false,
            remove_hidden_names: false,
        }
    }

    /// Whether this option set removes what `action` names.
    pub fn covers(&self, action: Action) -> bool {
        match action {
            Action::RemoveComments => self.remove_comments,
            Action::ClearProperties => self.clear_properties,
            Action::DropPivotRecords => self.drop_pivot_records,
            Action::RemoveHiddenSheets => self.remove_hidden_sheets,
            Action::ClearHiddenCells => self.clear_hidden_cells,
            Action::StripImageMetadata => self.strip_image_metadata,
            Action::RemoveThumbnail => self.remove_thumbnail,
            Action::RemovePrinterSettings => self.remove_printer_settings,
            Action::RemoveExternalCache => self.remove_external_cache,
            Action::RemoveRevisions => self.remove_revisions,
            Action::RemoveCustomXml => self.remove_custom_xml,
            Action::RemoveUnusedStrings => self.remove_unused_strings,
            Action::RemoveOrphanParts => self.remove_orphan_parts,
            Action::RemoveHiddenNames => self.remove_hidden_names,
            Action::MaskOnly | Action::ReportOnly => false,
        }
    }

    /// Set the option for an action id (`remove-comments` ...). False for unknown ids.
    pub fn set(&mut self, id: &str, on: bool) -> bool {
        let f = match id {
            "remove-comments" => &mut self.remove_comments,
            "clear-properties" => &mut self.clear_properties,
            "drop-pivot-records" => &mut self.drop_pivot_records,
            "remove-hidden-sheets" => &mut self.remove_hidden_sheets,
            "clear-hidden-cells" => &mut self.clear_hidden_cells,
            "strip-image-metadata" => &mut self.strip_image_metadata,
            "remove-thumbnail" => &mut self.remove_thumbnail,
            "remove-printer-settings" => &mut self.remove_printer_settings,
            "remove-external-cache" => &mut self.remove_external_cache,
            "remove-revisions" => &mut self.remove_revisions,
            "remove-custom-xml" => &mut self.remove_custom_xml,
            "remove-unused-strings" => &mut self.remove_unused_strings,
            "remove-orphan-parts" => &mut self.remove_orphan_parts,
            "remove-hidden-names" => &mut self.remove_hidden_names,
            _ => return false,
        };
        *f = on;
        true
    }
}

/// The cleaned package and what was done.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub package: Package,
    /// One plain Korean line per thing done.
    pub done: Vec<String>,
    /// Things the person should know (kept because removing would break the file ...).
    pub warnings: Vec<String>,
    /// Hidden sheets kept because formulas use them.
    pub kept_sheets: Vec<String>,
}

struct Work<'a> {
    src: &'a Package,
    texts: BTreeMap<String, (Rc<str>, bool)>,
    edits: BTreeMap<String, Edits>,
    removed: BTreeSet<String>,
    bytes: BTreeMap<String, Vec<u8>>,
    done: Vec<String>,
    warnings: Vec<String>,
    removed_rels: BTreeSet<(String, String)>,
}

impl<'a> Work<'a> {
    fn new(src: &'a Package) -> Self {
        Work {
            src,
            texts: BTreeMap::new(),
            edits: BTreeMap::new(),
            removed: BTreeSet::new(),
            bytes: BTreeMap::new(),
            done: Vec::new(),
            warnings: Vec::new(),
            removed_rels: BTreeSet::new(),
        }
    }

    fn text(&mut self, part: &str) -> Option<Rc<str>> {
        if let Some((t, _)) = self.texts.get(part) {
            return Some(t.clone());
        }
        let b = self.src.get(part)?;
        let (t, converted) = xml::decode_part(b).ok()?;
        let t: Rc<str> = Rc::from(t.as_ref());
        self.texts.insert(part.into(), (t.clone(), converted));
        Some(t)
    }

    fn dom(&mut self, part: &str) -> Option<(Rc<str>, Element)> {
        let t = self.text(part)?;
        let e = xml::parse(&t).ok()?;
        Some((t, e))
    }

    fn edit(&mut self, part: &str) -> &mut Edits {
        let _ = self.text(part);
        self.edits.entry(part.into()).or_default()
    }

    fn remove_part(&mut self, part: &str) {
        if self.src.contains(part) {
            self.removed.insert(part.into());
        }
    }

    fn remove_rel(&mut self, source: &str, id: &str) {
        let rp = package::rels_name(source);
        if !self.removed_rels.insert((rp.clone(), id.into())) {
            return;
        }
        let Some((_, root)) = self.dom(&rp) else { return };
        if let Some(e) = root.elements().find(|e| e.attr("Id") == Some(id)) {
            let (s, t) = (e.start, e.end);
            self.edit(&rp).delete(s, t);
        }
    }

    fn remove_rels_of_kind(&mut self, source: &str, kind: &str) -> Vec<String> {
        let mut targets = Vec::new();
        for r in self.src.rels(source) {
            if r.kind() == kind {
                self.remove_rel(source, &r.id);
                if !r.external {
                    targets.push(r.target.clone());
                }
            }
        }
        targets
    }

    /// Delete attribute `local` (any namespace when `ns` is None) of the element at `start`.
    fn delete_attr(&mut self, part: &str, e: &Element, ns: Option<&str>, local: &str) {
        if let Some(a) = e.attrs.iter().find(|a| a.local == local && ns.is_none_or(|n| a.ns == n)) {
            // Remove the attribute and the whitespace before it.
            let text = self.text(part).unwrap_or_else(|| Rc::from(""));
            let mut s = a.start;
            while s > 0 && matches!(text.as_bytes()[s - 1], b' ' | b'\t' | b'\r' | b'\n') {
                s -= 1;
            }
            let end = a.end;
            self.edit(part).delete(s, end);
        }
    }

    /// Set (replace or add) an unprefixed attribute on an element.
    fn set_attr(&mut self, part: &str, e: &Element, local: &str, value: &str) {
        if let Some(a) = e.find_attr(local) {
            let (s, t) = (a.value_start, a.value_end);
            self.edit(part).replace(s, t, escape_attr(value).into_owned());
        } else {
            let text = self.text(part).unwrap_or_else(|| Rc::from(""));
            // Insert before the closing `>` or `/>` of the start tag.
            let mut at = e.tag_end - 1;
            if at > 0 && text.as_bytes()[at - 1] == b'/' {
                at -= 1;
            }
            self.edit(part).insert(at, format!(" {local}=\"{}\"", escape_attr(value)));
        }
    }

    fn finish(self, original_orphans: &BTreeSet<String>) -> Package {
        let mut out = Package::new();
        for (name, data) in self.src.iter() {
            if self.removed.contains(name) {
                continue;
            }
            if let Some(b) = self.bytes.get(name) {
                out.insert(name, b.clone());
                continue;
            }
            match self.edits.get(name) {
                Some(edits) if !edits.is_empty() => {
                    let Some((text, converted)) = self.texts.get(name).cloned() else { continue };
                    let mut new = edits.clone().apply(&text);
                    if converted {
                        new = fix_decl_encoding(&new);
                    }
                    out.insert(name, new.into_bytes());
                }
                _ => out.insert(name, data.to_vec()),
            }
        }
        gc(&mut out, original_orphans);
        out
    }
}

fn fix_decl_encoding(s: &str) -> String {
    if !s.starts_with("<?xml") {
        return s.into();
    }
    let Some(end) = s.find("?>") else { return s.into() };
    let decl = &s[..end];
    let lower = decl.to_ascii_lowercase();
    let Some(i) = lower.find("encoding") else { return s.into() };
    let rest = &decl[i..];
    let Some(q1) = rest.find(['"', '\'']) else { return s.into() };
    let quote = rest.as_bytes()[q1] as char;
    let Some(q2) = rest[q1 + 1..].find(quote) else { return s.into() };
    let a = i + q1 + 1;
    let b = a + q2;
    format!("{}UTF-8{}", &s[..a], &s[b..])
}

/// Drop parts that nothing refers to any more (but not those that were already
/// orphans: removing them is an option of its own), their relationship parts,
/// and content-type overrides for parts that are gone.
fn gc(pkg: &mut Package, original_orphans: &BTreeSet<String>) {
    for _ in 0..8 {
        let reachable = pkg.reachable();
        let gone: Vec<String> = pkg
            .names()
            .filter(|n| {
                let l = n.to_ascii_lowercase();
                l != "[content_types].xml"
                    && !l.ends_with(".rels")
                    && !reachable.contains(*n)
                    && !original_orphans.contains(*n)
                    && !l.starts_with("_xmlsignatures/")
            })
            .map(String::from)
            .collect();
        // Relationship parts whose source is gone.
        let stale_rels: Vec<String> = pkg
            .names()
            .filter(|n| n.ends_with(".rels") && *n != "_rels/.rels")
            .filter(|n| {
                let src = rels_source(n);
                !src.is_empty() && !pkg.contains(&src)
            })
            .map(String::from)
            .collect();
        if gone.is_empty() && stale_rels.is_empty() {
            break;
        }
        for g in gone {
            pkg.remove(&g);
            let rp = package::rels_name(&g);
            pkg.remove(&rp);
        }
        for r in stale_rels {
            pkg.remove(&r);
        }
    }
    // Content types: drop overrides of missing parts.
    let Some(bytes) = pkg.get("[Content_Types].xml") else { return };
    let Ok((text, _)) = xml::decode_part(bytes) else { return };
    let text = text.into_owned();
    let Ok(root) = xml::parse(&text) else { return };
    let mut edits = Edits::new();
    for o in root.elements().filter(|e| e.local == "Override") {
        if let Some(p) = o.attr("PartName") {
            if !pkg.contains(p) {
                edits.delete(o.start, o.end);
            }
        }
    }
    if !edits.is_empty() {
        let new = edits.apply(&text);
        pkg.insert("[Content_Types].xml", new.into_bytes());
    }
}

/// The source part of a relationship part (`xl/_rels/workbook.xml.rels` → `xl/workbook.xml`).
fn rels_source(rels: &str) -> String {
    let Some(i) = rels.find("_rels/") else { return String::new() };
    let dir = &rels[..i];
    let file = rels[i + 6..].strip_suffix(".rels").unwrap_or("");
    format!("{dir}{file}")
}

fn orphans_of(pkg: &Package) -> BTreeSet<String> {
    if pkg.rels("").is_empty() {
        return BTreeSet::new();
    }
    let reachable = pkg.reachable();
    pkg.names()
        .filter(|n| {
            let l = n.to_ascii_lowercase();
            l != "[content_types].xml" && !l.ends_with(".rels") && !reachable.contains(*n)
        })
        .map(String::from)
        .collect()
}

/// Hidden sheets and how many formulas (cells, names, charts) refer to each by name.
pub fn hidden_sheet_references(pkg: &Package, report: &Report) -> Vec<(String, u64)> {
    let hidden: Vec<String> = report.sheets.iter().filter(|s| s.state != "visible").map(|s| s.name.clone()).collect();
    if hidden.is_empty() {
        return Vec::new();
    }
    let mut counts: Vec<u64> = alloc::vec![0; hidden.len()];
    let needles: Vec<(String, String)> =
        hidden.iter().map(|n| (format!("{n}!"), format!("{}!", quote_sheet(n)))).collect();
    let mut check = |f: &str| {
        for (i, (a, b)) in needles.iter().enumerate() {
            if f.contains(a.as_str()) || f.contains(b.as_str()) {
                counts[i] += 1;
            }
        }
    };
    let hidden_parts: BTreeSet<&str> =
        report.sheets.iter().filter(|s| s.state != "visible").map(|s| s.part.as_str()).collect();
    for s in report.sheets.iter().filter(|s| s.worksheet && !hidden_parts.contains(s.part.as_str())) {
        let Some(Ok(text)) = pkg.xml_text(&s.part) else { continue };
        let mut r = Reader::new(&text);
        let mut in_f = false;
        while let Ok(Some(ev)) = r.next() {
            match ev {
                Event::Start(t) if t.local == "f" && is_sml(&t.ns) => in_f = true,
                Event::End(e) if e.local == "f" => in_f = false,
                Event::Text(t) if in_f => check(&t.decode()),
                _ => {}
            }
        }
    }
    // Defined names other than the built-in print settings, and charts.
    if let Some(main) = pkg.main_part() {
        if let Some(Ok(text)) = pkg.xml_text(&main) {
            if let Ok(root) = xml::parse(&text) {
                if let Some(names) = root.child("definedNames") {
                    for n in names.children_named("definedName") {
                        let nm = n.attr("name").unwrap_or("");
                        if !nm.starts_with("_xlnm.") {
                            check(&n.text());
                        }
                    }
                }
            }
        }
    }
    let charts: Vec<String> = pkg
        .names()
        .filter(|n| n.to_ascii_lowercase().contains("/charts/chart") && n.ends_with(".xml"))
        .map(String::from)
        .collect();
    for c in charts {
        if let Some(Ok(text)) = pkg.xml_text(&c) {
            if let Ok(root) = xml::parse(&text) {
                for f in root.descendants().filter(|e| e.local == "f") {
                    check(&f.text());
                }
            }
        }
    }
    hidden.into_iter().zip(counts).filter(|(_, c)| *c > 0).collect()
}

/// Write a copy without what `opts` selects. `report` must be the scan of `pkg`.
pub fn clean(pkg: &Package, report: &Report, opts: &Options) -> Outcome {
    let orphans = orphans_of(pkg);
    let mut w = Work::new(pkg);
    let main = pkg.main_part();
    let mut kept_sheets = Vec::new();
    let mut removed_sheets: Vec<String> = Vec::new();

    if opts.remove_hidden_sheets {
        if let Some(main) = main.as_deref() {
            let refs = hidden_sheet_references(pkg, report);
            remove_hidden_sheets(&mut w, report, main, &refs, &mut removed_sheets, &mut kept_sheets);
        }
    }
    if opts.remove_comments {
        remove_comments(&mut w, report, main.as_deref());
    }
    if opts.clear_properties {
        clear_properties(&mut w, main.as_deref());
    }
    if opts.drop_pivot_records || !removed_sheets.is_empty() {
        drop_pivot_records(&mut w, opts.drop_pivot_records, &removed_sheets);
    }
    let cleared = if opts.clear_hidden_cells { clear_hidden_cells(&mut w, report) } else { BTreeSet::new() };
    if !removed_sheets.is_empty() || !cleared.is_empty() {
        let removed_ix: BTreeSet<u32> = report
            .sheets
            .iter()
            .enumerate()
            .filter(|(_, s)| removed_sheets.contains(&s.name))
            .map(|(i, _)| i as u32)
            .collect();
        let gone = |i: usize| {
            cleared.contains(&i)
                || matches!(&report.texts[i].at, crate::report::Where::Cell { sheet, .. } if removed_ix.contains(sheet))
        };
        blank_freed_strings(&mut w, report, &gone);
    }
    if opts.strip_image_metadata {
        let mut n = 0;
        for f in report.findings_in(Place::ImageMetadata) {
            if let Some(b) = pkg.get(&f.part).and_then(media::strip) {
                w.bytes.insert(f.part.clone(), b);
                n += 1;
            }
        }
        if n > 0 {
            w.done.push(format!("그림 {n}개에서 촬영 위치·기기·작성자 정보를 지웠습니다 (방향 정보는 남김)."));
        }
    }
    if opts.remove_thumbnail {
        let t = w.remove_rels_of_kind("", "thumbnail");
        if !t.is_empty() {
            w.done.push("미리 보기 그림을 지웠습니다.".into());
        }
    }
    if opts.remove_printer_settings {
        remove_printer_settings(&mut w, report);
    }
    if opts.remove_external_cache {
        remove_external_cache(&mut w, report);
    }
    if opts.remove_revisions {
        if let Some(main) = main.as_deref() {
            let a = w.remove_rels_of_kind(main, "revisionHeaders");
            let b = w.remove_rels_of_kind(main, "usernames");
            if !a.is_empty() || !b.is_empty() {
                w.done.push("변경 내용 기록과 공동 작업자 이름을 지웠습니다.".into());
            }
        }
    }
    if opts.remove_custom_xml {
        let mut n = 0;
        for src in [main.clone().unwrap_or_default(), String::new()] {
            n += w.remove_rels_of_kind(&src, "customXml").len();
        }
        for f in report.findings_in(Place::CustomXml) {
            if orphans.contains(&f.part) {
                w.remove_part(&f.part);
                n += 1;
            }
        }
        if n > 0 {
            w.done.push(format!("사용자 지정 XML {n}개를 지웠습니다."));
        }
    }
    if opts.remove_unused_strings {
        let mut n = 0;
        for t in report.texts.iter().filter(|t| t.place == Place::UnusedStrings) {
            if let Handle::Inner { part, start, end, tag } = &t.handle {
                let part = report.parts[*part as usize].clone();
                w.edit(&part).replace(*start as usize, *end as usize, format!("<{tag}></{tag}>"));
                n += 1;
            }
        }
        if n > 0 {
            w.done.push(format!("어느 칸에도 안 쓰인 글자 {}개를 비웠습니다.", fmt_n(n)));
        }
    }
    if opts.remove_orphan_parts {
        let mut n = 0;
        for o in &orphans {
            w.remove_part(o);
            w.remove_part(&package::rels_name(o));
            n += 1;
        }
        if n > 0 {
            w.done.push(format!("어디에서도 쓰지 않는 조각 {n}개를 지웠습니다."));
        }
    }
    if opts.remove_hidden_names {
        if let Some(main) = main.as_deref() {
            remove_hidden_names(&mut w, main);
        }
    }
    // Any change invalidates a digital signature; a broken one only alarms the receiver.
    let changed = !w.removed.is_empty() || w.edits.values().any(|e| !e.is_empty()) || !w.bytes.is_empty();
    if changed && pkg.names().any(|n| n.to_ascii_lowercase().starts_with("_xmlsignatures/")) {
        w.remove_rels_of_kind("", "origin");
        let sigs: Vec<String> =
            pkg.names().filter(|n| n.to_ascii_lowercase().starts_with("_xmlsignatures/")).map(String::from).collect();
        for s in sigs {
            w.remove_part(&s);
        }
        w.done.push("내용을 고쳐서 디지털 서명은 지웠습니다 (그대로 두면 '서명이 잘못됨'으로 보입니다).".into());
    }
    let done = core::mem::take(&mut w.done);
    let warnings = core::mem::take(&mut w.warnings);
    let package = w.finish(&orphans);
    Outcome { package, done, warnings, kept_sheets }
}

fn remove_hidden_sheets(
    w: &mut Work<'_>,
    report: &Report,
    main: &str,
    refs: &[(String, u64)],
    removed: &mut Vec<String>,
    kept: &mut Vec<String>,
) {
    let Some((_, wb)) = w.dom(main) else { return };
    let Some(sheets) = wb.child("sheets") else { return };
    let list: Vec<&Element> = sheets.children_named("sheet").collect();
    let mut removed_idx: Vec<usize> = Vec::new();
    for (i, s) in list.iter().enumerate() {
        let state = s.attr("state").unwrap_or("visible");
        if state == "visible" {
            continue;
        }
        let name = String::from(s.attr("name").unwrap_or(""));
        if let Some((_, n)) = refs.iter().find(|(r, _)| *r == name) {
            w.warnings.push(format!(
                "숨긴 시트 '{name}'은(는) 수식 {}개가 쓰고 있어 지우지 않았습니다. 지우면 그 수식이 #REF! 오류가 됩니다. 이 시트의 개인정보는 '가리기'로 처리하세요.",
                fmt_n(*n)
            ));
            kept.push(name);
            continue;
        }
        let Some(id) = s.attrs.iter().find(|a| a.local == "id" && is_rel_ns(&a.ns)).map(|a| a.value.clone()) else {
            continue;
        };
        let (st, en) = (s.start, s.end);
        w.edit(main).delete(st, en);
        w.remove_rel(main, &id);
        removed_idx.push(i);
        removed.push(name);
    }
    if removed_idx.is_empty() {
        return;
    }
    if removed_idx.len() == list.len() {
        // Never leave a workbook without sheets; undo.
        w.edits.remove(main);
        w.edits.remove(&package::rels_name(main));
        w.removed_rels.clear();
        removed.clear();
        w.warnings.push("모든 시트가 숨겨져 있어 시트를 지우지 않았습니다.".into());
        return;
    }
    let new_index = |old: usize| -> Option<usize> {
        if removed_idx.contains(&old) { None } else { Some(old - removed_idx.iter().filter(|&&r| r < old).count()) }
    };
    // Defined names scoped to sheets.
    if let Some(names) = wb.child("definedNames") {
        let all: Vec<&Element> = names.children_named("definedName").collect();
        let mut kept_names = 0;
        for n in &all {
            let Some(id) = n.attr("localSheetId").and_then(|v| v.parse::<usize>().ok()) else {
                kept_names += 1;
                continue;
            };
            match new_index(id) {
                None => {
                    let (s, e) = (n.start, n.end);
                    w.edit(main).delete(s, e);
                }
                Some(ni) if ni != id => {
                    w.set_attr(main, n, "localSheetId", &format!("{ni}"));
                    kept_names += 1;
                }
                Some(_) => kept_names += 1,
            }
        }
        if kept_names == 0 {
            let (s, e) = (names.start, names.end);
            w.edit(main).delete(s, e);
        }
    }
    // Active and first visible tab.
    let first_visible = list
        .iter()
        .enumerate()
        .find(|(i, s)| !removed_idx.contains(i) && s.attr("state").unwrap_or("visible") == "visible")
        .and_then(|(i, _)| new_index(i))
        .unwrap_or(0);
    if let Some(views) = wb.child("bookViews") {
        for v in views.children_named("workbookView") {
            for k in ["activeTab", "firstSheet"] {
                if let Some(old) = v.attr(k).and_then(|x| x.parse::<usize>().ok()) {
                    let ni = new_index(old).unwrap_or(first_visible);
                    if ni != old {
                        w.set_attr(main, v, k, &format!("{ni}"));
                    }
                }
            }
        }
    }
    // The calculation chain names sheets by id; Excel rebuilds it.
    w.remove_rels_of_kind(main, "calcChain");
    // Sheet titles in app.xml would no longer match.
    drop_titles_of_parts(w);
    let _ = report;
    w.done.push(format!("숨긴 시트 {}개를 지웠습니다: {}.", removed.len(), removed.join(", ")));
}

fn drop_titles_of_parts(w: &mut Work<'_>) {
    let Some(app) = w.src.rel_of_kind("", "extended-properties").map(|r| r.target) else { return };
    let Some((_, root)) = w.dom(&app) else { return };
    for e in root.elements().filter(|e| e.local == "TitlesOfParts" || e.local == "HeadingPairs") {
        let (s, t) = (e.start, e.end);
        w.edit(&app).delete(s, t);
    }
}

fn remove_comments(w: &mut Work<'_>, report: &Report, main: Option<&str>) {
    let mut n = 0u64;
    for s in report.sheets.iter().filter(|s| !s.part.is_empty()) {
        let rels = w.src.rels(&s.part);
        let has = rels.iter().any(|r| r.kind() == "comments" || r.kind() == "threadedComment");
        if !has {
            continue;
        }
        for r in rels.iter().filter(|r| r.kind() == "comments" || r.kind() == "threadedComment") {
            w.remove_rel(&s.part, &r.id);
            n += 1;
        }
        // The legacy VML drawing that draws the note boxes.
        let Some((_, sheet)) = w.dom(&s.part) else { continue };
        for ld in sheet.elements().filter(|e| e.local == "legacyDrawing") {
            let Some(id) = ld.attrs.iter().find(|a| a.local == "id" && is_rel_ns(&a.ns)).map(|a| a.value.clone())
            else {
                continue;
            };
            let Some(vml) = rels.iter().find(|r| r.id == id) else { continue };
            let vml_text = w.src.get(&vml.target).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
            if only_notes(&vml_text) {
                let (st, en) = (ld.start, ld.end);
                w.edit(&s.part).delete(st, en);
                w.remove_rel(&s.part, &id);
            } else {
                let (new, k) = remove_note_shapes(&vml_text);
                if k > 0 {
                    w.bytes.insert(vml.target.clone(), new.into_bytes());
                }
            }
        }
    }
    if let Some(main) = main {
        if !w.remove_rels_of_kind(main, "person").is_empty() {
            w.done.push("대화형 메모 작성자 목록을 지웠습니다.".into());
        }
    }
    if n > 0 {
        w.done.push(format!("메모 {}개 묶음을 지웠습니다 (작성자 이름 포함).", fmt_n(n)));
    }
}

/// VML whose only objects are comment boxes.
fn only_notes(vml: &str) -> bool {
    let objects = vml.matches("ObjectType=").count();
    let notes = vml.matches("ObjectType=\"Note\"").count() + vml.matches("ObjectType='Note'").count();
    objects == notes
}

fn remove_note_shapes(vml: &str) -> (String, usize) {
    let mut out = String::with_capacity(vml.len());
    let mut rest = vml;
    let mut n = 0;
    while let Some(i) = rest.find("<v:shape ") {
        let Some(j) = rest[i..].find("</v:shape>") else { break };
        let shape = &rest[i..i + j + 10];
        out.push_str(&rest[..i]);
        if shape.contains("ObjectType=\"Note\"") {
            n += 1;
        } else {
            out.push_str(shape);
        }
        rest = &rest[i + j + 10..];
    }
    out.push_str(rest);
    (out, n)
}

const CORE_CLEAR: &[&str] = &[
    "creator",
    "lastModifiedBy",
    "title",
    "subject",
    "description",
    "keywords",
    "category",
    "contentStatus",
    "identifier",
    "version",
    "lastPrinted",
];
const APP_CLEAR: &[&str] = &["Company", "Manager", "HyperlinkBase", "TitlesOfParts", "HeadingPairs"];

fn clear_properties(w: &mut Work<'_>, main: Option<&str>) {
    let mut n = 0;
    if let Some(core) = w.src.rel_of_kind("", "core-properties").map(|r| r.target) {
        if let Some((_, root)) = w.dom(&core) {
            for e in root.elements().filter(|e| CORE_CLEAR.contains(&e.local.as_str())) {
                let (s, t) = (e.start, e.end);
                w.edit(&core).delete(s, t);
                n += 1;
            }
        }
    }
    if let Some(app) = w.src.rel_of_kind("", "extended-properties").map(|r| r.target) {
        if let Some((_, root)) = w.dom(&app) {
            for e in root.elements() {
                let template_named = e.local == "Template"
                    && !e.text().trim().eq_ignore_ascii_case("Normal.dotm")
                    && !e.text().trim().is_empty();
                if APP_CLEAR.contains(&e.local.as_str()) || template_named {
                    let (s, t) = (e.start, e.end);
                    w.edit(&app).delete(s, t);
                    n += 1;
                }
            }
        }
    }
    if !w.remove_rels_of_kind("", "custom-properties").is_empty() {
        n += 1;
    }
    if let Some(main) = main {
        if let Some((_, wb)) = w.dom(main) {
            if let Some(fs) = wb.child("fileSharing") {
                if fs.attr("userName").is_some() {
                    w.delete_attr(main, fs, None, "userName");
                    n += 1;
                }
            }
        }
    }
    if n > 0 {
        w.done.push("문서 속성의 작성자·마지막 수정한 사람·회사·관리자·사용자 지정 속성을 지웠습니다.".into());
    }
}

fn drop_pivot_records(w: &mut Work<'_>, all: bool, removed_sheets: &[String]) {
    let defs: Vec<String> = w
        .src
        .names()
        .filter(|n| n.to_ascii_lowercase().contains("pivotcachedefinition") && n.ends_with(".xml"))
        .map(String::from)
        .collect();
    let displayed = crate::xlsx::displayed_pivot_fields(w.src);
    let mut n = 0;
    let mut detached = 0;
    for def in defs {
        let Some((_, root)) = w.dom(&def) else { continue };
        let src_sheet = root
            .child("cacheSource")
            .and_then(|c| c.child("worksheetSource"))
            .and_then(|s| s.attr("sheet"))
            .map(String::from);
        let forced = src_sheet.as_ref().is_some_and(|s| removed_sheets.contains(s));
        if !all && !forced {
            continue;
        }
        if forced {
            // Without its source a pivot table cannot be rebuilt: readers that
            // rebuild on load would show it empty. Keep what it showed as plain
            // cells and let the table, its cache and the records go.
            let tables = detach_pivot_cache(w, &def);
            detached += 1;
            w.warnings.push(format!(
                "지운 시트 '{}'을(를) 원본으로 쓰던 피벗 표{}는 보이던 값 그대로의 일반 칸으로 바꿨습니다 (원본이 없어 다시 계산할 수 없으므로).",
                src_sheet.unwrap_or_default(),
                if tables > 0 { format!(" {tables}개") } else { String::new() }
            ));
            continue;
        }
        let shown =
            displayed.iter().find(|(k, _)| k.eq_ignore_ascii_case(&def)).map(|(_, v)| v.clone()).unwrap_or_default();
        let has_records = root.attrs.iter().any(|a| a.local == "id" && is_rel_ns(&a.ns));
        let has_items = root.child("cacheFields").is_some_and(|c| {
            c.children_named("cacheField").enumerate().any(|(i, f)| {
                !shown.contains(&i) && f.child("sharedItems").is_some_and(|si| si.elements().next().is_some())
            })
        });
        if !has_records && !has_items && root.attr("refreshedBy").is_none() {
            continue;
        }
        if let Some((id, ns)) =
            root.attrs.iter().find(|a| a.local == "id" && is_rel_ns(&a.ns)).map(|a| (a.value.clone(), a.ns.clone()))
        {
            w.remove_rel(&def, &id);
            w.delete_attr(&def, &root, Some(&ns), "id");
        }
        w.delete_attr(&def, &root, None, "refreshedBy");
        w.set_attr(&def, &root, "saveData", "0");
        w.set_attr(&def, &root, "refreshOnLoad", "1");
        if let Some(fields) = root.child("cacheFields") {
            for (i, f) in fields.children_named("cacheField").enumerate() {
                if shown.contains(&i) {
                    continue;
                }
                if let Some(si) = f.child("sharedItems") {
                    if si.elements().next().is_some() {
                        let q = si.qualified("sharedItems");
                        let (s, e) = (si.start, si.end);
                        w.edit(&def).replace(s, e, format!("<{q}/>"));
                    }
                }
            }
        }
        n += 1;
    }
    if detached > 0 {
        w.done.push(format!("원본 시트를 지운 피벗 표의 원본 데이터 사본 {detached}개를 지웠습니다."));
    }
    if n > 0 {
        w.done.push(format!(
            "피벗 표 {n}개가 갖고 있던 원본 데이터 사본을 지웠습니다. 피벗 표는 보이던 그대로이고, 파일을 열 때 원본에서 다시 계산합니다."
        ));
    }
}

/// Remove the pivot tables that use the cache `def`, and the workbook's
/// reference to the cache; garbage collection then drops the cache, its
/// records and the tables' parts. The cells the tables showed stay. Returns
/// the number of tables.
fn detach_pivot_cache(w: &mut Work<'_>, def: &str) -> usize {
    let is_table = |n: &str| {
        let l = n.to_ascii_lowercase();
        l.contains("pivottable") && l.ends_with(".xml") && !l.contains("/_rels/")
    };
    let tables: Vec<String> = w
        .src
        .names()
        .filter(|n| is_table(n))
        .filter(|t| w.src.rel_of_kind(t, "pivotCacheDefinition").is_some_and(|r| r.target.eq_ignore_ascii_case(def)))
        .map(String::from)
        .collect();
    let holders: Vec<String> =
        w.src.names().filter(|n| !n.contains("/_rels/") && n.ends_with(".xml")).map(String::from).collect();
    let mut n = 0;
    for h in &holders {
        for r in w.src.rels(h) {
            if !r.external && r.kind() == "pivotTable" && tables.iter().any(|t| t.eq_ignore_ascii_case(&r.target)) {
                w.remove_rel(h, &r.id);
                n += 1;
            }
        }
    }
    let Some(wb) = w.src.main_part() else { return n };
    let Some((_, root)) = w.dom(&wb) else { return n };
    let Some(pcs) = root.child("pivotCaches") else { return n };
    let mut all = 0;
    let mut gone = Vec::new();
    for pc in pcs.children_named("pivotCache") {
        all += 1;
        let Some(id) = pc.attrs.iter().find(|a| a.local == "id" && is_rel_ns(&a.ns)).map(|a| a.value.clone()) else {
            continue;
        };
        if w.src.rel_by_id(&wb, &id).is_some_and(|r| r.target.eq_ignore_ascii_case(def)) {
            gone.push((pc.start, pc.end, id));
        }
    }
    if !gone.is_empty() && gone.len() == all {
        // An empty <pivotCaches> is not allowed.
        w.edit(&wb).delete(pcs.start, pcs.end);
    } else {
        for (s, e, _) in &gone {
            w.edit(&wb).delete(*s, *e);
        }
    }
    for (_, _, id) in gone {
        w.remove_rel(&wb, &id);
    }
    n
}

const CLEARABLE: &[Place] = &[
    Place::HiddenRows,
    Place::HiddenColumns,
    Place::FilteredRows,
    Place::CollapsedGroup,
    Place::InvisibleFormat,
    Place::FadedText,
    Place::TinyText,
    Place::MergedAway,
];

fn clear_hidden_cells(w: &mut Work<'_>, report: &Report) -> BTreeSet<usize> {
    let mut cleared = BTreeSet::new();
    let mut n = 0u64;
    let mut skipped = 0u64;
    let mut formulas = 0u64;
    for (ti, t) in report.texts.iter().enumerate().filter(|(_, t)| CLEARABLE.contains(&t.place)) {
        let Handle::Cell { part, cell_start, cell_end, formula, prefix, .. } = &t.handle else { continue };
        let part = report.parts[*part as usize].clone();
        let Some(text) = w.text(&part) else { continue };
        let Some(cell) = text.get(*cell_start as usize..*cell_end as usize) else { continue };
        if *formula && (cell.contains("t=\"shared\"") && cell.contains(" ref=") || cell.contains("t=\"array\"")) {
            // The master cell of a shared or array formula: other cells depend on it.
            skipped += 1;
            continue;
        }
        let Some(empty) = empty_cell(cell, prefix) else { continue };
        w.edit(&part).replace(*cell_start as usize, *cell_end as usize, empty);
        cleared.insert(ti);
        n += 1;
        if *formula {
            formulas += 1;
        }
    }
    if n > 0 {
        w.done.push(format!("숨긴 행·열·안 보이게 꾸민 칸의 값 {}개를 비웠습니다.", fmt_n(n)));
        w.warnings.push(
            "숨긴 칸을 비우면 그 칸을 쓰는 수식의 결과가 바뀔 수 있습니다. 보이는 숫자가 그대로인지 확인하세요.".into(),
        );
    }
    if formulas > 0 {
        w.warnings.push(format!("비운 칸 중 {}개는 수식이었습니다.", fmt_n(formulas)));
    }
    if skipped > 0 {
        w.warnings.push(format!("다른 칸과 공유하는 수식 {}개는 비우지 않았습니다.", fmt_n(skipped)));
    }
    cleared
}

/// Blank shared strings that only cells now gone (removed sheets, cleared or masked
/// cells) used: otherwise the text stays in the file's string table.
fn blank_freed_strings(w: &mut Work<'_>, report: &Report, gone: &dyn Fn(usize) -> bool) -> usize {
    let mut still_used: BTreeSet<u32> = BTreeSet::new();
    let mut freed: BTreeSet<u32> = BTreeSet::new();
    for (i, t) in report.texts.iter().enumerate() {
        if let Handle::Cell { shared: Some(k), .. } = &t.handle {
            if gone(i) {
                freed.insert(*k);
            } else {
                still_used.insert(*k);
            }
        }
    }
    let freed: Vec<u32> = freed.difference(&still_used).copied().collect();
    if freed.is_empty() {
        return 0;
    }
    let Some(sst) = w.src.main_part().and_then(|m| w.src.rel_of_kind(&m, "sharedStrings")).map(|r| r.target) else {
        return 0;
    };
    let Some((_, root)) = w.dom(&sst) else { return 0 };
    let sis: Vec<&Element> = root.children_named("si").collect();
    let mut n = 0;
    for k in freed {
        if let Some(si) = sis.get(k as usize) {
            let tq = si.qualified("t");
            let (s, e) = (si.tag_end, si.close_start);
            if e > s {
                w.edit(&sst).replace(s, e, format!("<{tq}></{tq}>"));
                n += 1;
            }
        }
    }
    n
}

/// `<c r="B2" s="3"/>`: the cell element with its value, formula and type removed.
fn empty_cell(cell: &str, prefix: &str) -> Option<String> {
    let tag_end = cell.find('>')?;
    let start_tag = &cell[..tag_end + 1];
    let attrs = attrs_of(start_tag);
    let mut out = String::new();
    out.push('<');
    if !prefix.is_empty() {
        out.push_str(prefix);
        out.push(':');
    }
    out.push('c');
    for (k, v) in attrs {
        if k == "t" || k == "cm" || k == "vm" {
            continue;
        }
        out.push_str(&format!(" {k}=\"{v}\""));
    }
    out.push_str("/>");
    Some(out)
}

/// Attributes of a start tag as written (raw values), by a small scanner that does
/// not need the namespace declarations in scope.
fn attrs_of(tag: &str) -> Vec<(String, String)> {
    let b = tag.as_bytes();
    let mut out = Vec::new();
    let mut i = 1;
    while i < b.len() && !matches!(b[i], b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/') {
        i += 1;
    }
    loop {
        while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        if i >= b.len() || b[i] == b'>' || b[i] == b'/' {
            break;
        }
        let ks = i;
        while i < b.len() && b[i] != b'=' && !matches!(b[i], b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        let k = &tag[ks..i];
        while i < b.len() && b[i] != b'"' && b[i] != b'\'' {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let q = b[i];
        let vs = i + 1;
        i = vs;
        while i < b.len() && b[i] != q {
            i += 1;
        }
        let v = &tag[vs..i.min(tag.len())];
        out.push((String::from(k), String::from(v)));
        i += 1;
    }
    out
}

fn remove_printer_settings(w: &mut Work<'_>, report: &Report) {
    let mut n = 0;
    for s in report.sheets.iter().filter(|s| !s.part.is_empty()) {
        let rels = w.src.rels(&s.part);
        let ids: Vec<String> = rels.iter().filter(|r| r.kind() == "printerSettings").map(|r| r.id.clone()).collect();
        if ids.is_empty() {
            continue;
        }
        let Some((_, sheet)) = w.dom(&s.part) else { continue };
        for ps in sheet.descendants().filter(|e| e.local == "pageSetup") {
            if let Some(a) = ps.attrs.iter().find(|a| a.local == "id" && is_rel_ns(&a.ns)) {
                if ids.contains(&a.value) {
                    let ns = a.ns.clone();
                    w.delete_attr(&s.part, ps, Some(&ns), "id");
                }
            }
        }
        for id in ids {
            w.remove_rel(&s.part, &id);
            n += 1;
        }
    }
    if n > 0 {
        w.done.push(format!("프린터 설정 {n}개를 지웠습니다."));
    }
}

fn remove_external_cache(w: &mut Work<'_>, report: &Report) {
    let mut n = 0;
    for f in report.findings_in(Place::ExternalLink) {
        if f.action != Action::RemoveExternalCache {
            continue;
        }
        let part = f.part.clone();
        let Some((_, root)) = w.dom(&part) else { continue };
        for book in root.elements().filter(|e| e.local == "externalBook") {
            for sds in book.elements().filter(|e| e.local == "sheetDataSet") {
                let (s, e) = (sds.start, sds.end);
                w.edit(&part).delete(s, e);
                n += 1;
            }
        }
    }
    if n > 0 {
        w.done.push(format!("외부 파일 연결 {n}개에 복사돼 있던 그 파일의 값을 지웠습니다 (연결 경로는 남음)."));
        w.warnings.push("외부 파일 값을 쓰는 칸은 받는 사람이 '연결 업데이트'를 하거나 계산을 다시 하면 값이 비거나 오류가 될 수 있습니다.".into());
    }
}

fn remove_hidden_names(w: &mut Work<'_>, main: &str) {
    let Some((_, wb)) = w.dom(main) else { return };
    let Some(names) = wb.child("definedNames") else { return };
    // Formulas anywhere that mention a name keep it.
    let mut all_formulas = String::new();
    for n in names.children_named("definedName") {
        all_formulas.push_str(&n.text());
        all_formulas.push('\n');
    }
    for s in w
        .src
        .names()
        .filter(|n| n.to_ascii_lowercase().contains("worksheets/sheet"))
        .map(String::from)
        .collect::<Vec<_>>()
    {
        if let Some(Ok(text)) = w.src.xml_text(&s) {
            let mut r = Reader::new(&text);
            let mut in_f = false;
            while let Ok(Some(ev)) = r.next() {
                match ev {
                    Event::Start(t) if t.local == "f" => in_f = true,
                    Event::End(e) if e.local == "f" => in_f = false,
                    Event::Text(t) if in_f => {
                        all_formulas.push_str(&t.decode());
                        all_formulas.push('\n');
                    }
                    _ => {}
                }
            }
        }
    }
    let mut n = 0;
    let mut kept = 0;
    for d in names.children_named("definedName") {
        let name = d.attr("name").unwrap_or("");
        let builtin = ["_xlnm.", "_xlfn.", "_xlpm.", "_xleta.", "_xludf."]
            .iter()
            .any(|p| name.get(..p.len()).is_some_and(|x| x.eq_ignore_ascii_case(p)));
        if builtin || !d.attr("hidden").is_some_and(|v| v == "1" || v == "true") {
            continue;
        }
        let used = all_formulas.lines().any(|f| f != d.text() && contains_name(f, name));
        if used {
            kept += 1;
            continue;
        }
        let (s, e) = (d.start, d.end);
        w.edit(main).delete(s, e);
        n += 1;
    }
    if n > 0 {
        w.done.push(format!("숨긴 이름 정의 {n}개를 지웠습니다."));
    }
    if kept > 0 {
        w.warnings.push(format!("수식이 쓰는 숨긴 이름 정의 {kept}개는 남겼습니다."));
    }
}

fn contains_name(formula: &str, name: &str) -> bool {
    let mut from = 0;
    while let Some(i) = formula[from..].find(name) {
        let s = from + i;
        let e = s + name.len();
        let before_ok = formula[..s].chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '.'));
        let after_ok = formula[e..].chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '.'));
        if before_ok && after_ok {
            return true;
        }
        from = e;
    }
    false
}

/// Why a mask edit could not be applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub text: usize,
    pub reason: &'static str,
}

/// Rewrite the given text items (index into `report.texts`, new full text).
/// Cells become plain text cells, or stay number cells when they were numbers
/// and the new text is a number (a formula in a masked cell is dropped, so the
/// value cannot come back on recalculation); shared strings left unused by the
/// change are blanked.
pub fn mask(pkg: &Package, report: &Report, changes: &[(usize, String)]) -> (Outcome, Vec<Skipped>) {
    let orphans = orphans_of(pkg);
    let mut w = Work::new(pkg);
    let mut skipped = Vec::new();
    let mut masked_cells: BTreeSet<usize> = BTreeSet::new();
    let mut formulas = 0u64;
    let mut done = 0u64;
    for (idx, new) in changes {
        let Some(t) = report.texts.get(*idx) else {
            skipped.push(Skipped { text: *idx, reason: "no such text item" });
            continue;
        };
        match &t.handle {
            Handle::None => {
                skipped.push(Skipped { text: *idx, reason: "this place cannot be rewritten; remove it instead" })
            }
            Handle::Span { part, start, end, attr } => {
                let p = report.parts[*part as usize].clone();
                let esc = if *attr { escape_attr(new).into_owned() } else { escape_text(new).into_owned() };
                w.edit(&p).replace(*start as usize, *end as usize, esc);
                done += 1;
            }
            Handle::Inner { part, start, end, tag } => {
                let p = report.parts[*part as usize].clone();
                let body = if tag.is_empty() {
                    escape_text(new).into_owned()
                } else {
                    format!("<{tag} xml:space=\"preserve\">{}</{tag}>", escape_text(new))
                };
                w.edit(&p).replace(*start as usize, *end as usize, body);
                done += 1;
            }
            Handle::Cell { part, cell_start, cell_end, formula, prefix, .. } => {
                let p = report.parts[*part as usize].clone();
                let Some(text) = w.text(&p) else { continue };
                let Some(cell) = text.get(*cell_start as usize..*cell_end as usize) else { continue };
                let Some(tag_end) = cell.find('>') else { continue };
                let attrs = attrs_of(&cell[..tag_end + 1]);
                // A number cell masked with a number stays a number cell, so a
                // number format that hides it (`;;;`) still hides it.
                let numeric = attrs.iter().all(|(k, v)| k != "t" || v == "n") && is_plain_number(new);
                let q = |n: &str| if prefix.is_empty() { String::from(n) } else { format!("{prefix}:{n}") };
                let mut out = format!("<{}", q("c"));
                for (k, v) in attrs {
                    if k == "t" || k == "cm" || k == "vm" {
                        continue;
                    }
                    out.push_str(&format!(" {k}=\"{v}\""));
                }
                if numeric {
                    out.push_str(&format!("><{v}>{new}</{v}></{c}>", v = q("v"), c = q("c")));
                } else {
                    out.push_str(&format!(
                        " t=\"inlineStr\"><{is}><{tt} xml:space=\"preserve\">{}</{tt}></{is}></{c}>",
                        escape_text(new),
                        is = q("is"),
                        tt = q("t"),
                        c = q("c")
                    ));
                }
                w.edit(&p).replace(*cell_start as usize, *cell_end as usize, out);
                masked_cells.insert(*idx);
                if *formula {
                    formulas += 1;
                }
                done += 1;
            }
        }
    }
    // Shared strings no unmasked cell uses any more still hold the old text.
    blank_freed_strings(&mut w, report, &|i| masked_cells.contains(&i));
    if done > 0 {
        w.done.push(format!("개인정보 {}곳을 가렸습니다.", fmt_n(done)));
    }
    if formulas > 0 {
        w.warnings.push(format!(
            "가린 칸 중 수식 {}개는 값으로 바꿨습니다 (다시 계산해도 원래 값이 나오지 않게).",
            fmt_n(formulas)
        ));
    }
    let d = core::mem::take(&mut w.done);
    let wr = core::mem::take(&mut w.warnings);
    let package = w.finish(&orphans);
    (Outcome { package, done: d, warnings: wr, kept_sheets: Vec::new() }, skipped)
}

/// `-12`, `3.5`, `1E+21`: what a number cell may hold.
pub fn is_plain_number(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = usize::from(b.first() == Some(&b'-'));
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i > s
    };
    let int = digits(&mut i);
    let mut frac = false;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        frac = digits(&mut i);
    }
    if !(int || frac) {
        return false;
    }
    if i < b.len() && (b[i] == b'E' || b[i] == b'e') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        if !digits(&mut i) {
            return false;
        }
    }
    i == b.len()
}

/// Structural checks of a package (used on cleaned copies): every XML part parses,
/// every internal relationship points at a part, every part has a content type.
pub fn check_package(pkg: &Package) -> Vec<String> {
    let mut problems = Vec::new();
    for (name, bytes) in pkg.iter() {
        let l = name.to_ascii_lowercase();
        if l.ends_with(".xml") || l.ends_with(".rels") {
            match xml::decode_part(bytes) {
                Ok((t, _)) => {
                    if let Err(e) = xml::parse(&t) {
                        problems.push(format!("{name}: {e}"));
                    }
                }
                Err(e) => problems.push(format!("{name}: {e}")),
            }
        }
        if l.ends_with(".rels") {
            let src = if name == "_rels/.rels" { String::new() } else { rels_source(name) };
            for r in pkg.rels(&src) {
                if !r.external && !pkg.contains(&r.target) {
                    problems.push(format!("{name}: {} points at missing {}", r.id, r.target));
                }
            }
        } else if l != "[content_types].xml" && pkg.content_type(name).is_none() {
            problems.push(format!("{name}: no content type"));
        }
    }
    problems
}
