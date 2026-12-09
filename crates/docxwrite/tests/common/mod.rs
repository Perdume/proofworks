//! Seeded random documents for the gate.
#![allow(dead_code)]

use docxwrite::*;

/// xorshift64*: small, seeded, reproducible.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
    pub fn chance(&mut self, per100: u64) -> bool {
        self.below(100) < per100
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}

/// Characters that stress XML escaping, text handling, URIs and Hangul.
pub const NASTY: &[char] = &[
    '<',
    '>',
    '&',
    '"',
    '\'',
    ']',
    '\t',
    '\n',
    '\r',
    '\0',
    '\u{1}',
    '\u{8}',
    '\u{B}',
    '\u{C}',
    '\u{1F}',
    '\u{7F}',
    '\u{85}',
    '\u{A0}',
    '\u{2028}',
    '\u{D7FF}',
    '\u{E000}',
    '\u{FEFF}',
    '\u{FFFD}',
    '\u{FFFE}',
    '\u{FFFF}',
    '\u{10FFFF}',
    '😀',
    '🚀',
    '漢',
    'ㄱ',
    'ㅏ',
    '①',
    '㉮',
    '·',
    '–',
    '\\',
    '|',
    ':',
    ';',
    '?',
    '#',
    '%',
    ' ',
    '{',
    '}',
    '^',
    '`',
    '[',
];

const WORDS: &[&str] = &[
    "가",
    "나다",
    "보고서",
    "학교",
    "공문",
    "운동장",
    "체육대회",
    "안전",
    "확인",
    "결과",
    "a",
    "b",
    "lorem",
    "ipsum",
    "x=1",
    "&amp;",
    "<w:t>",
    "]]>",
    "&#0;",
    "CDATA",
    "1.",
    "가.",
    "  ",
    "**",
    "#",
    "%41",
    "%zz",
    "%",
];

pub fn text(r: &mut Rng, max_words: u64) -> String {
    let mut s = String::new();
    for _ in 0..r.below(max_words + 1) {
        if r.chance(25) {
            s.push(*r.pick(NASTY));
        } else {
            s.push_str(r.pick(WORDS));
        }
        if r.chance(60) {
            s.push(' ');
        }
    }
    s
}

pub fn url(r: &mut Rng) -> String {
    let base = *r.pick(&[
        "https://example.com/",
        "http://예시.한국/경로",
        "mailto:a@b.kr",
        "#책갈피",
        "#",
        "https://x.y/?a=1&b=2;c#d",
        "file:///C:/문서/a b.docx",
        "",
    ]);
    let mut s = String::from(base);
    if r.chance(40) {
        s.push_str(&text(r, 2));
    }
    s
}

pub fn style(r: &mut Rng) -> Style {
    Style {
        bold: r.chance(25),
        italic: r.chance(20),
        underline: r.chance(10),
        strike: r.chance(10),
        code: r.chance(10),
        superscript: r.chance(5),
        subscript: r.chance(5),
        link: if r.chance(12) { Some(url(r)) } else { None },
        size: if r.chance(15) { *r.pick(&[0, 1, 800, 1000, 1550, 2400, 100_000_000]) } else { 0 },
        font: if r.chance(10) {
            String::from(*r.pick(&["바탕", "Times <&\"'>", "", "\u{1}"]))
        } else {
            String::new()
        },
    }
}

/// A 1×1 PNG.
pub const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49,
    0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00,
    0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];
/// A 1×1 GIF.
pub const GIF: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00,
    0x21, 0xF9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x02,
    0x02, 0x44, 0x01, 0x00, 0x3B,
];
/// A JPEG header (3 × 2 pixels; no image data).
pub const JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00,
    0x00, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x02, 0x00, 0x03, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xD9,
];

pub fn image(r: &mut Rng) -> Image {
    let data: Vec<u8> = match r.below(5) {
        0 | 1 => PNG.to_vec(),
        2 => GIF.to_vec(),
        3 => JPEG.to_vec(),
        _ => r.pick(&[&b"not a picture"[..], &b""[..], &b"BM"[..]]).to_vec(),
    };
    let size = |r: &mut Rng| *r.pick(&[0, 0, 1, 100, 7200, 50_000, 1_000_000, u32::MAX]);
    Image { data, width: size(r), height: size(r), alt: if r.chance(50) { text(r, 3) } else { String::new() } }
}

pub fn para_align(r: &mut Rng) -> ParaAlign {
    *r.pick(&[ParaAlign::Left, ParaAlign::Center, ParaAlign::Right, ParaAlign::Justify, ParaAlign::Distribute])
}

pub fn inlines(r: &mut Rng) -> Vec<Inline> {
    let mut v = Vec::new();
    for _ in 0..r.below(6) {
        if r.chance(8) {
            v.push(Inline::Break);
        } else {
            let st = if r.chance(50) { Style::default() } else { style(r) };
            v.push(Inline::Text { text: text(r, 6), style: st });
        }
    }
    v
}

