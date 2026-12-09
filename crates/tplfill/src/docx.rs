//! Reading a WordprocessingML part (`document.xml`, headers, footers, notes)
//! for placeholders: `{{key}}` across runs, MERGEFIELD (simple and complex),
//! content controls by tag or title, and pictures by alternative text.

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::plan::{Edit, Rep, Show};
use crate::scan::{BAR, Cell, Found, Para, brace_marker};
use crate::xml::{self, Kind as TK, Prefixes, Token};
use crate::{Case, PlaceholderKind, Warning};

pub const W_URIS: &[&[u8]] = &[
    b"http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    b"http://purl.oclc.org/ooxml/wordprocessingml/main",
];
pub const R_URIS: &[&[u8]] = &[
    b"http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    b"http://purl.oclc.org/ooxml/officeDocument/relationships",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum E {
    P,
    R,
    T,
    DelText,
    InstrText,
    FldChar,
    FldSimple,
    Sdt,
    SdtPr,
    SdtContent,
    Tag,
    Alias,
    ShowingPlcHdr,
    DataBinding,
    Picture,
    Excl,
    RPr,
    PPr,
    Del,
    Tab,
    Br,
    Transparent,
    Drawing,
    Tbl,
    Tr,
    Tc,
    Container,
    DocPr,
    Blip,
    SrcRect,
    Extent,
    OtherW,
    Other,
}

fn classify(name: &[u8], w: &[u8]) -> E {
    let pfx = xml::prefix(name);
    let local = xml::local_name(name);
    if pfx == w {
        return match local {
            b"p" => E::P,
            b"r" => E::R,
            b"t" => E::T,
            b"delText" | b"delInstrText" => E::DelText,
            b"instrText" => E::InstrText,
            b"fldChar" => E::FldChar,
            b"fldSimple" => E::FldSimple,
            b"sdt" => E::Sdt,
            b"sdtPr" => E::SdtPr,
            b"sdtContent" => E::SdtContent,
            b"tag" => E::Tag,
            b"alias" => E::Alias,
            b"showingPlcHdr" => E::ShowingPlcHdr,
            b"dataBinding" => E::DataBinding,
            b"picture" => E::Picture,
            b"docPartObj" | b"docPartList" | b"citation" | b"bibliography" | b"equation" | b"group" => E::Excl,
            b"rPr" => E::RPr,
            b"pPr" => E::PPr,
            b"del" | b"moveFrom" => E::Del,
            b"tab" | b"ptab" => E::Tab,
            b"br" | b"cr" => E::Br,
            b"lastRenderedPageBreak" | b"commentReference" | b"annotationRef" => E::Transparent,
            b"drawing" | b"pict" | b"object" => E::Drawing,
            b"tbl" => E::Tbl,
            b"tr" => E::Tr,
            b"tc" => E::Tc,
            b"body" | b"txbxContent" | b"hdr" | b"ftr" | b"footnote" | b"endnote" | b"comment" | b"docPartBody" => {
                E::Container
            }
            _ => E::OtherW,
        };
    }
    match local {
        b"docPr" | b"cNvPr" => E::DocPr,
        b"blip" => E::Blip,
        b"srcRect" => E::SrcRect,
        b"extent" => E::Extent,
        b"checkbox" => E::Excl,
        _ => E::Other,
    }
}

/// A parsed MERGEFIELD instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeDef {
    pub key: String,
    pub spec: String,
    pub before: String,
    pub after: String,
    pub case: Case,
}

fn field_words(instr: &str) -> Vec<String> {
    let mut out = Vec::new();
    let cs: Vec<char> = instr.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_whitespace() {
            i += 1;
            continue;
        }
        let mut w = String::new();
        if cs[i] == '"' || cs[i] == '“' || cs[i] == '”' {
            i += 1;
            while i < cs.len() && cs[i] != '"' && cs[i] != '”' && cs[i] != '“' {
                if cs[i] == '\\' && i + 1 < cs.len() && (cs[i + 1] == '"' || cs[i + 1] == '\\') {
                    i += 1;
                }
                w.push(cs[i]);
                i += 1;
            }
            i += 1;
            out.push(w);
            continue;
        }
        if cs[i] == '\\' && i + 1 < cs.len() {
            w.push('\\');
            w.push(cs[i + 1]);
            i += 2;
            out.push(w);
            continue;
        }
        while i < cs.len() && !cs[i].is_whitespace() && cs[i] != '"' {
            w.push(cs[i]);
            i += 1;
        }
        out.push(w);
    }
    out
}

