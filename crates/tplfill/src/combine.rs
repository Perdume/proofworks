//! One document with everyone, each person from a new page, for printing.
//!
//! Word: the people's bodies follow one another, each ending in a section
//! break (the template's last `w:sectPr`, which only the last person keeps at
//! the end of the body). A section break instead of a page-break paragraph
//! never leaves an empty page after a full one, keeps multi-section templates
//! right, and lets each person have their own filled header and footer.
//! Bookmark, revision and drawing ids, bookmark names, footnotes, endnotes and
//! list numbering are made unique per person (lists restart for each person).
//!
//! Hangul: the people's paragraphs follow one another in one section, each
//! person's first paragraph starting a new page (`pageBreak="1"`), the section
//! properties (`hp:secPr`) kept only for the first; object and field ids are
//! made unique. A template with several sections gets several sections per
//! person instead.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::fill::{self, PicSet, base_bytes, find_bytes};
use crate::opc;
use crate::xml::{self, Kind as TK, Token};
use crate::{Images, Kind, Parts, Pic, Record, Template};

struct Copy {
    rendered: Vec<Option<Vec<u8>>>,
    set: PicSet,
}

fn render_copies(
    t: &Template,
    records: &[Record],
    images: &[Images],
    fmt: &dyn Fn(&str, &str, &str) -> String,
) -> Vec<Copy> {
    let empty = Images::new();
    records
        .iter()
        .enumerate()
        .map(|(i, rec)| {
            let (mut miss, mut blank, mut bad) = (Vec::new(), Vec::new(), Vec::new());
            let vals = fill::values(t, rec, fmt, &mut miss, &mut blank);
            let imgs = images.get(i).unwrap_or(&empty);
            let set = fill::pic_set(t, imgs, &format!("{}", i + 1), &mut miss, &mut bad);
            let rendered = fill::render_parts(t, &vals, &set);
            Copy { rendered, set }
        })
        .collect()
}

pub fn combine(t: &Template, records: &[Record], images: &[Images], fmt: &dyn Fn(&str, &str, &str) -> String) -> Parts {
    if records.is_empty() {
        return fill::fill(t, &Record::new(), &Images::new(), fmt).parts;
    }
    if records.len() == 1 {
        let empty = Images::new();
        return fill::fill(t, &records[0], images.first().unwrap_or(&empty), fmt).parts;
    }
    let copies = render_copies(t, records, images, fmt);
    match t.kind {
        Kind::Docx => docx(t, &copies),
        Kind::Hwpx => hwpx(t, &copies),
    }
}

/// The bytes of part `i` for one copy: rendered, or the template's after clean-up.
fn part_bytes<'a>(t: &'a Template, c: &'a Copy, i: usize) -> Option<&'a [u8]> {
    match &c.rendered[i] {
        Some(b) => Some(b),
        None => base_bytes(t, i),
    }
}

#[derive(Clone, Debug)]
enum AttrEdit {
    Keep,
    Set(String),
    Drop,
}

/// Rebuilds a start/empty tag when `f` changes any attribute; `None` when nothing changes.
fn rebuild(src: &[u8], tk: &Token, f: &mut dyn FnMut(&[u8], &str) -> AttrEdit) -> Option<Vec<u8>> {
    let end = if tk.kind == TK::Empty { tk.end as usize - 2 } else { tk.end as usize - 1 };
    let mut attrs: Vec<(Vec<u8>, String, AttrEdit)> = Vec::new();
    let mut changed = false;
    let _ = xml::for_attrs(src, tk.name_end as usize, end, |n, a, b| {
        let v = xml::decode(&src[a as usize..b as usize]);
        let e = f(n, &v);
        if !matches!(e, AttrEdit::Keep) {
            changed = true;
        }
        attrs.push((n.to_vec(), v, e));
    });
    if !changed {
        return None;
    }
    let mut out = Vec::with_capacity((tk.end - tk.start) as usize + 16);
    out.push(b'<');
    out.extend_from_slice(tk.name(src));
    for (n, v, e) in attrs {
        let v = match e {
            AttrEdit::Keep => v,
            AttrEdit::Set(s) => s,
            AttrEdit::Drop => continue,
        };
        out.push(b' ');
        out.extend_from_slice(&n);
        out.extend_from_slice(b"=\"");
        xml::escape_attr_into(&mut out, &v);
        out.push(b'"');
    }
    if tk.kind == TK::Empty {
        out.extend_from_slice(b"/>");
    } else {
        out.push(b'>');
    }
    Some(out)
}

fn ends_of(toks: &[Token]) -> Vec<u32> {
    xml::match_ends(toks)
}

fn qn(pfx: &[u8], local: &str) -> Vec<u8> {
    let mut v = pfx.to_vec();
    if !v.is_empty() {
        v.push(b':');
    }
    v.extend_from_slice(local.as_bytes());
    v
}

fn is_w(name: &[u8], w: &[u8], local: &[u8]) -> bool {
    xml::prefix(name) == w && xml::local_name(name) == local
}

/// `w:sectPr` children that come after `w:pgNumType` (ECMA-376 order).
const AFTER_PGNUM: &[&[u8]] = &[
    b"cols",
    b"formProt",
    b"vAlign",
    b"noEndnote",
    b"titlePg",
    b"textDirection",
    b"bidi",
    b"rtlGutter",
    b"docGrid",
    b"printerSettings",
    b"sectPrChange",
];

