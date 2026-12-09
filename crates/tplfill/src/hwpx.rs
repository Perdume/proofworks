//! Reading a Hangul section (`Contents/section*.xml`) for placeholders:
//! `{{key}}` across runs, click-here fields (누름틀) and mail-merge fields by
//! name, and pictures by their description (`hp:shapeComment`).

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::docx::ParaSlot;
use crate::plan::{Edit, Rep, Show};
use crate::scan::{BAR, Cell, Found, Para, brace_marker};
use crate::xml::{self, Kind as TK, Prefixes, Token};
use crate::{PlaceholderKind, Warning};

pub const HP_URIS: &[&[u8]] =
    &[b"http://www.hancom.co.kr/hwpml/2011/paragraph", b"http://www.hancom.co.kr/hwpml/2016/paragraph"];
pub const HC_URIS: &[&[u8]] = &[b"http://www.hancom.co.kr/hwpml/2011/core"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum E {
    P,
    Run,
    T,
    Ctrl,
    FieldBegin,
    FieldEnd,
    StringParam,
    LineBreak,
    Tab,
    SpaceLike,
    Transparent,
    DeleteBegin,
    DeleteEnd,
    LineSeg,
    Pic,
    ShapeComment,
    Img,
    ImgClip,
    ImgDim,
    Sz,
    OrgSz,
    Other,
}

fn classify(name: &[u8], hp: &[u8], hc: &[u8]) -> E {
    let pfx = xml::prefix(name);
    let local = xml::local_name(name);
    if pfx == hc {
        return if local == b"img" { E::Img } else { E::Other };
    }
    if pfx != hp && !(pfx.starts_with(b"hp") && pfx.len() <= 4) {
        return E::Other;
    }
    match local {
        b"p" => E::P,
        b"run" => E::Run,
        b"t" => E::T,
        b"ctrl" => E::Ctrl,
        b"fieldBegin" => E::FieldBegin,
        b"fieldEnd" => E::FieldEnd,
        b"stringParam" => E::StringParam,
        b"lineBreak" => E::LineBreak,
        b"tab" => E::Tab,
        b"nbSpace" | b"fwSpace" | b"hyphen" => E::SpaceLike,
        b"markpenBegin" | b"markpenEnd" | b"titleMark" | b"insertBegin" | b"insertEnd" => E::Transparent,
        b"deleteBegin" => E::DeleteBegin,
        b"deleteEnd" => E::DeleteEnd,
        b"linesegarray" => E::LineSeg,
        b"pic" => E::Pic,
        b"shapeComment" => E::ShapeComment,
        b"imgClip" => E::ImgClip,
        b"imgDim" => E::ImgDim,
        b"sz" => E::Sz,
        b"orgSz" => E::OrgSz,
        _ => E::Other,
    }
}

/// A picture slot in a Hangul section.
#[derive(Clone, Debug)]
pub struct HwpxPic {
    pub key: String,
    pub part: u32,
    /// `binaryItemIDRef` of the template picture.
    pub item: String,
    /// Frame size (HWPUNIT).
    pub w: u64,
    pub h: u64,
}

pub struct HwpxPart {
    pub edits: Vec<Edit>,
    pub pics: Vec<HwpxPic>,
}

struct FieldCtx {
    id: String,
    click: bool,
    name: String,
    direction: String,
    para: u32,
    mark: Option<usize>,
    ctrl_depth: usize,
    insert_at: Option<u32>,
    elems: Vec<(u32, u32, bool)>,
}

struct PicCtx {
    key: Option<String>,
    img: Option<(u32, u32)>,
    item: String,
    clip: Option<(u32, u32)>,
    dim: Option<(u32, u32)>,
    sz: (u64, u64),
    org: (u64, u64),
    /// The comment with `{{key}}` written as `key`, for the filled file.
    marker: Option<Edit>,
}

/// Reads `Direction:wstring:N:text` out of a click-here `Command` string.
pub fn direction_from_command(cmd: &str) -> Option<String> {
    let p = cmd.find("Direction:wstring:")?;
    let rest = &cmd[p + "Direction:wstring:".len()..];
    let colon = rest.find(':')?;
    let n: usize = rest[..colon].trim().parse().ok()?;
    let text = &rest[colon + 1..];
    // n counts UTF-16 units
    let mut units = 0usize;
    let mut end = 0usize;
    for (i, c) in text.char_indices() {
        if units >= n {
            break;
        }
        units += c.len_utf16();
        end = i + c.len_utf8();
    }
    let d = text[..end].trim().to_string();
    if d.is_empty() { None } else { Some(d) }
}

pub fn scan(
    src: &[u8],
    toks: &[Token],
    part: u32,
    part_name: &str,
    found: &mut Found,
    warnings: &mut Vec<Warning>,
) -> HwpxPart {
    let pf = Prefixes::collect(src, toks);
    let hp = pf.find(HP_URIS, b"hp");
    let hc = pf.find(HC_URIS, b"hc");
    let ends = xml::match_ends(toks);
    let mut edits = Vec::new();
    let mut pics = Vec::new();
    let mut stack: Vec<(E, u32)> = Vec::new();
    // (serial, paragraph, linesegarray span)
    let mut paras: Vec<ParaSlot> = Vec::new();
    let mut serial = 0u32;
    let mut fields: Vec<FieldCtx> = Vec::new();
    let mut picst: Vec<PicCtx> = Vec::new();
    let mut deleted = 0u32;
    let mut in_t = false;
    let mut t_owner: Option<usize> = None; // index into fields of the click field owning this hp:t
    let mut param: Option<(usize, bool)> = None; // (field index, is direction param)
    let mut param_text = String::new();
    let mut comment: Option<String> = None;

    for (ti, t) in toks.iter().enumerate() {
        match t.kind {
            TK::Text | TK::CData => {
                let (a, b) = t.inner();
                if in_t && t_owner.is_none() && deleted == 0 {
                    if let Some((_, p, _)) = paras.last_mut() {
                        let cell = p.cells.len() as u32;
                        p.cells.push(Cell { insert_at: 0, preserve: true });
                        p.push_text(src, a, b, cell, t.kind == TK::CData);
                    }
                } else if param.is_some() {
                    param_text.push_str(&xml::decode(&src[a as usize..b as usize]));
                } else if let Some(c) = comment.as_mut() {
                    c.push_str(&xml::decode(&src[a as usize..b as usize]));
                }
            }
            TK::Other => {}
            TK::Start | TK::Empty => {
                let e = classify(t.name(src), &hp, &hc);
                let parent = stack.last().map(|x| x.0);
                let span = (t.start, toks[ends[ti] as usize].end);
                if parent == Some(E::Run) && !matches!(e, E::T) {
                    if let Some((_, p, _)) = paras.last_mut() {
                        p.push_bar(BAR);
                    }
                }
                if in_t && t_owner.is_none() {
                    if let Some((_, p, _)) = paras.last_mut() {
                        match e {
                            E::LineBreak => p.push_bar('\n'),
                            E::Tab => p.push_bar('\t'),
                            E::SpaceLike => p.push_bar(BAR),
                            _ => {}
                        }
                    }
                }
                match e {
                    E::P => {
                        serial += 1;
                        paras.push((serial, Para::default(), None));
                    }
                    E::LineSeg if parent == Some(E::P) => {
                        if let Some(p) = paras.last_mut() {
                            p.2 = Some(span);
                        }
                    }
                    E::T => {
                        let cur = paras.last().map_or(0, |p| p.0);
                        let owner = fields.iter().rposition(|f| f.click && f.para == cur);
                        if let Some(fi) = owner {
                            if t.kind == TK::Empty {
                                fields[fi].elems.push((t.start, t.end, true));
                            } else {
                                let close = toks[ends[ti] as usize].start;
                                fields[fi].elems.push((t.end, close, false));
                            }
                        }
                        if t.kind == TK::Start {
                            in_t = true;
                            t_owner = owner;
                        }
                    }
                    E::DeleteBegin => deleted += 1,
                    E::DeleteEnd => deleted = deleted.saturating_sub(1),
                    E::FieldBegin => {
                        let ty = xml::attr_str(src, t, b"type").unwrap_or_default();
                        let click = ty == "CLICK_HERE" || ty == "MAILMERGE";
                        let cur = paras.last().map_or(u32::MAX, |p| p.0);
                        let mark = if click { paras.last_mut().map(|(_, p, _)| p.push_mark()) } else { None };
                        fields.push(FieldCtx {
                            id: xml::attr_str(src, t, b"id").unwrap_or_default(),
                            click,
                            name: xml::attr_str(src, t, b"name").unwrap_or_default().trim().to_string(),
                            direction: String::new(),
                            para: cur,
                            mark,
                            ctrl_depth: stack.iter().filter(|x| x.0 == E::Ctrl).count(),
                            insert_at: None,
                            elems: Vec::new(),
                        });
                    }
                    E::StringParam => {
                        if let Some(fi) = fields.len().checked_sub(1) {
                            if stack.iter().any(|x| x.0 == E::FieldBegin) && t.kind == TK::Start {
                                let nm = xml::attr_str(src, t, b"name").unwrap_or_default();
                                if nm == "Direction" || nm == "Command" {
                                    param = Some((fi, nm == "Direction"));
                                    param_text.clear();
                                }
                            }
                        }
                    }
                    E::FieldEnd => {
                        let r = xml::attr_str(src, t, b"beginIDRef").unwrap_or_default();
                        if let Some(fi) = fields.iter().rposition(|f| f.id == r) {
                            let f = fields.remove(fi);
                            finish_click(f, &hp, &mut paras, part, found, &mut edits, warnings, part_name);
                            fields.truncate(fi);
                        }
                    }
                    E::Pic if t.kind == TK::Start => picst.push(PicCtx {
                        key: None,
                        img: None,
                        item: String::new(),
                        clip: None,
                        dim: None,
                        sz: (0, 0),
                        org: (0, 0),
                        marker: None,
                    }),
                    E::ShapeComment if t.kind == TK::Start && !picst.is_empty() => comment = Some(String::new()),
                    E::Img => {
                        if let Some(p) = picst.last_mut() {
                            if p.img.is_none() {
                                p.img = Some((t.start, t.end));
                                p.item = xml::attr_str(src, t, b"binaryItemIDRef").unwrap_or_default();
                            }
                        }
                    }
                    E::ImgClip => {
                        if let Some(p) = picst.last_mut() {
                            p.clip.get_or_insert((t.start, span.1));
                        }
                    }
                    E::ImgDim => {
                        if let Some(p) = picst.last_mut() {
                            p.dim.get_or_insert((t.start, span.1));
                        }
                    }
                    E::Sz | E::OrgSz if parent == Some(E::Pic) => {
                        if let Some(p) = picst.last_mut() {
                            let w = xml::attr_str(src, t, b"width").and_then(|v| v.parse().ok()).unwrap_or(0);
                            let h = xml::attr_str(src, t, b"height").and_then(|v| v.parse().ok()).unwrap_or(0);
                            if e == E::Sz { p.sz = (w, h) } else { p.org = (w, h) }
                        }
                    }
                    _ => {}
                }
                if t.kind == TK::Start {
                    stack.push((e, ti as u32));
                }
            }
            TK::End => {
                let Some((e, open)) = stack.pop() else { continue };
                match e {
                    E::T => {
                        in_t = false;
                        t_owner = None;
                    }
                    E::StringParam => {
                        if let Some((fi, is_dir)) = param.take() {
                            if let Some(f) = fields.get_mut(fi) {
                                if is_dir {
                                    if !param_text.trim().is_empty() {
                                        f.direction = param_text.trim().to_string();
                                    }
                                } else if f.direction.is_empty() {
                                    if let Some(d) = direction_from_command(&param_text) {
                                        f.direction = d;
                                    }
                                }
                            }
                        }
                    }
                    E::Ctrl => {
                        let depth = stack.iter().filter(|x| x.0 == E::Ctrl).count();
                        for f in fields.iter_mut() {
                            if f.click && f.insert_at.is_none() && f.ctrl_depth == depth + 1 {
                                f.insert_at = Some(t.end);
                            }
                        }
                    }
                    E::ShapeComment => {
                        if let (Some(c), Some(p)) = (comment.take(), picst.last_mut()) {
                            if p.key.is_none() {
                                if let Some((k, nc)) = brace_marker(&c) {
                                    let mut out = Vec::new();
                                    xml::escape_into(&mut out, &nc);
                                    let a = toks[open as usize].end;
                                    p.marker = Some(Edit { start: a, end: t.start, rep: Rep::Gen(out.into()) });
                                    p.key = Some(k);
                                }
                            }
                        }
                    }
                    E::Pic => {
                        if let Some(p) = picst.pop() {
                            if let (Some(key), Some(img)) = (p.key, p.img) {
                                let id = pics.len() as u32;
                                let (w, h) = if p.sz.0 > 0 && p.sz.1 > 0 { p.sz } else { p.org };
                                pics.push(HwpxPic { key, part, item: p.item, w, h });
                                edits.push(Edit { start: img.0, end: img.1, rep: Rep::Pic(id, 0) });
                                if let Some(c) = p.clip {
                                    edits.push(Edit { start: c.0, end: c.1, rep: Rep::Pic(id, 1) });
                                }
                                if let Some(d) = p.dim {
                                    edits.push(Edit { start: d.0, end: d.1, rep: Rep::Pic(id, 2) });
                                }
                                edits.extend(p.marker);
                            }
                        }
                    }
                    E::P => {
                        // a click field left open at the end of its paragraph is not filled
                        let cur = paras.last().map_or(0, |p| p.0);
                        while fields.last().is_some_and(|f| f.para == cur && f.click) {
                            fields.pop();
                            warnings.push(Warning::new(part_name, "click-here field without its end left as is"));
                        }
                        if let Some((_, p, ls)) = paras.pop() {
                            let had = found.close_para(&p, part, &mut edits, b"");
                            if had {
                                if let Some(ls) = ls {
                                    edits.push(Edit { start: ls.0, end: ls.1, rep: Rep::Gen(Vec::new().into()) });
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    HwpxPart { edits, pics }
}

#[allow(clippy::too_many_arguments)]
fn finish_click(
    f: FieldCtx,
    hp: &[u8],
    paras: &mut [ParaSlot],
    part: u32,
    found: &mut Found,
    edits: &mut Vec<Edit>,
    warnings: &mut Vec<Warning>,
    part_name: &str,
) {
    if !f.click {
        return;
    }
    let key = if !f.name.is_empty() { f.name.clone() } else { f.direction.clone() };
    let Some((_, p, _)) = paras.iter_mut().rev().find(|p| p.0 == f.para) else { return };
    if key.is_empty() {
        warnings.push(Warning::new(part_name, "click-here field without a name or guide text left as is"));
        return;
    }
    let id = found.hole(vec![key], String::new(), PlaceholderKind::ClickHere, part);
    let q = |close: bool| {
        let mut v: Vec<u8> = if close { b"</".to_vec() } else { b"<".to_vec() };
        if !hp.is_empty() {
            v.extend_from_slice(hp);
            v.push(b':');
        }
        v.extend_from_slice(b"t>");
        v.into_boxed_slice()
    };
    if let Some(m) = f.mark {
        if let Some(c) = p.chars.get_mut(m) {
            c.s = id;
        }
    }
    let mut first = true;
    for &(a, b, empty) in &f.elems {
        if empty {
            if first {
                edits.push(Edit { start: a, end: b, rep: Rep::Hole(id, Show::Wrap(q(false), q(true))) });
                first = false;
            }
            continue;
        }
        edits.push(Edit { start: a, end: b, rep: Rep::Hole(id, if first { Show::Value } else { Show::Empty }) });
        first = false;
    }
    if first {
        if let Some(at) = f.insert_at {
            edits.push(Edit { start: at, end: at, rep: Rep::Hole(id, Show::Wrap(q(false), q(true))) });
        }
    }
}

/// The text Hangul shows as a file preview (`Preview/PrvText.txt`): body
/// paragraphs on lines (CR LF), table cells and shape text in `<...>`,
/// headers, footers and notes left out; at most `limit` characters.
pub fn preview_text(src: &[u8], limit: usize) -> String {
    let mut out = String::new();
    let Ok(toks) = xml::tokenize(src) else { return out };
    let pf = Prefixes::collect(src, &toks);
    let hp = pf.find(HP_URIS, b"hp");
    let mut count = 0usize;
    let mut depth_p = 0usize;
    let mut skip = 0usize;
    let mut in_t = 0usize;
    let push = |s: &str, out: &mut String, count: &mut usize| {
        for c in s.chars() {
            if *count >= limit {
                return;
            }
            out.push(c);
            *count += 1;
        }
    };
    for t in &toks {
        if count >= limit {
            break;
        }
        let name = t.name(src);
        let mine = xml::prefix(name) == hp.as_slice();
        let local = xml::local_name(name);
        match t.kind {
            TK::Start | TK::Empty if mine => {
                let open = t.kind == TK::Start;
                match local {
                    b"header" | b"footer" | b"footNote" | b"endNote" | b"caption" | b"secPr" if open => skip += 1,
                    b"p" if open => depth_p += 1,
                    b"t" if open => in_t += 1,
                    b"lineBreak" if skip == 0 && in_t > 0 => push("\r\n", &mut out, &mut count),
                    b"tab" if skip == 0 && in_t > 0 => push("\t", &mut out, &mut count),
                    b"tc" | b"drawText" if open && skip == 0 => push("<", &mut out, &mut count),
                    _ => {}
                }
            }
            TK::End if mine => match local {
                b"header" | b"footer" | b"footNote" | b"endNote" | b"caption" | b"secPr" => {
                    skip = skip.saturating_sub(1)
                }
                b"t" => in_t = in_t.saturating_sub(1),
                b"tc" | b"drawText" if skip == 0 => push(">", &mut out, &mut count),
                b"p" => {
                    depth_p = depth_p.saturating_sub(1);
                    if depth_p == 0 && skip == 0 {
                        push("\r\n", &mut out, &mut count);
                    }
                }
                _ => {}
            },
            TK::Text | TK::CData if in_t > 0 && skip == 0 => {
                let (a, b) = t.inner();
                let s = if t.kind == TK::CData {
                    String::from_utf8_lossy(&src[a as usize..b as usize]).to_string()
                } else {
                    xml::decode(&src[a as usize..b as usize])
                };
                push(&s, &mut out, &mut count);
            }
            _ => {}
        }
    }
    out
}