/// Reads ` MERGEFIELD "학생 이름" \b "이름: " \* Upper \# "#,##0" `.
pub fn parse_mergefield(instr: &str) -> Option<MergeDef> {
    let w = field_words(instr);
    if w.first().map(|s| s.eq_ignore_ascii_case("MERGEFIELD")) != Some(true) {
        return None;
    }
    let key = w.get(1)?.trim().to_string();
    if key.is_empty() || key.starts_with('\\') {
        return None;
    }
    let mut d = MergeDef { key, spec: String::new(), before: String::new(), after: String::new(), case: Case::None };
    let mut i = 2;
    while i < w.len() {
        let arg = w.get(i + 1).cloned().unwrap_or_default();
        match w[i].as_str() {
            "\\b" | "\\B" => {
                d.before = arg;
                i += 2;
            }
            "\\f" | "\\F" => {
                d.after = arg;
                i += 2;
            }
            "\\*" => {
                d.case = match arg.to_ascii_lowercase().as_str() {
                    "upper" => Case::Upper,
                    "lower" => Case::Lower,
                    "firstcap" => Case::FirstCap,
                    "caps" => Case::Caps,
                    _ => d.case,
                };
                i += 2;
            }
            "\\#" => {
                d.spec = arg;
                i += 2;
            }
            "\\@" => {
                d.spec = alloc::format!("날짜:{arg}");
                i += 2;
            }
            _ => i += 1,
        }
    }
    Some(d)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FState {
    Instr,
    Merge,
    Other,
}

struct FieldCtx {
    state: FState,
    instr: String,
    start: u32,
    parent: u32,
    para: u32,
    mark: Option<usize>,
    rpr_begin: Option<(u32, u32)>,
    rpr_result: Option<(u32, u32)>,
    ignored: bool,
    def: Option<MergeDef>,
}

struct PendingField {
    start: u32,
    id: u32,
    rpr: Option<(u32, u32)>,
}

struct RunCtx {
    start: u32,
    parent: u32,
    rpr: Option<(u32, u32)>,
    pending: Vec<PendingField>,
}

struct SimpleCtx {
    def: Option<MergeDef>,
    start: u32,
    rpr: Option<(u32, u32)>,
    mark: Option<(u32, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Block,
    Inline,
    Row,
    Cell,
}

struct SdtCtx {
    start: u32,
    level: Level,
    tag: String,
    alias: String,
    ph: Option<(u32, u32)>,
    bind: Option<(u32, u32)>,
    excluded: bool,
    picture: bool,
    sdt_rpr: Option<(u32, u32)>,
    cstart: Option<u32>,
    cend: Option<u32>,
    /// `<w:sdtContent/>`: `cstart..cend` is that tag.
    cempty: bool,
    owning: bool,
    first_rpr: Option<(u32, u32)>,
    first_ppr: Option<(u32, u32)>,
    mark: Option<(u32, usize)>,
    pic_bound: bool,
}

/// An open paragraph: its serial number, its text, and (Hangul) its line layout span.
pub(crate) type ParaSlot = (u32, Para, Option<(u32, u32)>);

struct DrawCtx {
    key: Option<String>,
    blip: Option<(u32, u32)>,
    blip_name: String,
    rid: String,
    src_rect: Option<(u32, u32)>,
    cx: u64,
    cy: u64,
    /// The alt texts (`wp:docPr`, `pic:cNvPr`) with `{{key}}` written as `key`, for the filled file.
    marker: Vec<Edit>,
}

/// A picture slot in a Word part.
#[derive(Clone, Debug)]
pub struct DocxPic {
    pub key: String,
    pub part: u32,
    /// The `r:embed` of the template picture.
    pub rid: String,
    /// `a:blip` as written (`a:blip`).
    pub blip_name: String,
    /// Prefix of the relationships namespace (`r`).
    pub r_prefix: String,
    /// Frame size in EMU.
    pub cx: u64,
    pub cy: u64,
}

/// What reading one Word part gives.
pub struct DocxPart {
    pub edits: Vec<Edit>,
    pub pics: Vec<DocxPic>,
}

/// Prefixes and fixed bytes for one Word part.
pub struct Names {
    pub w: Vec<u8>,
    pub r: Vec<u8>,
}

impl Names {
    pub fn of(src: &[u8], toks: &[Token]) -> Names {
        let p = Prefixes::collect(src, toks);
        Names { w: p.find(W_URIS, b"w"), r: p.find(R_URIS, b"r") }
    }

    fn q(&self, local: &str) -> Vec<u8> {
        let mut v = Vec::with_capacity(self.w.len() + 1 + local.len());
        if !self.w.is_empty() {
            v.extend_from_slice(&self.w);
            v.push(b':');
        }
        v.extend_from_slice(local.as_bytes());
        v
    }

    fn run_open(&self, rpr: Option<&[u8]>) -> Vec<u8> {
        let mut v = Vec::new();
        v.push(b'<');
        v.extend_from_slice(&self.q("r"));
        v.push(b'>');
        if let Some(r) = rpr {
            v.extend_from_slice(r);
        }
        v.push(b'<');
        v.extend_from_slice(&self.q("t"));
        v.extend_from_slice(b" xml:space=\"preserve\">");
        v
    }

    fn run_close(&self) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"</");
        v.extend_from_slice(&self.q("t"));
        v.extend_from_slice(b"></");
        v.extend_from_slice(&self.q("r"));
        v.push(b'>');
        v
    }
}

