//! Test fixtures: a small HWP 5.0 writer built from the format description, and a
//! compound file (CFB) writer, so tests need no downloaded documents. Copied from
//! hwp5read's tests/common (same bytes up to the `hwpconv fixtures` line), then
//! the documents these tests convert.
#![allow(dead_code)]

use std::collections::BTreeMap;

pub fn u16s(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub fn wstr(s: &str) -> Vec<u8> {
    let u = u16s(s);
    let mut v = (u.len() as u16).to_le_bytes().to_vec();
    for x in u {
        v.extend_from_slice(&x.to_le_bytes());
    }
    v
}

pub fn id(s: &[u8; 4]) -> u32 {
    ((s[0] as u32) << 24) | ((s[1] as u32) << 16) | ((s[2] as u32) << 8) | (s[3] as u32)
}

/// A record stream.
#[derive(Default, Clone)]
pub struct W {
    pub b: Vec<u8>,
}

impl W {
    pub fn rec(&mut self, tag: u16, level: u16, data: &[u8]) {
        let size = data.len();
        if size >= 0xFFF {
            let h = (tag as u32) | ((level as u32) << 10) | (0xFFF << 20);
            self.b.extend_from_slice(&h.to_le_bytes());
            self.b.extend_from_slice(&(size as u32).to_le_bytes());
        } else {
            let h = (tag as u32) | ((level as u32) << 10) | ((size as u32) << 20);
            self.b.extend_from_slice(&h.to_le_bytes());
        }
        self.b.extend_from_slice(data);
    }
}

/// Pieces of a paragraph's text.
#[derive(Clone)]
pub enum T<'a> {
    S(&'a str),
    /// Extended or inline control: code and id (8 units).
    C(u16, &'a [u8; 4]),
    Tab,
    Br,
    /// Raw UTF-16 unit(s).
    U(&'a [u16]),
    /// Switch character shape at this point.
    Shape(u32),
}

/// Paragraph options.
#[derive(Clone, Copy, Default)]
pub struct P {
    pub shape: u16,
    pub style: u8,
    pub cs: u32,
    pub last: bool,
}

/// Write PARA_HEADER, PARA_TEXT, PARA_CHAR_SHAPE at `level`; the caller then
/// writes the paragraph's CTRL_HEADERs at `level + 1`.
pub fn para(w: &mut W, level: u16, items: &[T], p: P) {
    let mut units: Vec<u16> = Vec::new();
    let mut shapes: Vec<(u32, u32)> = vec![(0, p.cs)];
    for it in items {
        match it {
            T::S(s) => units.extend(u16s(s)),
            T::C(code, cid) => {
                let v = id(cid);
                units.extend_from_slice(&[*code, v as u16, (v >> 16) as u16, 0, 0, 0, 0, *code]);
            }
            T::Tab => units.extend_from_slice(&[9, 0, 0, 0, 0, 0, 0, 9]),
            T::Br => units.push(10),
            T::U(u) => units.extend_from_slice(u),
            T::Shape(cs) => {
                let pos = units.len() as u32;
                if shapes.last().map(|x| x.0) == Some(pos) {
                    shapes.pop();
                }
                shapes.push((pos, *cs));
            }
        }
    }
    units.push(13);
    let mut h = Vec::new();
    let n = units.len() as u32 | if p.last { 0x8000_0000 } else { 0 };
    h.extend_from_slice(&n.to_le_bytes());
    h.extend_from_slice(&0u32.to_le_bytes());
    h.extend_from_slice(&p.shape.to_le_bytes());
    h.push(p.style);
    h.push(0);
    h.extend_from_slice(&(shapes.len() as u16).to_le_bytes());
    h.extend_from_slice(&0u16.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes());
    h.extend_from_slice(&0u32.to_le_bytes());
    w.rec(66, level, &h);
    if units.len() > 1 {
        let t: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        w.rec(67, level + 1, &t);
    }
    let cs: Vec<u8> = shapes
        .iter()
        .flat_map(|(a, b)| a.to_le_bytes().into_iter().chain(b.to_le_bytes()))
        .collect();
    w.rec(68, level + 1, &cs);
}

/// A plain paragraph of text.
pub fn text(w: &mut W, level: u16, s: &str) {
    para(w, level, &[T::S(s)], P::default());
}

/// Common object properties (CTRL_HEADER of tbl, gso, eqed) after the id.
pub fn common(
    cid: &[u8; 4],
    treat_as_char: bool,
    width: u32,
    height: u32,
    desc: Option<&str>,
) -> Vec<u8> {
    let mut d = id(cid).to_le_bytes().to_vec();
    d.extend_from_slice(&(treat_as_char as u32).to_le_bytes());
    d.extend_from_slice(&0u32.to_le_bytes());
    d.extend_from_slice(&0u32.to_le_bytes());
    d.extend_from_slice(&width.to_le_bytes());
    d.extend_from_slice(&height.to_le_bytes());
    d.extend_from_slice(&0i32.to_le_bytes());
    d.extend_from_slice(&[0u8; 8]);
    d.extend_from_slice(&0u32.to_le_bytes());
    d.extend_from_slice(&0i32.to_le_bytes());
    if let Some(s) = desc {
        d.extend_from_slice(&wstr(s));
    }
    d
}

pub fn list_header(paras: u16, extra: &[u8]) -> Vec<u8> {
    let mut d = (paras as u32).to_le_bytes().to_vec();
    d.extend_from_slice(&0u32.to_le_bytes());
    d.extend_from_slice(extra);
    d
}

pub fn cell_header(paras: u16, col: u16, row: u16, cs: u16, rs: u16) -> Vec<u8> {
    let mut e = Vec::new();
    for v in [col, row, cs, rs] {
        e.extend_from_slice(&v.to_le_bytes());
    }
    e.extend_from_slice(&1000u32.to_le_bytes());
    e.extend_from_slice(&300u32.to_le_bytes());
    e.extend_from_slice(&[141, 0, 141, 0, 141, 0, 141, 0]);
    e.extend_from_slice(&1u16.to_le_bytes());
    list_header(paras, &e)
}

pub fn table_rec(rows: u16, cols: u16, row_sizes: &[u16]) -> Vec<u8> {
    let mut d = 0x0400_0006u32.to_le_bytes().to_vec();
    d.extend_from_slice(&rows.to_le_bytes());
    d.extend_from_slice(&cols.to_le_bytes());
    d.extend_from_slice(&0u16.to_le_bytes());
    d.extend_from_slice(&[141, 0, 141, 0, 141, 0, 141, 0]);
    for r in row_sizes {
        d.extend_from_slice(&r.to_le_bytes());
    }
    d.extend_from_slice(&1u16.to_le_bytes());
    d.extend_from_slice(&0u16.to_le_bytes());
    d
}

/// A cell for [`table`]: position, spans, paragraph texts.
pub struct C<'a> {
    pub row: u16,
    pub col: u16,
    pub rs: u16,
    pub cs: u16,
    pub paras: Vec<&'a str>,
}

pub fn c<'a>(row: u16, col: u16, paras: &[&'a str]) -> C<'a> {
    C {
        row,
        col,
        rs: 1,
        cs: 1,
        paras: paras.to_vec(),
    }
}

