//! Filling one person: values, pictures, previews, package bookkeeping.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::image::{self, Format};
use crate::opc;
use crate::scan::HoleDef;
use crate::xml;
use crate::{Filled, Fixed, Images, Kind, Parts, Pic, Record, Template};

/// The formatted text of a hole for a record (`None`: the record lacks every key).
pub fn value_text(h: &HoleDef, rec: &Record, fmt: &dyn Fn(&str, &str, &str) -> String) -> Option<String> {
    let (key, v) = h.keys.iter().find_map(|k| rec.get(k).map(|v| (k, v)))?;
    let f = fmt(key, &h.spec, v);
    let s = if f.is_empty() || (h.before.is_empty() && h.after.is_empty()) {
        f
    } else {
        let mut s = String::with_capacity(h.before.len() + f.len() + h.after.len());
        s.push_str(&h.before);
        s.push_str(&f);
        s.push_str(&h.after);
        s
    };
    Some(crate::format::apply_case(&s, h.case))
}

/// Escapes a value for element text: line breaks and tabs become the
/// format's break and tab elements.
pub fn escape_value(s: &str, kind: Kind, wpfx: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() + 8);
    let q = |l: &str| {
        let mut v = wpfx.to_vec();
        if !v.is_empty() {
            v.push(b':');
        }
        v.extend_from_slice(l.as_bytes());
        v
    };
    let mut seg = String::new();
    let mut chars = s.chars().peekable();
    let flush = |seg: &mut String, out: &mut Vec<u8>| {
        xml::escape_into(out, seg);
        seg.clear();
    };
    while let Some(c) = chars.next() {
        match c {
            '\r' | '\n' | '\u{2028}' | '\u{2029}' | '\u{000B}' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                flush(&mut seg, &mut out);
                match kind {
                    Kind::Docx => {
                        out.extend_from_slice(b"</");
                        out.extend_from_slice(&q("t"));
                        out.extend_from_slice(b"><");
                        out.extend_from_slice(&q("br"));
                        out.extend_from_slice(b"/><");
                        out.extend_from_slice(&q("t"));
                        out.extend_from_slice(b" xml:space=\"preserve\">");
                    }
                    Kind::Hwpx => out.extend_from_slice(b"<hp:lineBreak/>"),
                }
            }
            '\t' => {
                flush(&mut seg, &mut out);
                match kind {
                    Kind::Docx => {
                        out.extend_from_slice(b"</");
                        out.extend_from_slice(&q("t"));
                        out.extend_from_slice(b"><");
                        out.extend_from_slice(&q("tab"));
                        out.extend_from_slice(b"/><");
                        out.extend_from_slice(&q("t"));
                        out.extend_from_slice(b" xml:space=\"preserve\">");
                    }
                    Kind::Hwpx => out.extend_from_slice(b"<hp:tab width=\"4000\" leader=\"0\" type=\"1\"/>"),
                }
            }
            c => seg.push(c),
        }
    }
    flush(&mut seg, &mut out);
    out
}

/// Escaped values of every hole, with the keys missing and blank.
pub fn values(
    t: &Template,
    rec: &Record,
    fmt: &dyn Fn(&str, &str, &str) -> String,
    missing: &mut Vec<String>,
    blank: &mut Vec<String>,
) -> Vec<Option<Vec<u8>>> {
    let mut out = Vec::with_capacity(t.found.holes.len());
    for (i, h) in t.found.holes.iter().enumerate() {
        if !t.used[i] {
            out.push(None);
            continue;
        }
        match h.keys.iter().find_map(|k| rec.get(k)) {
            None => {
                if !missing.contains(&h.keys[0]) {
                    missing.push(h.keys[0].clone());
                }
                out.push(None);
            }
            Some(raw) => {
                if raw.trim().is_empty() && !blank.contains(&h.keys[0]) {
                    blank.push(h.keys[0].clone());
                }
                let v = value_text(h, rec, fmt).unwrap_or_default();
                out.push(Some(escape_value(&v, t.kind, &t.wpfx)));
            }
        }
    }
    out
}