pub fn blocks(r: &mut Rng, depth: u32, n: u64) -> Vec<Block> {
    (0..r.below(n + 1)).map(|_| block(r, depth)).collect()
}

pub fn table(r: &mut Rng) -> Block {
    table_at(r, 0)
}

/// A table; past the first level of blocks, sometimes with merged cells and
/// cells holding blocks (nested tables included, at most three deep).
pub fn table_at(r: &mut Rng, depth: u32) -> Block {
    let cols = r.below(5);
    let row = |r: &mut Rng| -> Vec<Cell> { (0..r.below(cols + 2)).map(|_| inlines(r)).collect() };
    let align =
        (0..r.below(cols + 1)).map(|_| *r.pick(&[Align::None, Align::Left, Align::Center, Align::Right])).collect();
    let header = if r.chance(60) { Some(row(r)) } else { None };
    let rows: Vec<Vec<Cell>> = (0..r.below(4)).map(|_| row(r)).collect();
    let nrows = rows.len() as u64 + u64::from(header.is_some());
    let mut t = Table { align, header, rows, ..Table::default() };
    if r.chance(40) {
        for _ in 0..r.below(4) {
            t.spans.push(Span {
                row: r.below(nrows + 1) as u32,
                col: r.below(cols + 2) as u32,
                rows: r.below(4) as u32,
                cols: r.below(4) as u32,
            });
        }
    }
    if r.chance(40) && depth < 3 {
        for _ in 0..r.below(4) {
            t.cells.push(BlockCell {
                row: r.below(nrows + 1) as u32,
                col: r.below(cols + 2) as u32,
                blocks: blocks(r, depth + 1, 3),
            });
        }
    }
    Block::Table(t)
}

pub fn block(r: &mut Rng, depth: u32) -> Block {
    // deep documents stay small: past depth 4 only lists (to pass nine levels),
    // paragraphs and leaves
    let k = if depth >= 4 { *r.pick(&[0, 1, 3, 4, 5, 9, 11]) } else { r.below(13) };
    match k {
        0 | 1 => Block::Paragraph(inlines(r)),
        2 => Block::Heading { level: r.below(8) as u8, content: inlines(r) },
        3 => Block::Code { lang: text(r, 1), text: text(r, 12) },
        4 => r.pick(&[Block::Rule, Block::PageBreak]).clone(),
        5 | 6 => Block::List(List {
            ordered: r.chance(50),
            start: *r.pick(&[0, 1, 1, 1, 3, 10, 99, 40000, u32::MAX]),
            items: (0..r.below(4))
                .map(|_| ListItem {
                    checked: *r.pick(&[None, None, Some(true), Some(false)]),
                    blocks: blocks(r, depth + 1, if depth >= 4 { 2 } else { 3 }),
                })
                .collect(),
        }),
        7 => Block::Quote(blocks(r, depth + 1, 3)),
        8 => table_at(r, depth),
        11 => Block::Aligned { align: para_align(r), content: inlines(r) },
        12 => Block::Image(image(r)),
        _ => Block::Paragraph(Vec::new()),
    }
}

/// Lists nested `levels` deep (past Word's nine levels), random kinds.
pub fn deep_list(r: &mut Rng, levels: u32) -> Block {
    let mut first = vec![Block::Paragraph(inlines(r))];
    if levels > 1 {
        first.push(deep_list(r, levels - 1));
    }
    Block::List(List {
        ordered: r.chance(50),
        start: *r.pick(&[1, 2]),
        items: vec![ListItem { checked: None, blocks: first }, ListItem { checked: None, blocks: blocks(r, 5, 2) }],
    })
}

/// A seeded random document; every 10th one also has touching tables and a
/// page break right before a table, another every 10th lists 11 levels deep.
pub fn doc(seed: u64) -> Doc {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut blocks = blocks(&mut r, 0, 12);
    if seed % 10 == 7 {
        blocks.push(deep_list(&mut r, 11));
    }
    if seed % 10 == 3 {
        blocks.push(Block::PageBreak);
        blocks.push(table(&mut r));
        blocks.push(table(&mut r));
    }
    Doc { title: text(&mut r, 3), blocks }
}

pub fn options(seed: u64) -> Options {
    let mut o = match seed % 3 {
        0 => Options::basic(),
        1 => Options::report(),
        _ => Options::gongmun(),
    };
    if seed % 5 == 0 {
        o.list_numbers = ListNumbers::Arabic;
    }
    if seed % 7 == 0 {
        o.link_urls = false;
    }
    if seed % 11 == 0 {
        o.page.landscape = true;
        o.creator = String::from("작성자 <&>");
        o.created = String::from("2026-12-09T10:00:00Z");
    }
    o
}