/// Write a whole table control at `level` (the level of the paragraph's children).
/// `nested(level, cell_index, w)` may add extra records inside a cell after its paragraphs.
pub fn table(
    w: &mut W,
    level: u16,
    rows: u16,
    cols: u16,
    cells: &[C],
    caption: Option<(&str, u32)>,
) {
    w.rec(71, level, &common(b"tbl ", false, 20000, 2000, None));
    if let Some((cap, side)) = caption {
        let mut e = side.to_le_bytes().to_vec();
        e.extend_from_slice(&8000u32.to_le_bytes());
        e.extend_from_slice(&850u16.to_le_bytes());
        e.extend_from_slice(&40000u32.to_le_bytes());
        w.rec(72, level + 1, &list_header(1, &e));
        para(
            w,
            level + 1,
            &[T::S(cap)],
            P {
                last: true,
                ..P::default()
            },
        );
    }
    let mut sizes = vec![0u16; rows as usize];
    for c in cells {
        if (c.row as usize) < sizes.len() {
            sizes[c.row as usize] += 1;
        }
    }
    w.rec(77, level + 1, &table_rec(rows, cols, &sizes));
    for c in cells {
        w.rec(
            72,
            level + 1,
            &cell_header(c.paras.len() as u16, c.col, c.row, c.cs, c.rs),
        );
        let n = c.paras.len();
        for (k, p) in c.paras.iter().enumerate() {
            para(
                w,
                level + 1,
                &[T::S(p)],
                P {
                    last: k + 1 == n,
                    ..P::default()
                },
            );
        }
    }
}

/// Header/footer or footnote/endnote control with one list of paragraphs.
pub fn list_ctrl(w: &mut W, level: u16, cid: &[u8; 4], prop: u32, paras: &[&str]) {
    let mut d = id(cid).to_le_bytes().to_vec();
    d.extend_from_slice(&prop.to_le_bytes());
    d.extend_from_slice(&[0u8; 8]);
    w.rec(71, level, &d);
    w.rec(72, level + 1, &list_header(paras.len() as u16, &[0u8; 16]));
    for (k, p) in paras.iter().enumerate() {
        para(
            w,
            level + 1,
            &[T::S(p)],
            P {
                last: k + 1 == paras.len(),
                ..P::default()
            },
        );
    }
}