/// A new picture file for one key.
#[derive(Clone, Debug)]
pub struct NewPic {
    pub fmt: Format,
    pub dims: Option<(u32, u32)>,
    /// Package part name of the new file.
    pub name: String,
    /// Word: relationship id per owning part; Hangul: manifest item id.
    pub ids: Vec<(u32, String)>,
    pub bytes: Vec<u8>,
}

/// Pictures for one person: key → new file.
#[derive(Clone, Debug, Default)]
pub struct PicSet {
    pub by_key: BTreeMap<String, usize>,
    pub files: Vec<NewPic>,
}

fn unique_name(t: &Template, taken: &[String], stem: &str, ext: &str, n: &mut u32) -> String {
    loop {
        *n += 1;
        let name = format!("{stem}{n}.{ext}");
        if !t.parts.iter().any(|(k, _)| k.eq_ignore_ascii_case(&name)) && !taken.contains(&name) {
            return name;
        }
    }
}

/// Decides the new picture files for a person. `tag` keeps names apart
/// between people of a combined document.
pub fn pic_set(t: &Template, images: &Images, tag: &str, missing: &mut Vec<String>, bad: &mut Vec<String>) -> PicSet {
    let mut set = PicSet::default();
    let mut n = 0u32;
    let mut taken: Vec<String> = Vec::new();
    for (i, p) in t.pics.iter().enumerate() {
        if !t.pic_used[i] {
            continue;
        }
        let key = p.key();
        if set.by_key.contains_key(key) {
            continue;
        }
        let Some(bytes) = images.get(key) else {
            if !missing.iter().any(|m| m == key) {
                missing.push(key.to_string());
            }
            continue;
        };
        let Some((fmt, dims)) = image::sniff(bytes) else {
            if !bad.iter().any(|m| m == key) {
                bad.push(key.to_string());
            }
            continue;
        };
        let name = match t.kind {
            Kind::Docx => {
                let dir = match t.parts[t.main].0.rfind('/') {
                    Some(p) => &t.parts[t.main].0[..p + 1],
                    None => "",
                };
                unique_name(t, &taken, &format!("{dir}media/tplfill{tag}_"), fmt.ext(), &mut n)
            }
            Kind::Hwpx => unique_name(t, &taken, &format!("BinData/tplfill{tag}_"), fmt.hwpx().0, &mut n),
        };
        taken.push(name.clone());
        set.by_key.insert(key.to_string(), set.files.len());
        set.files.push(NewPic { fmt, dims, name, ids: Vec::new(), bytes: bytes.clone() });
    }
    // ids
    let mut k = 0u32;
    for (i, p) in t.pics.iter().enumerate() {
        if !t.pic_used[i] {
            continue;
        }
        let Some(&fi) = set.by_key.get(p.key()) else { continue };
        let part = match t.kind {
            Kind::Docx => p.part(),
            Kind::Hwpx => u32::MAX,
        };
        if set.files[fi].ids.iter().any(|(q, _)| *q == part) {
            continue;
        }
        k += 1;
        let id = match t.kind {
            Kind::Docx => format!("rIdTf{tag}x{k}"),
            Kind::Hwpx => {
                let stem = set.files[fi].name.trim_start_matches("BinData/");
                stem.rsplit_once('.').map_or(stem, |x| x.0).to_string()
            }
        };
        set.files[fi].ids.push((part, id));
    }
    set
}

