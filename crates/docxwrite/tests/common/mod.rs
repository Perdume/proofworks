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
    }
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
    let cols = r.below(5);
    let row = |r: &mut Rng| -> Vec<Cell> { (0..r.below(cols + 2)).map(|_| inlines(r)).collect() };
    Block::Table(Table {
        align: (0..r.below(cols + 1))
            .map(|_| *r.pick(&[Align::None, Align::Left, Align::Center, Align::Right]))
            .collect(),
        header: if r.chance(60) { Some(row(r)) } else { None },
        rows: (0..r.below(4)).map(|_| row(r)).collect(),
    })
}

pub fn block(r: &mut Rng, depth: u32) -> Block {
    // deep documents stay small: past depth 4 only lists (to pass nine levels),
    // paragraphs and leaves
    let k = if depth >= 4 { *r.pick(&[0, 1, 3, 4, 5, 9]) } else { r.below(11) };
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
        8 => table(r),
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