pub fn picture(w: &mut W, level: u16, bin_item: u16, width: u32, height: u32, desc: Option<&str>) {
    w.rec(71, level, &common(b"gso ", true, width, height, desc));
    let mut sc = Vec::new();
    sc.extend_from_slice(&id(b"$pic").to_le_bytes());
    sc.extend_from_slice(&id(b"$pic").to_le_bytes());
    sc.extend_from_slice(&[0u8; 188]);
    w.rec(76, level + 1, &sc);
    let mut pic = vec![0u8; 71];
    pic.extend_from_slice(&bin_item.to_le_bytes());
    w.rec(85, level + 2, &pic);
}

pub fn text_box(w: &mut W, level: u16, paras: &[&str]) {
    w.rec(71, level, &common(b"gso ", false, 10000, 5000, None));
    let mut sc = Vec::new();
    sc.extend_from_slice(&id(b"$rec").to_le_bytes());
    sc.extend_from_slice(&id(b"$rec").to_le_bytes());
    sc.extend_from_slice(&[0u8; 188]);
    w.rec(76, level + 1, &sc);
    w.rec(72, level + 2, &list_header(paras.len() as u16, &[0u8; 16]));
    for (k, p) in paras.iter().enumerate() {
        para(
            w,
            level + 2,
            &[T::S(p)],
            P {
                last: k + 1 == paras.len(),
                ..P::default()
            },
        );
    }
    w.rec(79, level + 2, &[0u8; 33]);
}

/// Section definition control with outline numbering id and footnote/endnote shapes.
pub fn secd(w: &mut W, level: u16, outline_numbering: u16) {
    let mut d = id(b"secd").to_le_bytes().to_vec();
    d.extend_from_slice(&0u32.to_le_bytes());
    d.extend_from_slice(&[0u8; 6]);
    d.extend_from_slice(&8000u32.to_le_bytes());
    d.extend_from_slice(&outline_numbering.to_le_bytes());
    d.extend_from_slice(&[0u8; 20]);
    w.rec(71, level, &d);
    w.rec(73, level + 1, &[0u8; 40]);
    for _ in 0..2 {
        let mut f = 0u32.to_le_bytes().to_vec();
        f.extend_from_slice(&0u16.to_le_bytes());
        f.extend_from_slice(&0u16.to_le_bytes());
        f.extend_from_slice(&(b')' as u16).to_le_bytes());
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&[0u8; 16]);
        w.rec(74, level + 1, &f);
    }
}

/// Character shape: size (1/100 pt), property bits (bit 0 italic, bit 1 bold, …), font index.
pub fn char_shape(size: i32, prop: u32, font: u16) -> Vec<u8> {
    let mut d = Vec::new();
    for _ in 0..7 {
        d.extend_from_slice(&font.to_le_bytes());
    }
    d.extend_from_slice(&[100; 7]);
    d.extend_from_slice(&[0; 7]);
    d.extend_from_slice(&[100; 7]);
    d.extend_from_slice(&[0; 7]);
    d.extend_from_slice(&size.to_le_bytes());
    d.extend_from_slice(&prop.to_le_bytes());
    d.extend_from_slice(&[0, 0]);
    d.extend_from_slice(&[0u8; 16]);
    d.extend_from_slice(&0u16.to_le_bytes());
    d.extend_from_slice(&0u32.to_le_bytes());
    d
}

/// Paragraph shape: alignment (0 justify, 1 left, 2 right, 3 center), heading kind
/// (0 none, 1 outline, 2 numbering, 3 bullet), level 0..6, numbering or bullet id.
pub fn para_shape(align: u32, head: u32, level: u32, num_id: u16) -> Vec<u8> {
    let p1 = (align << 2) | (head << 23) | (level << 25);
    let mut d = p1.to_le_bytes().to_vec();
    d.extend_from_slice(&[0u8; 24]);
    d.extend_from_slice(&160i32.to_le_bytes()[..2]); // padding to offset 30 (tab def u16 at 28)
    d.extend_from_slice(&num_id.to_le_bytes());
    d.extend_from_slice(&0u16.to_le_bytes());
    d.extend_from_slice(&[0u8; 8]);
    d.extend_from_slice(&[0u8; 12]);
    d
}

pub fn numbering(levels: &[(&str, u8)], starts: Option<[u32; 7]>) -> Vec<u8> {
    let mut d = Vec::new();
    for k in 0..7 {
        let (fmt, shape) = levels.get(k).copied().unwrap_or(("", 0));
        let prop = 0x0Cu32 | ((shape as u32) << 5);
        d.extend_from_slice(&prop.to_le_bytes());
        d.extend_from_slice(&0u16.to_le_bytes());
        d.extend_from_slice(&50u16.to_le_bytes());
        d.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        d.extend_from_slice(&wstr(fmt));
    }
    d.extend_from_slice(&0u16.to_le_bytes());
    if let Some(s) = starts {
        for v in s {
            d.extend_from_slice(&v.to_le_bytes());
        }
    }
    d
}