/// Writes picture piece `sub` of slot `id`; false keeps the template bytes.
pub fn write_pic(
    t: &Template,
    set: &PicSet,
    src: &[u8],
    orig: (u32, u32),
    id: u32,
    sub: u8,
    out: &mut Vec<u8>,
) -> bool {
    let p = &t.pics[id as usize];
    let Some(&fi) = set.by_key.get(p.key()) else { return false };
    let f = &set.files[fi];
    match p {
        Pic::Docx(d) => {
            let Some((_, rid)) = f.ids.iter().find(|(q, _)| *q == d.part) else { return false };
            out.push(b'<');
            out.extend_from_slice(d.blip_name.as_bytes());
            out.push(b' ');
            if !d.r_prefix.is_empty() {
                out.extend_from_slice(d.r_prefix.as_bytes());
                out.push(b':');
            }
            out.extend_from_slice(b"embed=\"");
            xml::escape_attr_into(out, rid);
            out.extend_from_slice(b"\"/>");
            if let Some((w, h)) = f.dims {
                let (l, tp, r, b) = image::cover_crop(w, h, d.cx, d.cy);
                if l + tp + r + b > 0 {
                    let a = match d.blip_name.find(':') {
                        Some(p) => &d.blip_name[..p + 1],
                        None => "",
                    };
                    out.extend_from_slice(format!("<{a}srcRect l=\"{l}\" t=\"{tp}\" r=\"{r}\" b=\"{b}\"/>").as_bytes());
                }
            }
            true
        }
        Pic::Hwpx(hp) => {
            let tag = &src[orig.0 as usize..orig.1 as usize];
            let name_end = tag.iter().position(|&b| b == b' ' || b == b'/' || b == b'>').unwrap_or(tag.len());
            let pfx = match tag[1..name_end].iter().position(|&b| b == b':') {
                Some(p) => String::from_utf8_lossy(&tag[1..p + 2]).to_string(),
                None => String::new(),
            };
            match sub {
                0 => {
                    let Some((_, item)) = f.ids.first() else { return false };
                    let Ok(toks) = xml::tokenize(tag) else { return false };
                    let Some(tk) = toks.iter().find(|x| x.is_open()) else { return false };
                    let mut buf = Vec::new();
                    opc::set_attr(tag, tk, b"binaryItemIDRef", item, &mut buf);
                    // keep anything after the start tag (an img with children)
                    out.extend_from_slice(&buf);
                    out.extend_from_slice(&tag[tk.end as usize..]);
                    true
                }
                1 | 2 => {
                    let Some((w, h)) = f.dims else { return false };
                    let (iw, ih) = (w as u64 * 75, h as u64 * 75);
                    if sub == 2 {
                        out.extend_from_slice(
                            format!("<{pfx}imgDim dimwidth=\"{iw}\" dimheight=\"{ih}\"/>").as_bytes(),
                        );
                    } else {
                        let (l, tp, r, b) = image::cover_crop(w, h, hp.w, hp.h);
                        let left = iw * l as u64 / 100_000;
                        let right = iw - iw * r as u64 / 100_000;
                        let top = ih * tp as u64 / 100_000;
                        let bottom = ih - ih * b as u64 / 100_000;
                        out.extend_from_slice(
                            format!(
                                "<{pfx}imgClip left=\"{left}\" right=\"{right}\" top=\"{top}\" bottom=\"{bottom}\"/>"
                            )
                            .as_bytes(),
                        );
                    }
                    true
                }
                _ => false,
            }
        }
    }
}

/// Renders the parts that have plans.
pub fn render_parts(t: &Template, vals: &[Option<Vec<u8>>], set: &PicSet) -> Vec<Option<Vec<u8>>> {
    let mut out = Vec::with_capacity(t.parts.len());
    for (i, (_, src)) in t.parts.iter().enumerate() {
        match &t.plans[i] {
            Some(plan) => {
                let mut buf = Vec::new();
                let mut pic = |id: u32, sub: u8, orig: (u32, u32), o: &mut Vec<u8>| -> bool {
                    write_pic(t, set, src, orig, id, sub, o)
                };
                plan.render(src, vals, &mut pic, &mut buf);
                out.push(Some(buf));
            }
            None => out.push(None),
        }
    }
    out
}