/// Removes `<w:rStyle w:val="style"/>` from run properties.
fn strip_rstyle(src: &[u8], rpr: (u32, u32), style: &str, w: &[u8]) -> Vec<u8> {
    let bytes = &src[rpr.0 as usize..rpr.1 as usize];
    let Ok(toks) = xml::tokenize(bytes) else { return bytes.to_vec() };
    let ends = xml::match_ends(&toks);
    for (i, t) in toks.iter().enumerate() {
        if t.is_open() && xml::prefix(t.name(bytes)) == w && xml::local_name(t.name(bytes)) == b"rStyle" {
            let mut vq = w.to_vec();
            vq.extend_from_slice(b":val");
            if xml::attr_str(bytes, t, &vq).is_some_and(|v| v == style || v == "PlaceholderText") {
                let end = toks[ends[i] as usize].end as usize;
                let mut out = bytes[..t.start as usize].to_vec();
                out.extend_from_slice(&bytes[end..]);
                return out;
            }
        }
    }
    bytes.to_vec()
}

/// Reads one Word part. `ph_style` is the style id of "Placeholder Text".
#[allow(clippy::too_many_arguments)]
pub fn scan(
    src: &[u8],
    toks: &[Token],
    part: u32,
    part_name: &str,
    ph_style: &str,
    found: &mut Found,
    warnings: &mut Vec<Warning>,
) -> DocxPart {
    let names = Names::of(src, toks);
    let ends = xml::match_ends(toks);
    let w = names.w.clone();
    let wval = {
        let mut v = w.clone();
        if !v.is_empty() {
            v.push(b':');
        }
        v.extend_from_slice(b"val");
        v
    };
    let wq = |l: &str| {
        let mut v = w.clone();
        if !v.is_empty() {
            v.push(b':');
        }
        v.extend_from_slice(l.as_bytes());
        v
    };
    let a_instr = wq("instr");
    let a_type = wq("fldCharType");
    let preserve: &[u8] = b" xml:space=\"preserve\"";

    let mut edits: Vec<Edit> = Vec::new();
    let mut pics: Vec<DocxPic> = Vec::new();
    let mut stack: Vec<(E, u32)> = Vec::new();
    let mut paras: Vec<ParaSlot> = Vec::new();
    let mut para_serial = 0u32;
    let mut runs: Vec<RunCtx> = Vec::new();
    let mut fields: Vec<FieldCtx> = Vec::new();
    let mut simples: Vec<SimpleCtx> = Vec::new();
    let mut sdts: Vec<SdtCtx> = Vec::new();
    let mut draws: Vec<DrawCtx> = Vec::new();
    let mut deleted = 0u32;
    let mut owned = 0u32;
    let mut cur_cell: Option<u32> = None;
    let mut cell_used = false;
    let mut in_instr = false;

    let level_here = |stack: &[(E, u32)]| -> Level {
        for (e, _) in stack.iter().rev() {
            match e {
                E::P | E::R => return Level::Inline,
                E::Tbl => return Level::Row,
                E::Tr => return Level::Cell,
                E::Tc | E::Container => return Level::Block,
                _ => {}
            }
        }
        Level::Block
    };

    for (ti, t) in toks.iter().enumerate() {
        let ti = ti as u32;
        match t.kind {
            TK::Text | TK::CData => {
                if let Some(c) = cur_cell {
                    if let Some((_, p, _)) = paras.last_mut() {
                        let (a, b) = t.inner();
                        // one cell per text token, so a cut never spans a
                        // comment, a CDATA end or a stray element
                        let Some(&base) = p.cells.get(c as usize) else {
                            cur_cell = None;
                            continue;
                        };
                        let c = if cell_used {
                            p.cells.push(base);
                            let n = (p.cells.len() - 1) as u32;
                            cur_cell = Some(n);
                            n
                        } else {
                            c
                        };
                        cell_used = true;
                        p.push_text(src, a, b, c, t.kind == TK::CData);
                    }
                } else if in_instr {
                    if let Some(f) = fields.last_mut() {
                        let (a, b) = t.inner();
                        if t.kind == TK::CData {
                            f.instr.push_str(core::str::from_utf8(&src[a as usize..b as usize]).unwrap_or(""));
                        } else {
                            f.instr.push_str(&xml::decode(&src[a as usize..b as usize]));
                        }
                    }
                }
            }
            TK::Other => {}
            TK::Start | TK::Empty => {
                let e = classify(t.name(src), &w);
                let parent = stack.last().map(|x| x.0);
                let parent_tok = stack.last().map_or(u32::MAX, |x| x.1);
                let end_tok = ends[ti as usize] as usize;
                let span = (t.start, toks[end_tok].end);
                // an element inside `w:t` (not valid Word, but well-formed):
                // a barrier, and the rest of that `w:t` is not read as text
                if parent == Some(E::T) && cur_cell.is_some() {
                    if let Some((_, p, _)) = paras.last_mut() {
                        p.push_bar(BAR);
                    }
                    cur_cell = None;
                }
                // run content that is not text: barriers
                if parent == Some(E::R) {
                    let bar = match e {
                        E::Tab => Some('\t'),
                        E::Br => Some('\n'),
                        E::RPr | E::T | E::DelText | E::InstrText | E::Transparent | E::Del => None,
                        E::FldChar => None,
                        _ => Some(BAR),
                    };
                    if let (Some(c), Some((_, p, _))) = (bar, paras.last_mut()) {
                        p.push_bar(c);
                    }
                }
                match e {
                    E::P => {
                        para_serial += 1;
                        paras.push((para_serial, Para::default(), None));
                    }
                    E::PPr if parent == Some(E::P) => {
                        if let Some(p) = paras.last_mut() {
                            p.2 = Some(span);
                        }
                        if let Some(s) = sdts.iter_mut().rev().find(|s| s.owning) {
                            if s.first_ppr.is_none() && s.level == Level::Block {
                                s.first_ppr = Some(span);
                            }
                        }
                    }
                    E::R => {
                        runs.push(RunCtx { start: t.start, parent: parent_tok, rpr: None, pending: Vec::new() });
                        if t.kind == TK::Empty {
                            runs.pop();
                        }
                    }
                    E::RPr if parent == Some(E::R) => {
                        if let Some(r) = runs.last_mut() {
                            r.rpr = Some(span);
                        }
                        if let Some(s) = sdts.iter_mut().rev().find(|s| s.owning) {
                            if s.first_rpr.is_none() {
                                s.first_rpr = Some(span);
                            }
                        }
                        if let Some(s) = simples.last_mut() {
                            if s.def.is_some() && s.rpr.is_none() {
                                s.rpr = Some(span);
                            }
                        }
                    }
                    E::RPr if parent == Some(E::SdtPr) => {
                        if let Some(s) = sdts.last_mut() {
                            s.sdt_rpr = Some(span);
                        }
                    }
                    E::T if t.kind == TK::Start => {
                        if deleted == 0 && owned == 0 {
                            if let Some((_, p, _)) = paras.last_mut() {
                                let pres = xml::attr_str(src, t, b"xml:space").is_some_and(|v| v == "preserve");
                                p.cells.push(Cell { insert_at: t.end - 1, preserve: pres });
                                cur_cell = Some((p.cells.len() - 1) as u32);
                                cell_used = false;
                            }
                        }
                        // first text of a MERGEFIELD result gives the run its look
                        if let Some(f) = fields.last_mut() {
                            if f.state == FState::Merge && f.rpr_result.is_none() {
                                f.rpr_result = runs.last().and_then(|r| r.rpr);
                            }
                        }
                    }
                    E::InstrText if t.kind == TK::Start => {
                        if fields.last().is_some_and(|f| f.state == FState::Instr) {
                            in_instr = true;
                        }
                    }
                    E::FldChar => {
                        let ty = xml::attr_str(src, t, &a_type).unwrap_or_default();
                        match ty.as_str() {
                            "begin" => {
                                let nested = fields.iter().any(|f| f.state == FState::Instr);
                                let mark = paras.last_mut().map(|(_, p, _)| p.push_mark());
                                let (start, rparent, rpr) =
                                    runs.last().map_or((t.start, u32::MAX, None), |r| (r.start, r.parent, r.rpr));
                                fields.push(FieldCtx {
                                    state: FState::Instr,
                                    instr: String::new(),
                                    start,
                                    parent: rparent,
                                    para: paras.last().map_or(u32::MAX, |p| p.0),
                                    mark,
                                    rpr_begin: rpr,
                                    rpr_result: None,
                                    ignored: nested || owned > 0 || deleted > 0 || runs.is_empty(),
                                    def: None,
                                });
                            }
                            "separate" => {
                                if let Some(f) = fields.last_mut() {
                                    if f.state == FState::Instr {
                                        f.def = if f.ignored { None } else { parse_mergefield(&f.instr) };
                                        if f.def.is_some() {
                                            f.state = FState::Merge;
                                            owned += 1;
                                        } else {
                                            f.state = FState::Other;
                                            if parse_mergefield(&f.instr).is_some() {
                                                warnings.push(Warning::new(
                                                    part_name,
                                                    "MERGEFIELD inside another field left as is",
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                            "end" => {
                                if let Some(mut f) = fields.pop() {
                                    if f.state == FState::Instr {
                                        f.def = if f.ignored { None } else { parse_mergefield(&f.instr) };
                                    } else if f.state == FState::Merge {
                                        owned = owned.saturating_sub(1);
                                    }
                                    if let Some(def) = f.def.take() {
                                        let same_para = paras.last().map_or(u32::MAX, |p| p.0) == f.para;
                                        let same_parent = runs.last().is_some_and(|r| r.parent == f.parent);
                                        if same_para && same_parent {
                                            let id = found.hole(
                                                vec![def.key.clone()],
                                                def.spec.clone(),
                                                PlaceholderKind::MergeField,
                                                part,
                                            );
                                            let h = &mut found.holes[id as usize];
                                            h.before = def.before;
                                            h.after = def.after;
                                            h.case = def.case;
                                            if let (Some(m), Some((_, p, _))) = (f.mark, paras.last_mut()) {
                                                if let Some(c) = p.chars.get_mut(m) {
                                                    c.s = id;
                                                }
                                            }
                                            if let Some(r) = runs.last_mut() {
                                                r.pending.push(PendingField {
                                                    start: f.start,
                                                    id,
                                                    rpr: f.rpr_result.or(f.rpr_begin),
                                                });
                                            }
                                        } else {
                                            warnings.push(Warning::new(
                                                part_name,
                                                "MERGEFIELD that spans paragraphs or hyperlinks left as is",
                                            ));
                                        }
                                    }
                                }
                                if let Some((_, p, _)) = paras.last_mut() {
                                    p.push_bar(BAR);
                                }
                            }
                            _ => {}
                        }
                    }
                    E::FldSimple => {
                        let instr = xml::attr_str(src, t, &a_instr).unwrap_or_default();
                        let def = if owned == 0 && deleted == 0 { parse_mergefield(&instr) } else { None };
                        let mark = if def.is_some() {
                            paras.last_mut().map(|(s, p, _)| (*s, p.push_mark()))
                        } else {
                            if let Some((_, p, _)) = paras.last_mut() {
                                p.push_bar(BAR);
                            }
                            None
                        };
                        let ctx = SimpleCtx { def, start: t.start, rpr: None, mark };
                        if t.kind == TK::Empty {
                            finish_simple(ctx, t.end, src, &names, part, found, &mut paras, &mut edits);
                        } else {
                            if ctx.def.is_some() {
                                owned += 1;
                            }
                            simples.push(ctx);
                        }
                    }
                    E::Sdt => {
                        let level = level_here(&stack);
                        let mark = if level == Level::Inline {
                            paras.last_mut().map(|(s, p, _)| (*s, p.push_mark()))
                        } else {
                            None
                        };
                        sdts.push(SdtCtx {
                            start: t.start,
                            level,
                            tag: String::new(),
                            alias: String::new(),
                            ph: None,
                            bind: None,
                            excluded: false,
                            picture: false,
                            sdt_rpr: None,
                            cstart: None,
                            cend: None,
                            cempty: false,
                            owning: false,
                            first_rpr: None,
                            first_ppr: None,
                            mark,
                            pic_bound: false,
                        });
                        if t.kind == TK::Empty {
                            sdts.pop();
                        }
                    }
                    E::Tag | E::Alias if parent == Some(E::SdtPr) => {
                        let v = xml::attr_str(src, t, &wval).unwrap_or_default();
                        if let Some(s) = sdts.last_mut() {
                            if e == E::Tag {
                                s.tag = v.trim().to_string();
                            } else {
                                s.alias = v.trim().to_string();
                            }
                        }
                    }
                    E::ShowingPlcHdr if parent == Some(E::SdtPr) => {
                        if let Some(s) = sdts.last_mut() {
                            s.ph = Some(span);
                        }
                    }
                    E::DataBinding if parent == Some(E::SdtPr) => {
                        if let Some(s) = sdts.last_mut() {
                            s.bind = Some(span);
                        }
                    }
                    E::Picture if parent == Some(E::SdtPr) => {
                        if let Some(s) = sdts.last_mut() {
                            s.picture = true;
                        }
                    }
                    E::Excl if parent == Some(E::SdtPr) => {
                        if let Some(s) = sdts.last_mut() {
                            s.excluded = true;
                        }
                    }
                    E::SdtContent => {
                        let ok_owned = owned == 0 && deleted == 0;
                        if let Some(s) = sdts.last_mut() {
                            s.cstart = Some(t.end);
                            if t.kind == TK::Empty {
                                s.cstart = Some(t.start);
                                s.cend = Some(t.end);
                                s.cempty = true;
                            }
                            let has_key = !s.tag.is_empty() || !s.alias.is_empty();
                            if has_key
                                && !s.excluded
                                && !s.picture
                                && ok_owned
                                && matches!(s.level, Level::Inline | Level::Block)
                            {
                                s.owning = true;
                                if t.kind == TK::Start {
                                    owned += 1;
                                }
                            }
                        }
                    }
                    E::Del if t.kind == TK::Start => deleted += 1,
                    E::Drawing if t.kind == TK::Start => draws.push(DrawCtx {
                        key: None,
                        blip: None,
                        blip_name: String::new(),
                        rid: String::new(),
                        src_rect: None,
                        cx: 0,
                        cy: 0,
                        marker: Vec::new(),
                    }),
                    E::DocPr => {
                        if let Some(d) = draws.last_mut() {
                            for a in [&b"descr"[..], b"title"] {
                                if let Some((vs, ve)) = xml::attr(src, t, a) {
                                    let v = xml::decode(&src[vs as usize..ve as usize]);
                                    if let Some((k, nv)) = brace_marker(&v) {
                                        if d.key.as_ref().is_none_or(|dk| *dk == k) {
                                            let mut out = Vec::new();
                                            xml::escape_attr_into(&mut out, &nv);
                                            d.marker.push(Edit { start: vs, end: ve, rep: Rep::Gen(out.into()) });
                                            d.key = Some(k);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    E::Blip => {
                        if let Some(d) = draws.last_mut() {
                            if d.blip.is_none() {
                                if let Some(rid) = xml::attr_local_str(src, t, b"embed") {
                                    d.blip = Some(span);
                                    d.rid = rid;
                                    d.blip_name = String::from_utf8_lossy(t.name(src)).to_string();
                                }
                            }
                        }
                    }
                    E::SrcRect => {
                        if let Some(d) = draws.last_mut() {
                            if d.blip.is_some() && d.src_rect.is_none() {
                                d.src_rect = Some(span);
                            }
                        }
                    }
                    E::Extent => {
                        if let Some(d) = draws.last_mut() {
                            if d.cx == 0 {
                                d.cx = xml::attr_str(src, t, b"cx").and_then(|v| v.parse().ok()).unwrap_or(0);
                                d.cy = xml::attr_str(src, t, b"cy").and_then(|v| v.parse().ok()).unwrap_or(0);
                            }
                        }
                    }
                    _ => {}
                }
                if t.kind == TK::Start {
                    stack.push((e, ti));
                }
            }
            TK::End => {
                let Some((e, open)) = stack.pop() else { continue };
                let parent = stack.last().map(|x| x.0);
                match e {
                    E::T => cur_cell = None,
                    E::InstrText => in_instr = false,
                    E::P => {
                        if let Some((_, p, _)) = paras.pop() {
                            found.close_para(&p, part, &mut edits, preserve);
                        }
                    }
                    E::R => {
                        if let Some(r) = runs.pop() {
                            for pf in r.pending {
                                let rpr = pf.rpr.map(|(a, b)| &src[a as usize..b as usize]);
                                edits.push(Edit {
                                    start: pf.start,
                                    end: t.end,
                                    rep: Rep::Hole(
                                        pf.id,
                                        Show::Wrap(names.run_open(rpr).into(), names.run_close().into()),
                                    ),
                                });
                            }
                        }
                    }
                    E::FldSimple => {
                        if let Some(s) = simples.pop() {
                            if s.def.is_some() {
                                owned = owned.saturating_sub(1);
                            }
                            finish_simple(s, t.end, src, &names, part, found, &mut paras, &mut edits);
                        }
                    }
                    E::SdtContent => {
                        if let Some(s) = sdts.last_mut() {
                            s.cend = Some(t.start);
                            if s.owning {
                                owned = owned.saturating_sub(1);
                            }
                        }
                    }
                    E::Sdt => {
                        if let Some(s) = sdts.pop() {
                            finish_sdt(
                                s, src, &names, part, ph_style, found, &mut paras, &mut edits, warnings, part_name,
                            );
                        }
                    }
                    E::Del => deleted = deleted.saturating_sub(1),
                    E::Drawing => {
                        if let Some(mut d) = draws.pop() {
                            if d.key.is_none() && d.blip.is_some() {
                                if let Some(s) = sdts.iter_mut().rev().find(|s| s.picture) {
                                    if !s.pic_bound && (!s.tag.is_empty() || !s.alias.is_empty()) {
                                        s.pic_bound = true;
                                        d.key = Some(if s.tag.is_empty() { s.alias.clone() } else { s.tag.clone() });
                                    }
                                }
                            }
                            if let (Some(key), Some(b)) = (d.key, d.blip) {
                                let id = pics.len() as u32;
                                let end = d.src_rect.map_or(b.1, |r| r.1.max(b.1));
                                pics.push(DocxPic {
                                    key,
                                    part,
                                    rid: d.rid,
                                    blip_name: d.blip_name,
                                    r_prefix: String::from_utf8_lossy(&names.r).to_string(),
                                    cx: d.cx,
                                    cy: d.cy,
                                });
                                edits.push(Edit { start: b.0, end, rep: Rep::Pic(id, 0) });
                                edits.extend(d.marker);
                            }
                        }
                    }
                    _ => {}
                }
                let _ = (open, parent);
            }
        }
    }
    DocxPart { edits, pics }
}

#[allow(clippy::too_many_arguments)]
fn finish_simple(
    s: SimpleCtx,
    end: u32,
    src: &[u8],
    names: &Names,
    part: u32,
    found: &mut Found,
    paras: &mut [ParaSlot],
    edits: &mut Vec<Edit>,
) {
    let Some(def) = s.def else { return };
    let id = found.hole(vec![def.key.clone()], def.spec.clone(), PlaceholderKind::MergeField, part);
    let h = &mut found.holes[id as usize];
    h.before = def.before;
    h.after = def.after;
    h.case = def.case;
    if let Some((serial, m)) = s.mark {
        if let Some((_, p, _)) = paras.iter_mut().rev().find(|p| p.0 == serial) {
            if let Some(c) = p.chars.get_mut(m) {
                c.s = id;
            }
        }
    }
    let rpr = s.rpr.map(|(a, b)| &src[a as usize..b as usize]);
    edits.push(Edit {
        start: s.start,
        end,
        rep: Rep::Hole(id, Show::Wrap(names.run_open(rpr).into(), names.run_close().into())),
    });
}

#[allow(clippy::too_many_arguments)]
fn finish_sdt(
    s: SdtCtx,
    src: &[u8],
    names: &Names,
    part: u32,
    ph_style: &str,
    found: &mut Found,
    paras: &mut [ParaSlot],
    edits: &mut Vec<Edit>,
    warnings: &mut Vec<Warning>,
    part_name: &str,
) {
    let has_key = !s.tag.is_empty() || !s.alias.is_empty();
    if has_key && !s.excluded && !s.picture && matches!(s.level, Level::Row | Level::Cell) {
        warnings.push(Warning::new(part_name, "content control around table rows or cells left as is"));
    }
    if !s.owning {
        return;
    }
    let (Some(cs), Some(ce)) = (s.cstart, s.cend) else { return };
    let mut keys = Vec::new();
    if !s.tag.is_empty() {
        keys.push(s.tag.clone());
    }
    if !s.alias.is_empty() && s.alias != s.tag {
        keys.push(s.alias.clone());
    }
    let id = found.hole(keys, String::new(), PlaceholderKind::ContentControl, part);
    let rpr: Option<Vec<u8>> = match (s.sdt_rpr, s.first_rpr) {
        (Some(r), _) if s.ph.is_some() => Some(src[r.0 as usize..r.1 as usize].to_vec()),
        (_, Some(r)) if s.ph.is_some() => Some(strip_rstyle(src, r, ph_style, &names.w)),
        (_, Some(r)) => Some(src[r.0 as usize..r.1 as usize].to_vec()),
        (Some(r), None) => Some(src[r.0 as usize..r.1 as usize].to_vec()),
        (None, None) => None,
    };
    let mut pre = Vec::new();
    let mut suf = Vec::new();
    if s.level == Level::Block {
        pre.push(b'<');
        pre.extend_from_slice(&names.q("p"));
        pre.push(b'>');
        if let Some(p) = s.first_ppr {
            pre.extend_from_slice(&src[p.0 as usize..p.1 as usize]);
        }
    }
    pre.extend_from_slice(&names.run_open(rpr.as_deref()));
    suf.extend_from_slice(&names.run_close());
    if s.level == Level::Block {
        suf.extend_from_slice(b"</");
        suf.extend_from_slice(&names.q("p"));
        suf.push(b'>');
    }
    if let Some(ph) = s.ph {
        edits.push(Edit { start: ph.0, end: ph.1, rep: Rep::Hole(id, Show::Empty) });
    }
    if let Some(b) = s.bind {
        edits.push(Edit { start: b.0, end: b.1, rep: Rep::Hole(id, Show::Empty) });
    }
    if ce >= cs && cs > s.start {
        // an empty <w:sdtContent/>: replace the tag itself with an opened one
        let src_tag = &src[cs as usize..ce as usize];
        if s.cempty && src_tag.ends_with(b"/>") && src_tag.starts_with(b"<") {
            let mut open = src_tag[..src_tag.len() - 2].to_vec();
            open.push(b'>');
            let mut p2 = open.clone();
            p2.extend_from_slice(&pre);
            let mut s2 = suf.clone();
            s2.extend_from_slice(b"</");
            s2.extend_from_slice(src_tag[1..open.len() - 1].split(|&b| b == b' ').next().unwrap_or(b""));
            s2.push(b'>');
            edits.push(Edit { start: cs, end: ce, rep: Rep::Hole(id, Show::Wrap(p2.into(), s2.into())) });
        } else {
            edits.push(Edit { start: cs, end: ce, rep: Rep::Hole(id, Show::Wrap(pre.into(), suf.into())) });
        }
    }
    match s.mark {
        Some((serial, m)) => {
            if let Some((_, p, _)) = paras.iter_mut().rev().find(|p| p.0 == serial) {
                if let Some(c) = p.chars.get_mut(m) {
                    c.s = id;
                }
            }
        }
        None => found.lone(id),
    }
}