/// Rewrites a `w:sectPr`: header and footer references through `hmap`; for
/// a person's first section (`first`), the section start forced to a new
/// page and page numbers restarted (at the template's own start, else 1).
fn rewrite_sectpr(bytes: &[u8], w: &[u8], first: bool, hmap: &BTreeMap<String, String>) -> Vec<u8> {
    let Ok(toks) = xml::tokenize(bytes) else { return bytes.to_vec() };
    let mut edits: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    let mut depth = 0usize;
    let wval = qn(w, "val");
    let wstart = qn(w, "start");
    let pgnum = qn(w, "pgNumType");
    let mut pg_seen = false;
    let mut insert_at: Option<usize> = None;
    let mut root: Option<&Token> = None;
    let mut root_end: Option<usize> = None;
    for tk in &toks {
        match tk.kind {
            TK::Start | TK::Empty => {
                let name = tk.name(bytes);
                if depth == 0 && root.is_none() {
                    root = Some(tk);
                }
                if depth == 1 {
                    let local = xml::local_name(name);
                    let mine = xml::prefix(name) == w;
                    if mine && insert_at.is_none() && AFTER_PGNUM.contains(&local) {
                        insert_at = Some(tk.start as usize);
                    }
                    let new = if mine && (local == b"headerReference" || local == b"footerReference") {
                        rebuild(bytes, tk, &mut |n, v| {
                            if xml::local_name(n) == b"id" && xml::prefix(n) != w {
                                match hmap.get(v) {
                                    Some(nv) => AttrEdit::Set(nv.clone()),
                                    None => AttrEdit::Keep,
                                }
                            } else {
                                AttrEdit::Keep
                            }
                        })
                    } else if first && mine && local == b"type" {
                        rebuild(bytes, tk, &mut |n, v| {
                            if n == wval.as_slice() && (v == "continuous" || v == "nextColumn") {
                                AttrEdit::Set("nextPage".to_string())
                            } else {
                                AttrEdit::Keep
                            }
                        })
                    } else if first && mine && local == b"pgNumType" {
                        pg_seen = true;
                        if xml::attr(bytes, tk, &wstart).is_none() {
                            let cut = if tk.kind == TK::Empty { tk.end as usize - 2 } else { tk.end as usize - 1 };
                            let mut nb = bytes[tk.start as usize..cut].to_vec();
                            nb.push(b' ');
                            nb.extend_from_slice(&wstart);
                            nb.extend_from_slice(b"=\"1\"");
                            nb.extend_from_slice(&bytes[cut..tk.end as usize]);
                            Some(nb)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some(nb) = new {
                        edits.push((tk.start as usize, tk.end as usize, nb));
                    }
                }
                if tk.kind == TK::Start {
                    depth += 1;
                }
            }
            TK::End => {
                depth = depth.saturating_sub(1);
                if depth == 0 && root_end.is_none() {
                    root_end = Some(tk.start as usize);
                }
            }
            _ => {}
        }
    }
    if first && !pg_seen {
        let mut tag = vec![b'<'];
        tag.extend_from_slice(&pgnum);
        tag.push(b' ');
        tag.extend_from_slice(&wstart);
        tag.extend_from_slice(b"=\"1\"/>");
        match (root, insert_at.or(root_end)) {
            (Some(r), _) if r.kind == TK::Empty => {
                let mut nb = bytes[r.start as usize..r.end as usize - 2].to_vec();
                nb.push(b'>');
                nb.extend_from_slice(&tag);
                nb.extend_from_slice(b"</");
                nb.extend_from_slice(r.name(bytes));
                nb.push(b'>');
                edits.push((r.start as usize, r.end as usize, nb));
            }
            (_, Some(at)) => edits.push((at, at, tag)),
            _ => {}
        }
    }
    edits.sort_by_key(|e| (e.0, e.1));
    let mut out = Vec::with_capacity(bytes.len() + 48);
    let mut at = 0usize;
    for (a, b, nb) in edits {
        if a < at {
            continue;
        }
        out.extend_from_slice(&bytes[at..a]);
        out.extend_from_slice(&nb);
        at = b;
    }
    out.extend_from_slice(&bytes[at..]);
    out
}

const ANNOT: &[&[u8]] = &[
    b"bookmarkStart",
    b"bookmarkEnd",
    b"ins",
    b"del",
    b"moveFrom",
    b"moveTo",
    b"moveFromRangeStart",
    b"moveFromRangeEnd",
    b"moveToRangeStart",
    b"moveToRangeEnd",
    b"rPrChange",
    b"pPrChange",
    b"sectPrChange",
    b"tblPrChange",
    b"trPrChange",
    b"tcPrChange",
    b"tblGridChange",
    b"tblPrExChange",
    b"numberingChange",
    b"cellIns",
    b"cellDel",
    b"cellMerge",
    b"permStart",
    b"permEnd",
    b"customXmlInsRangeStart",
    b"customXmlInsRangeEnd",
    b"customXmlDelRangeStart",
    b"customXmlDelRangeEnd",
];

/// Fresh numbers that avoid a set of numbers already in use.
struct Fresh {
    next: u64,
    taken: Vec<u64>,
}

impl Fresh {
    fn new(start: u64, mut taken: Vec<u64>) -> Fresh {
        taken.sort_unstable();
        taken.dedup();
        Fresh { next: start, taken }
    }
    fn take(&mut self) -> u64 {
        loop {
            let v = self.next;
            self.next += 1;
            if self.taken.binary_search(&v).is_err() {
                return v;
            }
        }
    }
}

struct DocxCopyMaps {
    hmap: BTreeMap<String, String>,
    fnmap: BTreeMap<String, String>,
    enmap: BTreeMap<String, String>,
    nummap: BTreeMap<String, String>,
}

struct TopP {
    open_end: usize,
    ppr_close: Option<usize>,
    ppr_change: Option<usize>,
    empty: Option<(usize, usize)>,
}

/// Body content of one person, transformed; returns the output, the last
/// top-level paragraph, and whether a section break was met.
#[allow(clippy::too_many_arguments)]
fn docx_copy(
    src: &[u8],
    toks: &[Token],
    range: (usize, usize),
    w: &[u8],
    i: usize,
    maps: &DocxCopyMaps,
    ids: &mut Fresh,
    docpr: &mut Fresh,
    sdtid: &mut Fresh,
    names: &[String],
) -> (Vec<u8>, Option<TopP>, bool) {
    let ends = ends_of(toks);
    let mut out = Vec::with_capacity(range.1 - range.0 + 64);
    let mut depth = 0usize;
    let mut seen_sect = false;
    let mut idmap: BTreeMap<String, String> = BTreeMap::new();
    let mut top: Option<TopP> = None;
    let mut last_top: Option<TopP> = None;
    let mut ppr_depth: Option<usize> = None;
    let wid = qn(w, "id");
    let wname = qn(w, "name");
    let wanchor = qn(w, "anchor");
    let wval = qn(w, "val");
    let first = toks.partition_point(|t| (t.start as usize) < range.0);
    let mut k = first;
    while k < toks.len() && (toks[k].start as usize) < range.1 {
        let tk = &toks[k];
        match tk.kind {
            TK::Start | TK::Empty => {
                let name = tk.name(src);
                let local = xml::local_name(name);
                let mine = xml::prefix(name) == w;
                if mine && local == b"sectPr" {
                    let e = ends[k] as usize;
                    let bytes = &src[tk.start as usize..toks[e].end as usize];
                    let force = i >= 1 && !seen_sect;
                    seen_sect = true;
                    out.extend_from_slice(&rewrite_sectpr(bytes, w, force, &maps.hmap));
                    k = e + 1;
                    continue;
                }
                if i >= 1 && mine && matches!(local, b"commentRangeStart" | b"commentRangeEnd" | b"commentReference") {
                    k = ends[k] as usize + 1;
                    continue;
                }
                if depth == 0 && mine && local == b"p" && tk.kind == TK::Empty {
                    let s = out.len();
                    out.extend_from_slice(tk.bytes(src));
                    last_top =
                        Some(TopP { open_end: 0, ppr_close: None, ppr_change: None, empty: Some((s, out.len())) });
                    k += 1;
                    continue;
                }
                let new = if i >= 1 {
                    let is_annot = mine && ANNOT.contains(&local);
                    let fn_ref = mine && local == b"footnoteReference";
                    let en_ref = mine && local == b"endnoteReference";
                    let numid = mine && local == b"numId";
                    let sdt_id = mine && local == b"id";
                    let is_docpr = local == b"docPr";
                    let hyper = mine && local == b"hyperlink";
                    let bm_start = mine && local == b"bookmarkStart";
                    rebuild(src, tk, &mut |n, v| {
                        let nl = xml::local_name(n);
                        if (nl == b"paraId" || nl == b"textId") && xml::prefix(n) != w {
                            return AttrEdit::Drop;
                        }
                        if n == wid.as_slice() {
                            if is_annot {
                                let nv = idmap.entry(v.to_string()).or_insert_with(|| ids.take().to_string()).clone();
                                return AttrEdit::Set(nv);
                            }
                            if fn_ref {
                                return maps.fnmap.get(v).map_or(AttrEdit::Keep, |x| AttrEdit::Set(x.clone()));
                            }
                            if en_ref {
                                return maps.enmap.get(v).map_or(AttrEdit::Keep, |x| AttrEdit::Set(x.clone()));
                            }
                        }
                        if bm_start && n == wname.as_slice() && !v.is_empty() {
                            return AttrEdit::Set(format!("{v}_{}", i + 1));
                        }
                        if hyper && n == wanchor.as_slice() && names.iter().any(|x| x == v) {
                            return AttrEdit::Set(format!("{v}_{}", i + 1));
                        }
                        if numid && n == wval.as_slice() {
                            return maps.nummap.get(v).map_or(AttrEdit::Keep, |x| AttrEdit::Set(x.clone()));
                        }
                        if sdt_id && n == wval.as_slice() {
                            return AttrEdit::Set(sdtid.take().to_string());
                        }
                        if is_docpr && n == b"id" {
                            return AttrEdit::Set(docpr.take().to_string());
                        }
                        AttrEdit::Keep
                    })
                } else {
                    None
                };
                if depth == 1 && top.is_some() && mine && local == b"pPr" && tk.kind == TK::Start {
                    ppr_depth = Some(depth + 1);
                }
                if let (Some(pd), Some(tp)) = (ppr_depth, top.as_mut()) {
                    if depth == pd && mine && local == b"pPrChange" && tp.ppr_change.is_none() {
                        tp.ppr_change = Some(out.len());
                    }
                }
                match new {
                    Some(b) => out.extend_from_slice(&b),
                    None => out.extend_from_slice(tk.bytes(src)),
                }
                if depth == 0 && mine && local == b"p" {
                    top = Some(TopP { open_end: out.len(), ppr_close: None, ppr_change: None, empty: None });
                }
                if tk.kind == TK::Start {
                    depth += 1;
                }
            }
            TK::End => {
                depth = depth.saturating_sub(1);
                let name = tk.name(src);
                let mine = xml::prefix(name) == w;
                if mine && xml::local_name(name) == b"pPr" && ppr_depth == Some(depth + 1) {
                    if let Some(tp) = top.as_mut() {
                        tp.ppr_close = Some(out.len());
                    }
                    ppr_depth = None;
                }
                out.extend_from_slice(tk.bytes(src));
                if depth == 0 && mine && xml::local_name(name) == b"p" {
                    last_top = top.take();
                } else if depth == 0 {
                    // a table or block control after the last paragraph
                    if !(mine && xml::local_name(name) == b"p") {
                        last_top = None;
                    }
                }
            }
            _ => out.extend_from_slice(tk.bytes(src)),
        }
        k += 1;
    }
    (out, last_top, seen_sect)
}

fn docx(t: &Template, copies: &[Copy]) -> Parts {
    let n = copies.len();
    let m = t.main;
    let main_name = t.parts[m].0.clone();
    let idx = |name: &str| t.parts.iter().position(|(k, _)| k.eq_ignore_ascii_case(name));
    let mri = idx(&opc::rels_name(&main_name));
    let main_rels = mri.map(|i| opc::read_rels(base_bytes(t, i).unwrap_or(&t.parts[i].1))).unwrap_or_default();
    let tpl_main = &t.parts[m].1;
    let Ok(tpl_toks) = xml::tokenize(tpl_main) else {
        return fill::fill(t, &Record::new(), &Images::new(), &crate::default_format).parts;
    };
    let w = crate::docx::Names::of(tpl_main, &tpl_toks).w;
    // numbers already used in the template
    let mut used_ids = Vec::new();
    let mut used_docpr = Vec::new();
    let mut bm_names: Vec<String> = Vec::new();
    let mut num_ids: Vec<String> = Vec::new();
    let wid = qn(&w, "id");
    let wname = qn(&w, "name");
    let wval = qn(&w, "val");
    for tk in &tpl_toks {
        if !tk.is_open() {
            continue;
        }
        let name = tk.name(tpl_main);
        let local = xml::local_name(name);
        if let Some(v) = xml::attr_str(tpl_main, tk, &wid).and_then(|v| v.parse::<u64>().ok()) {
            used_ids.push(v);
        }
        if local == b"docPr" {
            if let Some(v) = xml::attr_str(tpl_main, tk, b"id").and_then(|v| v.parse::<u64>().ok()) {
                used_docpr.push(v);
            }
        }
        if is_w(name, &w, b"bookmarkStart") {
            if let Some(v) = xml::attr_str(tpl_main, tk, &wname) {
                bm_names.push(v);
            }
        }
        if is_w(name, &w, b"numId") {
            if let Some(v) = xml::attr_str(tpl_main, tk, &wval) {
                if v != "0" && !num_ids.contains(&v) {
                    num_ids.push(v);
                }
            }
        }
    }
    let max_id = used_ids.iter().copied().max().unwrap_or(0);
    let max_docpr = used_docpr.iter().copied().max().unwrap_or(0);
    let mut ids = Fresh::new(max_id + 1, used_ids);
    let mut docpr = Fresh::new(max_docpr + 1, used_docpr);
    let mut sdtid = Fresh::new(1_000_000, Vec::new());

    // parts reached from the main part
    let part_of = |r: &opc::Rel| idx(&opc::resolve(&main_name, &r.target));
    let mut hdr: Vec<(usize, opc::Rel)> = Vec::new();
    let mut fn_part = None;
    let mut en_part = None;
    let mut num_part = None;
    for r in &main_rels {
        if r.external {
            continue;
        }
        let ty = r.typ.rsplit('/').next().unwrap_or("");
        let Some(pi) = part_of(r) else { continue };
        match ty {
            "header" | "footer" if t.plans[pi].is_some() => hdr.push((pi, r.clone())),
            "footnotes" => fn_part = Some(pi),
            "endnotes" => en_part = Some(pi),
            "numbering" => num_part = Some(pi),
            _ => {}
        }
    }
    // notes: template ids of normal notes
    let note_ids = |pi: Option<usize>, local: &[u8]| -> (Vec<String>, u64) {
        let Some(pi) = pi else { return (Vec::new(), 0) };
        let src = &t.parts[pi].1;
        let mut v = Vec::new();
        let mut max = 0u64;
        if let Ok(toks) = xml::tokenize(src) {
            for tk in &toks {
                if tk.is_open() && is_w(tk.name(src), &w, local) {
                    let id = xml::attr_str(src, tk, &wid).unwrap_or_default();
                    max = max.max(id.parse::<i64>().unwrap_or(0).max(0) as u64);
                    let ty = xml::attr_str(src, tk, &qn(&w, "type")).unwrap_or_default();
                    if ty.is_empty() || ty == "normal" {
                        v.push(id);
                    }
                }
            }
        }
        (v, max)
    };
    let (fn_ids, fn_max) = note_ids(fn_part, b"footnote");
    let (en_ids, en_max) = note_ids(en_part, b"endnote");
    let mut fn_next = fn_max + 1;
    let mut en_next = en_max + 1;
    // numbering
    let mut num_max = 0u64;
    // numId, span, abstractId, overridden levels
    type Num = (String, (u32, u32), String, Vec<String>);
    let mut nums: Vec<Num> = Vec::new();
    let mut abs_starts: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut num_insert_at: Option<u32> = None;
    if let Some(pi) = num_part {
        let src = base_bytes(t, pi).unwrap_or(&t.parts[pi].1);
        if let Ok(toks) = xml::tokenize(src) {
            let ends = ends_of(&toks);
            let mut cur_abs: Option<String> = None;
            let mut cur_lvl: Option<String> = None;
            let mut cur_num: Option<usize> = None;
            for (k, tk) in toks.iter().enumerate() {
                if !tk.is_open() {
                    continue;
                }
                let name = tk.name(src);
                if xml::prefix(name) != w.as_slice() {
                    continue;
                }
                match xml::local_name(name) {
                    b"abstractNum" => {
                        cur_abs = xml::attr_str(src, tk, &qn(&w, "abstractNumId"));
                        cur_num = None;
                    }
                    b"lvl" => cur_lvl = xml::attr_str(src, tk, &qn(&w, "ilvl")),
                    b"start" => {
                        if let (Some(a), Some(l), None) = (&cur_abs, &cur_lvl, cur_num) {
                            let v = xml::attr_str(src, tk, &wval).unwrap_or_else(|| "0".to_string());
                            abs_starts.entry(a.clone()).or_default().push((l.clone(), v));
                        }
                    }
                    b"num" => {
                        let id = xml::attr_str(src, tk, &qn(&w, "numId")).unwrap_or_default();
                        num_max = num_max.max(id.parse().unwrap_or(0));
                        let end = toks[ends[k] as usize].end;
                        nums.push((id, (tk.start, end), String::new(), Vec::new()));
                        cur_num = Some(nums.len() - 1);
                        cur_abs = None;
                        num_insert_at = Some(end);
                    }
                    b"abstractNumId" => {
                        if let Some(ni) = cur_num {
                            nums[ni].2 = xml::attr_str(src, tk, &wval).unwrap_or_default();
                        }
                    }
                    b"lvlOverride" => {
                        if let Some(ni) = cur_num {
                            nums[ni].3.push(xml::attr_str(src, tk, &qn(&w, "ilvl")).unwrap_or_default());
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let mut num_next = num_max + 1;
    let mut new_nums: Vec<u8> = Vec::new();

    let mut extra: Parts = Vec::new();
    let mut new_main_rels: Vec<u8> = Vec::new();
    let mut new_overrides: Vec<u8> = Vec::new();
    let mut new_exts: Vec<(&'static str, &'static str)> = Vec::new();
    let types = idx("[Content_Types].xml").and_then(|i| base_bytes(t, i)).map(opc::read_types).unwrap_or_default();
    let mut hdr_bytes: BTreeMap<usize, Vec<u8>> = BTreeMap::new(); // copy 0 headers
    let mut fn_extra: Vec<u8> = Vec::new();
    let mut en_extra: Vec<u8> = Vec::new();
    let mut body: Vec<u8> = Vec::new();
    let mut prefix_suffix: Option<(Vec<u8>, Vec<u8>)> = None;
    let mut rels_for: BTreeMap<usize, Vec<u8>> = BTreeMap::new(); // template part -> rel items to add (copy-specific pics)

    for (i, c) in copies.iter().enumerate() {
        let src = part_bytes(t, c, m).unwrap_or(tpl_main);
        let Ok(toks) = xml::tokenize(src) else { continue };
        // the body
        let mut body_open = None;
        let mut body_close = None;
        let mut final_sect: Option<(usize, usize)> = None;
        {
            let ends = ends_of(&toks);
            let mut k = 0;
            while k < toks.len() {
                let tk = &toks[k];
                if tk.kind == TK::Start && is_w(tk.name(src), &w, b"body") {
                    body_open = Some(tk.end as usize);
                    let close = ends[k] as usize;
                    body_close = Some(toks[close].start as usize);
                    // last direct child
                    let mut j = k + 1;
                    let mut last: Option<usize> = None;
                    while j < close {
                        if toks[j].is_open() {
                            last = Some(j);
                            j = ends[j] as usize + 1;
                        } else {
                            j += 1;
                        }
                    }
                    if let Some(l) = last {
                        if is_w(toks[l].name(src), &w, b"sectPr") {
                            final_sect = Some((toks[l].start as usize, toks[ends[l] as usize].end as usize));
                        }
                    }
                    break;
                }
                k += 1;
            }
        }
        let (Some(bo), Some(bc)) = (body_open, body_close) else { continue };
        let content_end = final_sect.map_or(bc, |s| s.0);
        if prefix_suffix.is_none() {
            prefix_suffix = Some((src[..bo].to_vec(), src[bc..].to_vec()));
        }
        // maps for this person
        let mut maps = DocxCopyMaps {
            hmap: BTreeMap::new(),
            fnmap: BTreeMap::new(),
            enmap: BTreeMap::new(),
            nummap: BTreeMap::new(),
        };
        // headers and footers with placeholders
        for (hk, (pi, rel)) in hdr.iter().enumerate() {
            let hb = part_bytes(t, c, *pi).map(<[u8]>::to_vec).unwrap_or_default();
            if i == 0 {
                hdr_bytes.insert(*pi, hb);
                continue;
            }
            let hname = &t.parts[*pi].0;
            let (stem, ext) = hname.rsplit_once('.').unwrap_or((hname, "xml"));
            let new_name = format!("{stem}_tf{}.{ext}", i + 1);
            let new_id = format!("rIdTfH{}x{}", i + 1, hk + 1);
            maps.hmap.insert(rel.id.clone(), new_id.clone());
            new_main_rels.extend_from_slice(&opc::rel_xml(&new_id, &rel.typ, &opc::relative(&main_name, &new_name)));
            let ct =
                types.of(hname).unwrap_or("application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml");
            new_overrides.extend_from_slice(&opc::override_xml(&new_name, ct));
            // its relationships: the template's plus this person's pictures
            let mut items = Vec::new();
            for f in &c.set.files {
                for (part, rid) in &f.ids {
                    if *part as usize == *pi {
                        items.extend_from_slice(&opc::rel_xml(rid, opc::REL_IMAGE, &opc::relative(&new_name, &f.name)));
                    }
                }
            }
            let hr = idx(&opc::rels_name(hname)).and_then(|ri| base_bytes(t, ri)).map(<[u8]>::to_vec);
            if hr.is_some() || !items.is_empty() {
                let base = hr.unwrap_or_else(|| opc::EMPTY_RELS.to_vec());
                extra.push((opc::rels_name(&new_name), opc::insert_before_root_end(&base, &items)));
            }
            extra.push((new_name, hb));
        }
        // notes
        if i >= 1 {
            for id in &fn_ids {
                maps.fnmap.insert(id.clone(), fn_next.to_string());
                fn_next += 1;
            }
            for id in &en_ids {
                maps.enmap.insert(id.clone(), en_next.to_string());
                en_next += 1;
            }
            for (pi, map, sink, local) in [
                (fn_part, &maps.fnmap, &mut fn_extra, &b"footnote"[..]),
                (en_part, &maps.enmap, &mut en_extra, &b"endnote"[..]),
            ] {
                let Some(pi) = pi else { continue };
                let Some(nsrc) = part_bytes(t, c, pi) else { continue };
                let Ok(ntoks) = xml::tokenize(nsrc) else { continue };
                let nends = ends_of(&ntoks);
                let mut k = 0;
                while k < ntoks.len() {
                    let tk = &ntoks[k];
                    if tk.is_open() && is_w(tk.name(nsrc), &w, local) {
                        let e = nends[k] as usize;
                        let id = xml::attr_str(nsrc, tk, &wid).unwrap_or_default();
                        if let Some(nid) = map.get(&id) {
                            let tag = rebuild(nsrc, tk, &mut |n, _| {
                                if n == wid.as_slice() { AttrEdit::Set(nid.clone()) } else { AttrEdit::Keep }
                            })
                            .unwrap_or_else(|| tk.bytes(nsrc).to_vec());
                            sink.extend_from_slice(&tag);
                            sink.extend_from_slice(&nsrc[tk.end as usize..ntoks[e].end as usize]);
                        }
                        k = e + 1;
                        continue;
                    }
                    k += 1;
                }
            }
            // lists restart for each person
            for nid in &num_ids {
                let Some((_, span, abs, over)) = nums.iter().find(|x| &x.0 == nid) else { continue };
                let new_id = num_next.to_string();
                num_next += 1;
                maps.nummap.insert(nid.clone(), new_id.clone());
                let nsrc = base_bytes(t, num_part.unwrap_or(0)).unwrap_or(&[]);
                let el = &nsrc[span.0 as usize..span.1 as usize];
                if let Ok(et) = xml::tokenize(el) {
                    if let Some(first) = et.first() {
                        let numid_q = qn(&w, "numId");
                        let tag = rebuild(el, first, &mut |nm, _| {
                            if nm == numid_q.as_slice() { AttrEdit::Set(new_id.clone()) } else { AttrEdit::Keep }
                        })
                        .unwrap_or_else(|| first.bytes(el).to_vec());
                        let mut add = Vec::new();
                        for (lvl, start) in abs_starts.get(abs).map(Vec::as_slice).unwrap_or(&[]) {
                            if over.contains(lvl) {
                                continue;
                            }
                            add.extend_from_slice(
                                format!(
                                    "<{0}lvlOverride {0}ilvl=\"{1}\"><{0}startOverride {0}val=\"{2}\"/></{0}lvlOverride>",
                                    if w.is_empty() { String::new() } else { format!("{}:", String::from_utf8_lossy(&w)) },
                                    lvl,
                                    start
                                )
                                .as_bytes(),
                            );
                        }
                        if first.kind == TK::Empty {
                            let mut open = tag.clone();
                            open.truncate(open.len() - 2);
                            open.push(b'>');
                            new_nums.extend_from_slice(&open);
                            new_nums.extend_from_slice(&add);
                            new_nums.extend_from_slice(b"</");
                            new_nums.extend_from_slice(first.name(el));
                            new_nums.push(b'>');
                        } else {
                            let close = et.last().map_or(el.len(), |x| x.start as usize);
                            new_nums.extend_from_slice(&tag);
                            new_nums.extend_from_slice(&el[first.end as usize..close]);
                            new_nums.extend_from_slice(&add);
                            new_nums.extend_from_slice(&el[close..]);
                        }
                    }
                }
            }
        }
        // pictures of this person in the main part and in shared parts
        for f in &c.set.files {
            if !new_exts.iter().any(|(e, _)| *e == f.fmt.ext()) {
                new_exts.push((f.fmt.ext(), f.fmt.mime()));
            }
            extra.push((f.name.clone(), f.bytes.clone()));
            for (part, rid) in &f.ids {
                let p = *part as usize;
                if p == m {
                    new_main_rels.extend_from_slice(&opc::rel_xml(
                        rid,
                        opc::REL_IMAGE,
                        &opc::relative(&main_name, &f.name),
                    ));
                } else if i == 0 || !hdr.iter().any(|(h, _)| *h == p) {
                    let owner = &t.parts[p].0;
                    rels_for.entry(p).or_default().extend_from_slice(&opc::rel_xml(
                        rid,
                        opc::REL_IMAGE,
                        &opc::relative(owner, &f.name),
                    ));
                }
            }
        }
        let (mut out, last, seen) =
            docx_copy(src, &toks, (bo, content_end), &w, i, &maps, &mut ids, &mut docpr, &mut sdtid, &bm_names);
        let fs = final_sect.map(|(a, b)| &src[a..b]);
        if i + 1 < n {
            if let Some(fs) = fs {
                let sect = rewrite_sectpr(fs, &w, i >= 1 && !seen, &maps.hmap);
                let ppr_o = {
                    let mut v = b"<".to_vec();
                    v.extend_from_slice(&qn(&w, "pPr"));
                    v.push(b'>');
                    v
                };
                let ppr_c = {
                    let mut v = b"</".to_vec();
                    v.extend_from_slice(&qn(&w, "pPr"));
                    v.push(b'>');
                    v
                };
                let wrapped = [ppr_o.as_slice(), &sect, &ppr_c].concat();
                match last {
                    Some(TopP { empty: Some((a, b)), .. }) => {
                        let mut p = b"<".to_vec();
                        p.extend_from_slice(&qn(&w, "p"));
                        p.push(b'>');
                        p.extend_from_slice(&wrapped);
                        p.extend_from_slice(b"</");
                        p.extend_from_slice(&qn(&w, "p"));
                        p.push(b'>');
                        out.splice(a..b, p);
                    }
                    Some(tp) => match (tp.ppr_change, tp.ppr_close) {
                        (Some(at), _) | (None, Some(at)) => {
                            out.splice(at..at, sect);
                        }
                        (None, None) => {
                            out.splice(tp.open_end..tp.open_end, wrapped);
                        }
                    },
                    None => {
                        out.push(b'<');
                        out.extend_from_slice(&qn(&w, "p"));
                        out.push(b'>');
                        out.extend_from_slice(&wrapped);
                        out.extend_from_slice(b"</");
                        out.extend_from_slice(&qn(&w, "p"));
                        out.push(b'>');
                    }
                }
            }
            body.extend_from_slice(&out);
        } else {
            body.extend_from_slice(&out);
            if let Some(fs) = fs {
                body.extend_from_slice(&rewrite_sectpr(fs, &w, i >= 1 && !seen, &maps.hmap));
            }
        }
    }
    let (prefix, suffix) = prefix_suffix.unwrap_or_default();
    let mut doc = prefix;
    doc.extend_from_slice(&body);
    doc.extend_from_slice(&suffix);

    // assemble
    let np = t.parts.len();
    let mut cur: Vec<Option<Vec<u8>>> = (0..np).map(|i| base_bytes(t, i).map(<[u8]>::to_vec)).collect();
    for (pi, b) in hdr_bytes {
        cur[pi] = Some(b);
    }
    // shared parts with plans but not per person (notes), rendered for the first person
    for (pi, r) in copies[0].rendered.iter().enumerate() {
        if let Some(b) = r {
            if pi != m && cur[pi].is_some() && !hdr.iter().any(|(h, _)| *h == pi) {
                cur[pi] = Some(b.clone());
            }
        }
    }
    cur[m] = Some(doc);
    for (pi, extra_notes, local) in [(fn_part, &fn_extra, "footnotes"), (en_part, &en_extra, "endnotes")] {
        let _ = local;
        if let Some(pi) = pi {
            if let Some(b) = &cur[pi] {
                cur[pi] = Some(opc::insert_before_root_end(b, extra_notes));
            }
        }
    }
    if let (Some(pi), Some(at)) = (num_part, num_insert_at) {
        if !new_nums.is_empty() {
            if let Some(b) = &cur[pi] {
                let mut nb = b[..at as usize].to_vec();
                nb.extend_from_slice(&new_nums);
                nb.extend_from_slice(&b[at as usize..]);
                cur[pi] = Some(nb);
            }
        }
    }
    // template pictures no longer referenced in the main part
    let mut orphans: Vec<String> = Vec::new();
    if let Some(ri) = mri {
        let mut spans = Vec::new();
        for p in &t.pics {
            let Pic::Docx(d) = p else { continue };
            if d.part as usize != m {
                continue;
            }
            let needle = format!("\"{}\"", d.rid);
            if cur[m].as_ref().is_some_and(|b| find_bytes(b, needle.as_bytes())) {
                continue;
            }
            if let Some(r) = main_rels.iter().find(|r| r.id == d.rid && !r.external) {
                if !spans.contains(&r.span) {
                    spans.push(r.span);
                    orphans.push(opc::resolve(&main_name, &r.target));
                }
            }
        }
        if let Some(b) = &cur[ri] {
            let mut nb = if spans.is_empty() { b.clone() } else { opc::remove_spans(b, &mut spans) };
            nb = opc::insert_before_root_end(&nb, &new_main_rels);
            cur[ri] = Some(nb);
        }
    } else if !new_main_rels.is_empty() {
        extra.push((opc::rels_name(&main_name), opc::insert_before_root_end(opc::EMPTY_RELS, &new_main_rels)));
    }
    for (p, items) in rels_for {
        let rn = opc::rels_name(&t.parts[p].0);
        match idx(&rn) {
            Some(ri) => {
                if let Some(b) = &cur[ri] {
                    cur[ri] = Some(opc::insert_before_root_end(b, &items));
                }
            }
            None => extra.push((rn, opc::insert_before_root_end(opc::EMPTY_RELS, &items))),
        }
    }
    for o in orphans {
        let still = t.parts.iter().enumerate().any(|(i, (k, _))| {
            k.ends_with(".rels")
                && cur[i].as_ref().is_some_and(|b| {
                    let owner = fill::rels_owner(k);
                    opc::read_rels(b)
                        .iter()
                        .any(|r| !r.external && opc::resolve(&owner, &r.target).eq_ignore_ascii_case(&o))
                })
        }) || extra.iter().any(|(k, b)| {
            k.ends_with(".rels") && {
                let owner = fill::rels_owner(k);
                opc::read_rels(b)
                    .iter()
                    .any(|r| !r.external && opc::resolve(&owner, &r.target).eq_ignore_ascii_case(&o))
            }
        });
        if !still {
            if let Some(i) = idx(&o) {
                cur[i] = None;
            }
        }
    }
    if let Some(ci) = idx("[Content_Types].xml") {
        if let Some(b) = &cur[ci] {
            let mut add = Vec::new();
            for (e, mime) in new_exts {
                if !types.has_default(e) {
                    add.extend_from_slice(&opc::default_xml(e, mime));
                }
            }
            add.extend_from_slice(&new_overrides);
            cur[ci] = Some(opc::insert_before_root_end(b, &add));
        }
    }
    let mut out: Parts = Vec::with_capacity(np + extra.len());
    for (i, b) in cur.into_iter().enumerate() {
        if let Some(b) = b {
            out.push((t.parts[i].0.clone(), b));
        }
    }
    out.extend(extra);
    out
}

const HWPX_NOT_IDS: &[&[u8]] = &[b"p", b"subList", b"secPr", b"colPr"];

#[allow(clippy::too_many_arguments)]
fn hwpx_copy(
    src: &[u8],
    toks: &[Token],
    range: (usize, usize),
    hp: &[u8],
    i: usize,
    single: bool,
    first_section: bool,
    fresh: &mut Fresh,
) -> Vec<u8> {
    let ends = ends_of(toks);
    // page numbers restart for each person: a new-number control in the
    // first run (one section), or the section's own start number (several)
    let mut newnum = i >= 1 && single;
    let restart_sec = i >= 1 && !single && first_section;
    let mut out = Vec::with_capacity(range.1 - range.0 + 64);
    let mut idmap: BTreeMap<String, String> = BTreeMap::new();
    let mut instmap: BTreeMap<String, String> = BTreeMap::new();
    let mut depth = 0usize;
    let mut first_p = true;
    let first = toks.partition_point(|t| (t.start as usize) < range.0);
    let mut k = first;
    while k < toks.len() && (toks[k].start as usize) < range.1 {
        let tk = &toks[k];
        match tk.kind {
            TK::Start | TK::Empty => {
                let name = tk.name(src);
                let local = xml::local_name(name);
                let mine = xml::prefix(name) == hp;
                if i >= 1 && single && mine && local == b"secPr" {
                    k = ends[k] as usize + 1;
                    continue;
                }
                let top_p = depth == 0 && mine && local == b"p";
                let first_run = newnum && depth == 1 && mine && local == b"run";
                let new = if i >= 1 {
                    let skip_id = mine && HWPX_NOT_IDS.contains(&local);
                    let set_break = top_p && first_p && single;
                    let start_num = restart_sec && mine && local == b"startNum";
                    rebuild(src, tk, &mut |n, v| {
                        if set_break && n == b"pageBreak" {
                            return AttrEdit::Set("1".to_string());
                        }
                        if start_num && n == b"page" && v == "0" {
                            return AttrEdit::Set("1".to_string());
                        }
                        if !mine || v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
                            return AttrEdit::Keep;
                        }
                        if (n == b"id" && !skip_id) || n == b"beginIDRef" {
                            let nv = idmap.entry(v.to_string()).or_insert_with(|| fresh.take().to_string()).clone();
                            return AttrEdit::Set(nv);
                        }
                        if n == b"instid" {
                            let nv = instmap.entry(v.to_string()).or_insert_with(|| fresh.take().to_string()).clone();
                            return AttrEdit::Set(nv);
                        }
                        AttrEdit::Keep
                    })
                } else {
                    None
                };
                if top_p {
                    first_p = false;
                }
                let tag = match &new {
                    Some(b) => b.as_slice(),
                    None => tk.bytes(src),
                };
                if first_run {
                    newnum = false;
                    let mut ctrl = Vec::new();
                    for (pre, l) in
                        [(&b"<"[..], "ctrl>"), (b"<", "newNum num=\"1\" numType=\"PAGE\"/>"), (b"</", "ctrl>")]
                    {
                        ctrl.extend_from_slice(pre);
                        ctrl.extend_from_slice(&qn(hp, l));
                    }
                    if tk.kind == TK::Empty {
                        out.extend_from_slice(&tag[..tag.len() - 2]);
                        out.push(b'>');
                        out.extend_from_slice(&ctrl);
                        out.extend_from_slice(b"</");
                        out.extend_from_slice(name);
                        out.push(b'>');
                    } else {
                        out.extend_from_slice(tag);
                        out.extend_from_slice(&ctrl);
                    }
                } else {
                    out.extend_from_slice(tag);
                }
                if tk.kind == TK::Start {
                    depth += 1;
                }
            }
            TK::End => {
                depth = depth.saturating_sub(1);
                out.extend_from_slice(tk.bytes(src));
            }
            _ => out.extend_from_slice(tk.bytes(src)),
        }
        k += 1;
    }
    out
}

fn hwpx(t: &Template, copies: &[Copy]) -> Parts {
    let n = copies.len();
    let idx = |name: &str| t.parts.iter().position(|(k, _)| k.eq_ignore_ascii_case(name));
    let single = t.bodies.len() == 1;
    // ids in use
    let mut taken = Vec::new();
    for &s in &t.bodies {
        let src = &t.parts[s].1;
        if let Ok(toks) = xml::tokenize(src) {
            for tk in &toks {
                if tk.is_open() {
                    for a in [&b"id"[..], b"instid"] {
                        if let Some(v) = xml::attr_str(src, tk, a).and_then(|v| v.parse::<u64>().ok()) {
                            taken.push(v);
                        }
                    }
                }
            }
        }
    }
    let mut fresh = Fresh::new(1_000_000, taken);
    let np = t.parts.len();
    let mut cur: Vec<Option<Vec<u8>>> = (0..np).map(|i| base_bytes(t, i).map(<[u8]>::to_vec)).collect();
    let mut extra: Parts = Vec::new();
    let mut new_sections: Vec<String> = Vec::new();
    for (i, c) in copies.iter().enumerate() {
        for (k, &s) in t.bodies.iter().enumerate() {
            let src = part_bytes(t, c, s).unwrap_or(&t.parts[s].1);
            let Ok(toks) = xml::tokenize(src) else { continue };
            let hp = xml::Prefixes::collect(src, &toks).find(crate::hwpx::HP_URIS, b"hp");
            let Some(ri) = toks.iter().position(|x| x.kind == TK::Start) else { continue };
            let re = ends_of(&toks)[ri] as usize;
            let range = (toks[ri].end as usize, toks[re].start as usize);
            let body = hwpx_copy(src, &toks, range, &hp, i, single, k == 0, &mut fresh);
            if single {
                match &mut cur[s] {
                    Some(b) if i > 0 => {
                        // append before the root end tag
                        let at = b.len() - (src.len() - range.1);
                        b.splice(at..at, body);
                    }
                    _ => {
                        let mut b = src[..range.0].to_vec();
                        b.extend_from_slice(&body);
                        b.extend_from_slice(&src[range.1..]);
                        cur[s] = Some(b);
                    }
                }
            } else if i == 0 {
                let mut b = src[..range.0].to_vec();
                b.extend_from_slice(&body);
                b.extend_from_slice(&src[range.1..]);
                cur[s] = Some(b);
            } else {
                let j = i * t.bodies.len() + k;
                let mut name = format!("Contents/section{j}.xml");
                while idx(&name).is_some() {
                    name = format!("Contents/section{j}_{i}.xml");
                }
                let mut b = src[..range.0].to_vec();
                b.extend_from_slice(&body);
                b.extend_from_slice(&src[range.1..]);
                extra.push((name.clone(), b));
                new_sections.push(name);
            }
        }
        for f in &c.set.files {
            extra.push((f.name.clone(), f.bytes.clone()));
        }
    }
    // manifest
    if let Some(ci) = idx("Contents/content.hpf") {
        if let Some(src) = cur[ci].clone() {
            let (have, pfx) = opc::read_items(&src);
            let mut items = String::new();
            for c in copies {
                for f in &c.set.files {
                    if let Some((_, id)) = f.ids.first() {
                        let mut a = Vec::new();
                        xml::escape_attr_into(&mut a, id);
                        let mut h = Vec::new();
                        xml::escape_attr_into(&mut h, &f.name);
                        items.push_str(&format!(
                            "<{pfx}:item id=\"{}\" href=\"{}\" media-type=\"{}\" isEmbeded=\"1\"/>",
                            String::from_utf8_lossy(&a),
                            String::from_utf8_lossy(&h),
                            f.fmt.hwpx().1
                        ));
                    }
                }
            }
            let mut spine = String::new();
            for (k, s) in new_sections.iter().enumerate() {
                let mut id = format!("section{}", t.bodies.len() + k);
                while have.iter().any(|it| it.id == id) {
                    id.push('_');
                }
                items.push_str(&format!("<{pfx}:item id=\"{id}\" href=\"{s}\" media-type=\"application/xml\"/>"));
                spine.push_str(&format!("<{pfx}:itemref idref=\"{id}\" linear=\"yes\"/>"));
            }
            // template pictures no longer referenced anywhere
            let mut spans = Vec::new();
            for p in &t.pics {
                let Pic::Hwpx(h) = p else { continue };
                let needle = format!("binaryItemIDRef=\"{}\"", h.item);
                let refd = cur.iter().enumerate().any(|(j, b)| {
                    (t.bodies.contains(&j) || t.parts[j].0 == "Contents/header.xml")
                        && b.as_ref().is_some_and(|b| find_bytes(b, needle.as_bytes()))
                }) || extra
                    .iter()
                    .any(|(k, b)| k.starts_with("Contents/section") && find_bytes(b, needle.as_bytes()));
                if !refd {
                    if let Some(it) = have.iter().find(|it| it.id == h.item) {
                        if !spans.contains(&it.span) {
                            spans.push(it.span);
                            if let Some(bi) = idx(&it.href) {
                                cur[bi] = None;
                            }
                        }
                    }
                }
            }
            let mut b = if spans.is_empty() { src } else { opc::remove_spans(&src, &mut spans) };
            b = opc::insert_into(&b, b"manifest", items.as_bytes());
            b = opc::insert_into(&b, b"spine", spine.as_bytes());
            cur[ci] = Some(b);
        }
    }
    if !single {
        if let Some(hi) = idx("Contents/header.xml") {
            if let Some(b) = &cur[hi] {
                if let Ok(toks) = xml::tokenize(b) {
                    if let Some(root) = toks.iter().find(|x| x.is_open()) {
                        let total = (t.bodies.len() * n).to_string();
                        if xml::attr(b, root, b"secCnt").is_some() {
                            let mut nb = b[..root.start as usize].to_vec();
                            opc::set_attr(b, root, b"secCnt", &total, &mut nb);
                            nb.extend_from_slice(&b[root.end as usize..]);
                            cur[hi] = Some(nb);
                        }
                    }
                }
            }
        }
    }
    if let Some(pi) = idx("Preview/PrvText.txt") {
        let mut text = String::new();
        for &s in &t.bodies {
            if let Some(b) = &cur[s] {
                let left = 1000usize.saturating_sub(text.chars().count());
                if left == 0 {
                    break;
                }
                text.push_str(&crate::hwpx::preview_text(b, left));
            }
        }
        cur[pi] = Some(fill::encode_preview(&t.parts[pi].1, &text));
    }
    let mut out: Parts = Vec::with_capacity(np + extra.len());
    for (i, b) in cur.into_iter().enumerate() {
        if let Some(b) = b {
            out.push((t.parts[i].0.clone(), b));
        }
    }
    let _ = vec![0u8; 0];
    out.extend(extra);
    out
}