/// The fixed clean-up of a Word package: no thumbnail of the template's
/// first page, no mail-merge data source (Word would ask to run its query on
/// every person's file).
pub fn docx_fixed(parts: &Parts, main: usize) -> Vec<Fixed> {
    let mut fixed = vec![Fixed::Keep; parts.len()];
    let idx = |name: &str| parts.iter().position(|(k, _)| k.eq_ignore_ascii_case(name));
    let mut dropped: Vec<String> = Vec::new();
    // package thumbnail
    if let Some(ri) = idx("_rels/.rels") {
        let rels = opc::read_rels(&parts[ri].1);
        let mut spans = Vec::new();
        for r in &rels {
            if r.typ.ends_with("/metadata/thumbnail") {
                spans.push(r.span);
                if !r.external {
                    let tgt = opc::resolve("", &r.target);
                    if let Some(i) = idx(&tgt) {
                        fixed[i] = Fixed::Drop;
                        dropped.push(tgt);
                    }
                }
            }
        }
        if !spans.is_empty() {
            fixed[ri] = Fixed::Bytes(opc::remove_spans(&parts[ri].1, &mut spans));
        }
    }
    // mail merge settings
    let main_name = parts[main].0.clone();
    if let Some(mri) = idx(&opc::rels_name(&main_name)) {
        let settings = opc::read_rels(&parts[mri].1)
            .into_iter()
            .find(|r| r.typ.ends_with("/settings") && !r.external)
            .map(|r| opc::resolve(&main_name, &r.target));
        if let Some(sname) = settings {
            if let Some(si) = idx(&sname) {
                let src = &parts[si].1;
                if let Ok(toks) = xml::tokenize(src) {
                    let ends = xml::match_ends(&toks);
                    let mut spans: Vec<(u32, u32)> = Vec::new();
                    for (i, tk) in toks.iter().enumerate() {
                        if tk.is_open() && xml::local_name(tk.name(src)) == b"mailMerge" {
                            spans.push((tk.start, toks[ends[i] as usize].end));
                        }
                    }
                    if !spans.is_empty() {
                        fixed[si] = Fixed::Bytes(opc::remove_spans(src, &mut spans));
                        if let Some(sri) = idx(&opc::rels_name(&sname)) {
                            let mut rs = Vec::new();
                            for r in opc::read_rels(&parts[sri].1) {
                                let ty = r.typ.rsplit('/').next().unwrap_or("");
                                if matches!(ty, "mailMergeSource" | "mailMergeHeaderSource" | "recipientData") {
                                    rs.push(r.span);
                                    if !r.external {
                                        let tgt = opc::resolve(&sname, &r.target);
                                        if let Some(i) = idx(&tgt) {
                                            fixed[i] = Fixed::Drop;
                                            dropped.push(tgt);
                                        }
                                    }
                                }
                            }
                            if !rs.is_empty() {
                                fixed[sri] = Fixed::Bytes(opc::remove_spans(&parts[sri].1, &mut rs));
                            }
                        }
                    }
                }
            }
        }
    }
    if !dropped.is_empty() {
        if let Some(ci) = idx("[Content_Types].xml") {
            let src = &parts[ci].1;
            let ty = opc::read_types(src);
            let mut spans: Vec<(u32, u32)> = ty
                .overrides
                .iter()
                .filter(|(p, _, _)| dropped.iter().any(|d| p.trim_start_matches('/').eq_ignore_ascii_case(d)))
                .map(|x| x.2)
                .collect();
            if !spans.is_empty() {
                fixed[ci] = Fixed::Bytes(opc::remove_spans(src, &mut spans));
            }
        }
    }
    fixed
}

/// The fixed clean-up of a Hangul package: no preview picture of the
/// template's first page.
pub fn hwpx_fixed(parts: &Parts) -> Vec<Fixed> {
    let mut fixed = vec![Fixed::Keep; parts.len()];
    let mut gone: Vec<String> = Vec::new();
    for (i, (k, _)) in parts.iter().enumerate() {
        if k.starts_with("Preview/") && k.to_ascii_lowercase().ends_with(".png") {
            fixed[i] = Fixed::Drop;
            gone.push(k.clone());
        }
    }
    if gone.is_empty() {
        return fixed;
    }
    for (i, (k, src)) in parts.iter().enumerate() {
        if !matches!(k.as_str(), "Contents/content.hpf" | "META-INF/container.xml" | "META-INF/manifest.xml") {
            continue;
        }
        let mut spans = Vec::new();
        for g in &gone {
            spans.extend(opc::spans_with_attr(src, b"href", g));
            spans.extend(opc::spans_with_attr(src, b"full-path", g));
        }
        if !spans.is_empty() {
            fixed[i] = Fixed::Bytes(opc::remove_spans(src, &mut spans));
        }
    }
    fixed
}

/// The bytes of a part after the fixed clean-up (`None`: dropped).
pub fn base_bytes(t: &Template, i: usize) -> Option<&[u8]> {
    match &t.fixed[i] {
        Fixed::Keep => Some(&t.parts[i].1),
        Fixed::Drop => None,
        Fixed::Bytes(b) => Some(b),
    }
}