pub fn bullet(c: char) -> Vec<u8> {
    let mut d = vec![0u8; 12];
    d.extend_from_slice(&(c as u32 as u16).to_le_bytes());
    d.extend_from_slice(&0i32.to_le_bytes());
    d.extend_from_slice(&[0u8; 4]);
    d.extend_from_slice(&0u16.to_le_bytes());
    d
}

pub fn style(name: &str, ps: u16) -> Vec<u8> {
    let mut d = wstr(name);
    d.extend_from_slice(&wstr(""));
    d.push(0);
    d.push(0);
    d.extend_from_slice(&1042i16.to_le_bytes());
    d.extend_from_slice(&ps.to_le_bytes());
    d.extend_from_slice(&0u16.to_le_bytes());
    d.extend_from_slice(&0u16.to_le_bytes());
    d
}

/// DocInfo contents for the fixtures.
pub struct Info {
    pub sections: u16,
    pub fonts: Vec<&'static str>,
    pub char_shapes: Vec<Vec<u8>>,
    pub para_shapes: Vec<Vec<u8>>,
    pub numberings: Vec<Vec<u8>>,
    pub bullets: Vec<Vec<u8>>,
    pub styles: Vec<Vec<u8>>,
    pub bins: Vec<(u16, &'static str)>,
}

impl Default for Info {
    fn default() -> Self {
        Info {
            sections: 1,
            fonts: vec!["함초롬바탕", "맑은 고딕"],
            char_shapes: vec![
                char_shape(1000, 0, 0),
                char_shape(1000, 2, 0),
                char_shape(1200, 1, 1),
                char_shape(900, (1 << 2) | (1 << 18), 0),
            ],
            para_shapes: vec![
                para_shape(0, 0, 0, 0),
                para_shape(3, 0, 0, 0),
                para_shape(0, 1, 0, 0),
                para_shape(0, 1, 1, 0),
                para_shape(0, 3, 0, 1),
                para_shape(0, 2, 0, 2),
                para_shape(0, 2, 1, 2),
                para_shape(2, 0, 0, 0),
            ],
            numberings: vec![
                numbering(
                    &[
                        ("^1.", 0),
                        ("^2.", 8),
                        ("^3)", 0),
                        ("^4)", 8),
                        ("(^5)", 0),
                        ("(^6)", 8),
                        ("^7", 1),
                    ],
                    Some([1; 7]),
                ),
                numbering(&[("^1)", 1), ("^1-^2", 4)], Some([3, 1, 1, 1, 1, 1, 1])),
            ],
            bullets: vec![bullet('●')],
            styles: vec![style("바탕글", 0), style("본문", 0), style("개요 1", 2)],
            bins: vec![(1, "png"), (2, "jpg")],
        }
    }
}

pub fn docinfo(info: &Info) -> Vec<u8> {
    let mut w = W::default();
    let mut dp = Vec::new();
    dp.extend_from_slice(&info.sections.to_le_bytes());
    for _ in 0..6 {
        dp.extend_from_slice(&1u16.to_le_bytes());
    }
    dp.extend_from_slice(&[0u8; 12]);
    w.rec(16, 0, &dp);
    let mut idm = Vec::new();
    let nf = info.fonts.len() as i32;
    let counts = [
        info.bins.len() as i32,
        nf,
        nf,
        nf,
        nf,
        nf,
        nf,
        nf,
        1,
        info.char_shapes.len() as i32,
        1,
        info.numberings.len() as i32,
        info.bullets.len() as i32,
        info.para_shapes.len() as i32,
        info.styles.len() as i32,
        0,
        0,
        0,
    ];
    for c in counts {
        idm.extend_from_slice(&c.to_le_bytes());
    }
    w.rec(17, 0, &idm);
    for (bid, ext) in &info.bins {
        let mut d = 1u16.to_le_bytes().to_vec();
        d.extend_from_slice(&bid.to_le_bytes());
        d.extend_from_slice(&wstr(ext));
        w.rec(18, 1, &d);
    }
    for _lang in 0..7 {
        for f in &info.fonts {
            let mut d = vec![0u8];
            d.extend_from_slice(&wstr(f));
            w.rec(19, 1, &d);
        }
    }
    w.rec(20, 1, &[0u8; 40]);
    for cs in &info.char_shapes {
        w.rec(21, 1, cs);
    }
    w.rec(22, 1, &[0u8; 8]);
    for n in &info.numberings {
        w.rec(23, 1, n);
    }
    for b in &info.bullets {
        w.rec(24, 1, b);
    }
    for p in &info.para_shapes {
        w.rec(25, 1, p);
    }
    for s in &info.styles {
        w.rec(26, 1, s);
    }
    w.b
}

pub fn file_header(prop: u32, version: u32) -> Vec<u8> {
    let mut h = vec![0u8; 256];
    h[..17].copy_from_slice(b"HWP Document File");
    h[32..36].copy_from_slice(&version.to_le_bytes());
    h[36..40].copy_from_slice(&prop.to_le_bytes());
    h
}

/// Streams of a document: FileHeader, DocInfo, sections; compressed with zipkit's
/// deflate when `compress`.
pub fn streams(
    info: &Info,
    sections: &[Vec<u8>],
    prop_extra: u32,
    compress: bool,
) -> BTreeMap<String, Vec<u8>> {
    let z = |b: Vec<u8>| {
        if compress {
            zipkit::deflate::deflate(&b, 6)
        } else {
            b
        }
    };
    let mut m = BTreeMap::new();
    m.insert(
        "FileHeader".to_string(),
        file_header(prop_extra | compress as u32, 0x0501_0101),
    );
    m.insert("DocInfo".to_string(), z(docinfo(info)));
    for (k, s) in sections.iter().enumerate() {
        m.insert(format!("BodyText/Section{k}"), z(s.clone()));
    }
    for (bid, ext) in &info.bins {
        m.insert(
            format!("BinData/BIN{bid:04X}.{ext}"),
            vec![0x89, b'P', b'N', b'G'],
        );
    }
    m.insert(
        "PrvText".to_string(),
        u16s("미리보기")
            .iter()
            .flat_map(|u| u.to_le_bytes())
            .collect(),
    );
    m
}

pub fn read_map(m: &BTreeMap<String, Vec<u8>>) -> Result<hwp5read::Document, hwp5read::Error> {
    let f = |name: &str| m.get(name).map(|v| v.as_slice());
    hwp5read::open(&f)
}

// ---------------------------------------------------------------------------
// Compound file writer (MS-CFB version 3 or 4): storages from `/` in names,
// streams under 4096 bytes in the mini stream.

const FREE: u32 = 0xFFFF_FFFF;
const ENDC: u32 = 0xFFFF_FFFE;
const FATSECT: u32 = 0xFFFF_FFFD;

pub fn cfb(streams: &BTreeMap<String, Vec<u8>>, shift: u32) -> Vec<u8> {
    let ss = 1usize << shift;
    // Directory: root, storages, streams.
    struct E {
        name: String,
        kind: u8,
        parent: usize,
        data: Vec<u8>,
        start: u32,
    }
    let mut ents: Vec<E> = vec![E {
        name: "Root Entry".into(),
        kind: 5,
        parent: usize::MAX,
        data: vec![],
        start: ENDC,
    }];
    let mut dirs: BTreeMap<String, usize> = BTreeMap::new();
    for (path, data) in streams {
        let parts: Vec<&str> = path.split('/').collect();
        let mut parent = 0usize;
        let mut acc = String::new();
        for p in &parts[..parts.len() - 1] {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(p);
            parent = *dirs.entry(acc.clone()).or_insert_with(|| {
                ents.push(E {
                    name: p.to_string(),
                    kind: 1,
                    parent,
                    data: vec![],
                    start: 0,
                });
                ents.len() - 1
            });
        }
        ents.push(E {
            name: parts[parts.len() - 1].to_string(),
            kind: 2,
            parent,
            data: data.clone(),
            start: ENDC,
        });
    }
    // Mini stream.
    let mut mini = Vec::new();
    let mut minifat: Vec<u32> = Vec::new();
    for e in ents.iter_mut() {
        if e.kind == 2 && e.data.len() < 4096 && !e.data.is_empty() {
            let first = (mini.len() / 64) as u32;
            let n = e.data.len().div_ceil(64);
            for k in 0..n {
                minifat.push(if k + 1 == n {
                    ENDC
                } else {
                    first + k as u32 + 1
                });
            }
            mini.extend_from_slice(&e.data);
            mini.resize(mini.len().div_ceil(64) * 64, 0);
            e.start = first;
        }
    }
    // Sector plan: FAT sectors first, then directory, mini FAT, mini stream, big streams.
    let dir_bytes = ents.len().div_ceil(ss / 128) * ss;
    let minifat_bytes: Vec<u8> = minifat.iter().flat_map(|v| v.to_le_bytes()).collect();
    let nsec = |n: usize| n.div_ceil(ss);
    let big: Vec<usize> = (0..ents.len())
        .filter(|&i| ents[i].kind == 2 && ents[i].data.len() >= 4096)
        .collect();
    let mut content = nsec(dir_bytes) + nsec(minifat_bytes.len()) + nsec(mini.len());
    for &i in &big {
        content += nsec(ents[i].data.len());
    }
    let per = ss / 4;
    let mut nfat = 1;
    while nfat * per < content + nfat {
        nfat += 1;
    }
    assert!(nfat <= 109, "fixture too large for header DIFAT");
    let mut fat = vec![FREE; nfat * per];
    for f in fat.iter_mut().take(nfat) {
        *f = FATSECT;
    }
    let mut next = nfat as u32;
    let mut body: Vec<u8> = Vec::new();
    let mut place = |data: &[u8], fat: &mut Vec<u32>, body: &mut Vec<u8>| -> u32 {
        if data.is_empty() {
            return ENDC;
        }
        let n = nsec(data.len()) as u32;
        let first = next;
        for k in 0..n {
            fat[(first + k) as usize] = if k + 1 == n { ENDC } else { first + k + 1 };
        }
        body.extend_from_slice(data);
        body.resize(body.len().div_ceil(ss) * ss, 0);
        next += n;
        first
    };
    let mut dir = vec![0u8; dir_bytes];
    let dir_start = place(&dir, &mut fat, &mut body);
    let minifat_start = place(&minifat_bytes, &mut fat, &mut body);
    let mini_start = place(&mini, &mut fat, &mut body);
    ents[0].start = mini_start;
    for &i in &big {
        let d = ents[i].data.clone();
        ents[i].start = place(&d, &mut fat, &mut body);
    }
    // Tree: each storage's children chained through right siblings.
    let mut child = vec![FREE; ents.len()];
    let mut right = vec![FREE; ents.len()];
    let mut last: BTreeMap<usize, usize> = BTreeMap::new();
    for (i, e) in ents.iter().enumerate().skip(1) {
        let p = e.parent;
        match last.get(&p) {
            None => child[p] = i as u32,
            Some(&prev) => right[prev] = i as u32,
        }
        last.insert(p, i);
    }
    for (i, e) in ents.iter().enumerate() {
        let o = i * 128;
        let name = u16s(&e.name);
        for (k, u) in name.iter().enumerate() {
            dir[o + 2 * k..o + 2 * k + 2].copy_from_slice(&u.to_le_bytes());
        }
        dir[o + 64..o + 66].copy_from_slice(&(((name.len() + 1) * 2) as u16).to_le_bytes());
        dir[o + 66] = e.kind;
        dir[o + 67] = 1;
        dir[o + 68..o + 72].copy_from_slice(&FREE.to_le_bytes());
        dir[o + 72..o + 76].copy_from_slice(&right[i].to_le_bytes());
        dir[o + 76..o + 80].copy_from_slice(&child[i].to_le_bytes());
        let (start, size) = match e.kind {
            5 => (mini_start, mini.len() as u64),
            2 => (e.start, e.data.len() as u64),
            _ => (0, 0),
        };
        dir[o + 116..o + 120].copy_from_slice(&start.to_le_bytes());
        dir[o + 120..o + 128].copy_from_slice(&size.to_le_bytes());
    }
    for e in dir.chunks_mut(128).skip(ents.len()) {
        e[68..80].copy_from_slice(&[0xFF; 12]);
    }
    let dsec = dir_start as usize - nfat;
    body[dsec * ss..dsec * ss + dir.len()].copy_from_slice(&dir);
    // Header.
    let mut h = vec![0u8; ss];
    h[..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    h[24..26].copy_from_slice(&0x3Eu16.to_le_bytes());
    h[26..28].copy_from_slice(&(if shift == 12 { 4u16 } else { 3u16 }).to_le_bytes());
    h[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes());
    h[30..32].copy_from_slice(&(shift as u16).to_le_bytes());
    h[32..34].copy_from_slice(&6u16.to_le_bytes());
    h[44..48].copy_from_slice(&(nfat as u32).to_le_bytes());
    h[48..52].copy_from_slice(&dir_start.to_le_bytes());
    h[56..60].copy_from_slice(&4096u32.to_le_bytes());
    h[60..64].copy_from_slice(&minifat_start.to_le_bytes());
    h[64..68].copy_from_slice(&(nsec(minifat_bytes.len()) as u32).to_le_bytes());
    h[68..72].copy_from_slice(&ENDC.to_le_bytes());
    for k in 0..109 {
        let v = if k < nfat { k as u32 } else { FREE };
        h[76 + 4 * k..80 + 4 * k].copy_from_slice(&v.to_le_bytes());
    }
    let mut out = h;
    let fat_bytes: Vec<u8> = fat.iter().flat_map(|v| v.to_le_bytes()).collect();
    out.extend_from_slice(&fat_bytes);
    out.extend_from_slice(&body);
    out
}

// ---------------------------------------------------------------------------
// hwpconv fixtures

/// A 1x1 PNG (red pixel).
pub const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// The start of a JPEG (enough for the format to be recognised).
pub const JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, 0xFF,
    0xD9,
];

/// hwp5read's synthetic section (runs, outline numbers, bullets, numbering, a
/// table with a caption and merged cells, header/footer, footnote/endnote, a
/// picture, a text box, breaks, old Hangul, auto number, ruby, link, hidden
/// comment, equation, unknown control, a nested table, right alignment).
pub fn section0() -> Vec<u8> {
    let mut w = W::default();
    // 0: section definition + runs, centred, style 본문
    para(
        &mut w,
        0,
        &[
            T::C(2, b"secd"),
            T::S("첫 문단 "),
            T::Shape(1),
            T::S("굵게"),
            T::Shape(2),
            T::S("기울임"),
            T::Shape(0),
            T::S(" 보통"),
        ],
        P {
            shape: 1,
            style: 1,
            ..P::default()
        },
    );
    secd(&mut w, 1, 1);
    // 1..5: outline numbering 1. 가. 나. 2. 가.
    for (ps, t) in [
        (2u16, "개요 하나"),
        (3, "개요 둘"),
        (3, "개요 셋"),
        (2, "개요 넷"),
        (3, "개요 다섯"),
    ] {
        para(
            &mut w,
            0,
            &[T::S(t)],
            P {
                shape: ps,
                style: 2,
                ..P::default()
            },
        );
    }
    // 6: bullet, 7..9: numbering 2 (starts at 3, circled)
    para(
        &mut w,
        0,
        &[T::S("글머리")],
        P {
            shape: 4,
            ..P::default()
        },
    );
    para(
        &mut w,
        0,
        &[T::S("번호 하나")],
        P {
            shape: 5,
            ..P::default()
        },
    );
    para(
        &mut w,
        0,
        &[T::S("번호 둘째 수준")],
        P {
            shape: 6,
            ..P::default()
        },
    );
    para(
        &mut w,
        0,
        &[T::S("번호 둘")],
        P {
            shape: 5,
            ..P::default()
        },
    );
    // 10: text, table with caption and merged cells, text
    para(
        &mut w,
        0,
        &[T::S("표 앞"), T::C(11, b"tbl "), T::S("표 뒤")],
        P::default(),
    );
    table(
        &mut w,
        1,
        3,
        3,
        &[
            C {
                row: 0,
                col: 0,
                rs: 1,
                cs: 2,
                paras: vec!["가로 합침"],
            },
            c(0, 2, &["C0"]),
            C {
                row: 1,
                col: 0,
                rs: 2,
                cs: 1,
                paras: vec!["세로", "합침"],
            },
            c(1, 1, &["B1"]),
            c(1, 2, &["C1"]),
            c(2, 1, &["B2"]),
            c(2, 2, &["C2"]),
        ],
        Some(("표 캡션", 2)),
    );
    // 11: header (odd pages) and footer in an otherwise empty paragraph
    para(
        &mut w,
        0,
        &[T::C(16, b"head"), T::C(16, b"foot")],
        P::default(),
    );
    list_ctrl(&mut w, 1, b"head", 2, &["머리말 글"]);
    list_ctrl(&mut w, 1, b"foot", 0, &["꼬리말 글"]);
    // 12: footnote and endnote
    para(
        &mut w,
        0,
        &[
            T::S("각주 붙은 문장"),
            T::C(17, b"fn  "),
            T::S(" 그리고 미주"),
            T::C(17, b"en  "),
        ],
        P::default(),
    );
    list_ctrl(&mut w, 1, b"fn  ", 0, &["각주 내용"]);
    list_ctrl(&mut w, 1, b"en  ", 0, &["미주 내용", "둘째 줄"]);
    // 13: picture, 14: text box
    para(&mut w, 0, &[T::C(11, b"gso ")], P::default());
    picture(&mut w, 1, 2, 7200, 3600, Some("로고"));
    para(
        &mut w,
        0,
        &[T::S("상자 앞"), T::C(11, b"gso ")],
        P::default(),
    );
    text_box(&mut w, 1, &["글상자 하나", "글상자 둘"]);
    // 15: tab, line break, hyphen, non-breaking and fixed-width spaces
    para(
        &mut w,
        0,
        &[
            T::S("가"),
            T::Tab,
            T::S("나"),
            T::Br,
            T::S("다"),
            T::U(&[24]),
            T::S("라"),
            T::U(&[30]),
            T::S("마"),
            T::U(&[31]),
            T::S("바"),
        ],
        P::default(),
    );
    // 16: PUA old Hangul, 17: astral character
    para(
        &mut w,
        0,
        &[T::U(&[0xF53A]), T::S("글 옛한글")],
        P::default(),
    );
    para(&mut w, 0, &[T::S("𠀀 확장 한자")], P::default());
    // 18: auto number (table 7), ruby, field, hidden comment, equation, unknown control
    para(
        &mut w,
        0,
        &[
            T::S("표 "),
            T::C(18, b"atno"),
            T::S(", "),
            T::C(23, b"tdut"),
            T::S(", "),
            T::C(3, b"%hlk"),
            T::S("링크"),
            T::C(4, b"\0\0\0\0"),
            T::C(15, b"tcmt"),
            T::C(11, b"eqed"),
            T::C(21, b"xyzw"),
            T::S(" 끝"),
        ],
        P::default(),
    );
    let mut a = id(b"atno").to_le_bytes().to_vec();
    a.extend_from_slice(&4u32.to_le_bytes());
    a.extend_from_slice(&7u16.to_le_bytes());
    a.extend_from_slice(&[0u8; 6]);
    w.rec(71, 1, &a);
    let mut t = id(b"tdut").to_le_bytes().to_vec();
    t.extend_from_slice(&wstr("본말"));
    t.extend_from_slice(&wstr("덧말"));
    w.rec(71, 1, &t);
    let mut h = id(b"%hlk").to_le_bytes().to_vec();
    h.extend_from_slice(&[0u8; 5]);
    h.extend_from_slice(&wstr("https://example.org/;1;0;0;"));
    w.rec(71, 1, &h);
    list_ctrl(&mut w, 1, b"tcmt", 0, &["숨은 설명 글"]);
    w.rec(71, 1, &common(b"eqed", true, 100, 100, None));
    w.rec(88, 2, &[0u8; 10]);
    w.rec(71, 1, &id(b"xyzw").to_le_bytes());
    // 19: nested table: one cell whose paragraph holds a 1x2 table
    para(&mut w, 0, &[T::C(11, b"tbl ")], P::default());
    w.rec(71, 1, &common(b"tbl ", true, 1000, 1000, None));
    w.rec(77, 2, &table_rec(1, 1, &[1]));
    w.rec(72, 2, &cell_header(1, 0, 0, 1, 1));
    para(
        &mut w,
        2,
        &[T::S("바깥"), T::C(11, b"tbl ")],
        P {
            last: true,
            ..P::default()
        },
    );
    table(
        &mut w,
        3,
        1,
        2,
        &[c(0, 0, &["안1"]), c(0, 1, &["안2"])],
        None,
    );
    // 20: right aligned, last paragraph
    para(
        &mut w,
        0,
        &[T::S("오른쪽")],
        P {
            shape: 7,
            last: true,
            ..P::default()
        },
    );
    w.b
}

/// A second section: text that needs Markdown escapes, underline and
/// strikeout, a picture with a real PNG, one whose data is not a picture.
pub fn section1() -> Vec<u8> {
    let mut w = W::default();
    para(
        &mut w,
        0,
        &[T::S(
            "# 제목 아님 *별* _밑_ [괄호] <꺾쇠> | 막대 ~물결~ & ! `역`",
        )],
        P::default(),
    );
    para(&mut w, 0, &[T::S("1. 번호 아님")], P::default());
    para(&mut w, 0, &[T::S("- 목록 아님")], P::default());
    para(
        &mut w,
        0,
        &[
            T::S("보통 "),
            T::Shape(3),
            T::S("밑줄과 취소선"),
            T::Shape(0),
            T::S(" 끝"),
        ],
        P::default(),
    );
    para(&mut w, 0, &[T::C(11, b"gso ")], P::default());
    picture(&mut w, 1, 1, 7200, 7200, Some("빨간 점"));
    para(
        &mut w,
        0,
        &[T::S("깨진 그림"), T::C(11, b"gso ")],
        P::default(),
    );
    picture(&mut w, 1, 3, 7200, 7200, None);
    para(
        &mut w,
        0,
        &[T::S("둘째 구역 끝")],
        P {
            last: true,
            ..P::default()
        },
    );
    w.b
}

/// Streams of the fixture document: compressed or not, with `prop_extra` in
/// the file header (bit 1 password, bit 2 distribution).
pub fn fixture_streams(compress: bool, prop_extra: u32) -> BTreeMap<String, Vec<u8>> {
    let mut info = Info {
        sections: 2,
        ..Info::default()
    };
    info.bins.push((3, "png"));
    let mut m = streams(&info, &[section0(), section1()], prop_extra, compress);
    // 한글 deflates BinData in compressed documents
    let z = |b: &[u8]| {
        if compress {
            zipkit::deflate::deflate(b, 6)
        } else {
            b.to_vec()
        }
    };
    m.insert("BinData/BIN0001.png".into(), z(PNG));
    m.insert("BinData/BIN0002.jpg".into(), z(JPEG));
    m.insert("BinData/BIN0003.png".into(), b"not a picture".to_vec());
    m
}

/// The fixture as a `.hwp` file (compound file, version 3).
pub fn fixture(compress: bool) -> Vec<u8> {
    cfb(&fixture_streams(compress, 0), 9)
}

/// A file with `prop_extra` set in its header (locked documents).
pub fn fixture_with(prop_extra: u32) -> Vec<u8> {
    cfb(&fixture_streams(true, prop_extra), 9)
}

/// Entries of a ZIP: (name, method, data).
pub fn unzip(bytes: &[u8]) -> Vec<(String, u16, Vec<u8>)> {
    let a = zipkit::read::Archive::open(bytes).expect("a ZIP");
    a.entries
        .iter()
        .map(|e| {
            let data = a.extract(bytes, e, 64 << 20).expect("entry data");
            (String::from_utf8(e.name.clone()).unwrap(), e.method, data)
        })
        .collect()
}