/// Writes the preview text in the template's encoding.
pub fn encode_preview(template: &[u8], text: &str) -> Vec<u8> {
    let utf16 = template.starts_with(&[0xFF, 0xFE])
        || (template.len() >= 4 && template.len() % 2 == 0 && template[1] == 0 && template[3] == 0);
    if utf16 {
        let mut out = vec![0xFF, 0xFE];
        for u in text.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        return out;
    }
    let mut out = Vec::new();
    if template.starts_with(b"\xEF\xBB\xBF") {
        out.extend_from_slice(b"\xEF\xBB\xBF");
    }
    out.extend_from_slice(text.as_bytes());
    out
}

/// One person's document.
pub fn fill(t: &Template, rec: &Record, images: &Images, fmt: &dyn Fn(&str, &str, &str) -> String) -> Filled {
    let mut missing = Vec::new();
    let mut blank = Vec::new();
    let mut bad = Vec::new();
    let vals = values(t, rec, fmt, &mut missing, &mut blank);
    let set = pic_set(t, images, "", &mut missing, &mut bad);
    let rendered = render_parts(t, &vals, &set);
    let parts = assemble(t, rendered, &set);
    Filled { parts, missing, blank, bad_images: bad }
}

/// Puts the package together: rendered parts, the fixed clean-up, new
/// picture files and the bookkeeping they need.
pub fn assemble(t: &Template, rendered: Vec<Option<Vec<u8>>>, set: &PicSet) -> Parts {
    let n = t.parts.len();
    let mut cur: Vec<Option<Vec<u8>>> = (0..n)
        .map(|i| match &rendered[i] {
            Some(b) => Some(b.clone()),
            None => base_bytes(t, i).map(<[u8]>::to_vec),
        })
        .collect();
    let mut extra: Parts = Vec::new();
    let idx = |name: &str| t.parts.iter().position(|(k, _)| k.eq_ignore_ascii_case(name));
    match t.kind {
        Kind::Docx => {
            // new relationships per owning part
            let mut by_part: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
            let mut new_exts: Vec<(&'static str, &'static str)> = Vec::new();
            for f in &set.files {
                for (part, rid) in &f.ids {
                    let owner = &t.parts[*part as usize].0;
                    let target = opc::relative(owner, &f.name);
                    by_part.entry(*part).or_default().extend_from_slice(&opc::rel_xml(rid, opc::REL_IMAGE, &target));
                }
                if !new_exts.iter().any(|(e, _)| *e == f.fmt.ext()) {
                    new_exts.push((f.fmt.ext(), f.fmt.mime()));
                }
                extra.push((f.name.clone(), f.bytes.clone()));
            }
            // template pictures no longer used
            let mut removed_rels: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
            let mut maybe_orphans: Vec<String> = Vec::new();
            for (i, p) in t.pics.iter().enumerate() {
                let Pic::Docx(d) = p else { continue };
                if !t.pic_used[i] || !set.by_key.contains_key(&d.key) {
                    continue;
                }
                let part = d.part as usize;
                let Some(body) = &cur[part] else { continue };
                let needle = format!("\"{}\"", d.rid);
                if find_bytes(body, needle.as_bytes()) {
                    continue;
                }
                let owner = t.parts[part].0.clone();
                if let Some(ri) = idx(&opc::rels_name(&owner)) {
                    if let Some(src) = &cur[ri] {
                        for r in opc::read_rels(src) {
                            if r.id == d.rid && !r.external {
                                let e = removed_rels.entry(ri as u32).or_default();
                                if !e.contains(&r.span) {
                                    e.push(r.span);
                                    maybe_orphans.push(opc::resolve(&owner, &r.target));
                                }
                            }
                        }
                    }
                }
            }
            for (ri, mut spans) in removed_rels {
                if let Some(src) = &cur[ri as usize] {
                    cur[ri as usize] = Some(opc::remove_spans(src, &mut spans));
                }
            }
            for (part, items) in by_part {
                let owner = t.parts[part as usize].0.clone();
                let rn = opc::rels_name(&owner);
                match idx(&rn) {
                    Some(ri) => {
                        if let Some(src) = &cur[ri] {
                            cur[ri] = Some(opc::insert_before_root_end(src, &items));
                        }
                    }
                    None => extra.push((rn, opc::insert_before_root_end(opc::EMPTY_RELS, &items))),
                }
            }
            for m in maybe_orphans {
                let still = t.parts.iter().enumerate().any(|(i, (k, _))| {
                    k.ends_with(".rels")
                        && cur[i].as_ref().is_some_and(|b| {
                            let base = rels_owner(k);
                            opc::read_rels(b)
                                .iter()
                                .any(|r| !r.external && opc::resolve(&base, &r.target).eq_ignore_ascii_case(&m))
                        })
                });
                if !still {
                    if let Some(i) = idx(&m) {
                        cur[i] = None;
                    }
                }
            }
            if let Some(ci) = idx("[Content_Types].xml") {
                if let Some(src) = &cur[ci] {
                    let ty = opc::read_types(src);
                    let mut add = Vec::new();
                    for (e, m) in new_exts {
                        if !ty.has_default(e) {
                            add.extend_from_slice(&opc::default_xml(e, m));
                        }
                    }
                    if !add.is_empty() {
                        cur[ci] = Some(opc::insert_before_root_end(src, &add));
                    }
                }
            }
        }
        Kind::Hwpx => {
            let mut items = Vec::new();
            for f in &set.files {
                let (_, mime) = f.fmt.hwpx();
                if let Some((_, id)) = f.ids.first() {
                    let mut o = Vec::new();
                    o.extend_from_slice(b"<opf:item id=\"");
                    xml::escape_attr_into(&mut o, id);
                    o.extend_from_slice(b"\" href=\"");
                    xml::escape_attr_into(&mut o, &f.name);
                    o.extend_from_slice(b"\" media-type=\"");
                    o.extend_from_slice(mime.as_bytes());
                    o.extend_from_slice(b"\" isEmbeded=\"1\"/>");
                    items.extend_from_slice(&o);
                }
                extra.push((f.name.clone(), f.bytes.clone()));
            }
            if let Some(ci) = idx("Contents/content.hpf") {
                if let Some(src) = cur[ci].clone() {
                    let (have, pfx) = opc::read_items(&src);
                    let items = if pfx != "opf" && !items.is_empty() {
                        let s = String::from_utf8_lossy(&items).replace("<opf:", &format!("<{pfx}:"));
                        s.into_bytes()
                    } else {
                        items
                    };
                    // template pictures no longer referenced
                    let mut spans = Vec::new();
                    for (i, p) in t.pics.iter().enumerate() {
                        let Pic::Hwpx(h) = p else { continue };
                        if !t.pic_used[i] || !set.by_key.contains_key(&h.key) {
                            continue;
                        }
                        let needle = format!("binaryItemIDRef=\"{}\"", h.item);
                        let referenced = cur.iter().enumerate().any(|(j, b)| {
                            (t.bodies.contains(&j) || t.parts[j].0 == "Contents/header.xml")
                                && b.as_ref().is_some_and(|b| find_bytes(b, needle.as_bytes()))
                        });
                        if !referenced {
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
                    b = opc::insert_into(&b, b"manifest", &items);
                    cur[ci] = Some(b);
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
                cur[pi] = Some(encode_preview(&t.parts[pi].1, &text));
            }
        }
    }
    let mut out: Parts = Vec::with_capacity(n + extra.len());
    for (i, b) in cur.into_iter().enumerate() {
        if let Some(b) = b {
            out.push((t.parts[i].0.clone(), b));
        }
    }
    out.extend(extra);
    out
}

/// The part a `.rels` part belongs to (`word/_rels/document.xml.rels` → `word/document.xml`).
pub fn rels_owner(rels: &str) -> String {
    let r = rels.trim_end_matches(".rels");
    match r.rfind("_rels/") {
        Some(p) => format!("{}{}", &r[..p], &r[p + 6..]),
        None => r.to_string(),
    }
}

pub fn find_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || hay.len() < needle.len() {
        return needle.is_empty();
    }
    hay.windows(needle.len()).any(|w| w == needle)
}
