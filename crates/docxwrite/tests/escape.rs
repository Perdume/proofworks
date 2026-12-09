//! XML-forbidden and special characters: every Unicode scalar value through
//! runs, and hostile strings in every field (title, headings, runs, links,
//! code, cells, font names, author). The package rules must hold, every part
//! must stay well-formed, and the text read back must be the text given minus
//! exactly the characters XML 1.0 cannot carry (and carriage returns).

mod common;

use common::{NASTY, Rng};
use docxwrite::*;
use std::time::Instant;

fn para_doc(s: &str) -> Doc {
    Doc { title: s.to_string(), blocks: vec![Block::para(s)] }
}

fn read_text(parts: &[Part]) -> String {
    readback::read(parts).unwrap().iter().flat_map(|l| l.runs.iter().map(|r| r.text.clone())).collect()
}

fn kept(s: &str) -> String {
    s.chars().filter(|&c| xml::keep_char(c)).collect()
}

#[test]
fn every_scalar_value_round_trips_or_is_dropped() {
    let t = Instant::now();
    let opts = Options::basic();
    let mut chars = 0usize;
    let mut dropped = 0usize;
    // the whole BMP (no surrogates) and samples of every astral plane, 4,096 per paragraph
    let all: Vec<char> = (0u32..0x1_0000)
        .chain((0x1_0000u32..0x11_0000).step_by(97))
        .chain([0x1F600, 0x10FFFF, 0xE0001, 0x2A6D6])
        .filter_map(char::from_u32)
        .collect();
    for chunk in all.chunks(4096) {
        let s: String = chunk.iter().collect();
        let parts = write(&para_doc(&s), &opts);
        let bad = check::check(&parts);
        assert!(bad.is_empty(), "{bad:?}");
        let got = read_text(&parts);
        assert_eq!(got, kept(&s));
        chars += chunk.len();
        dropped += chunk.iter().filter(|&&c| !xml::keep_char(c)).count();
    }
    println!(
        "escape: {chars} scalar values through runs ({dropped} that XML 1.0 cannot carry dropped, the rest read back exactly), {:.1} s",
        t.elapsed().as_secs_f64()
    );
}

fn hostile(r: &mut Rng) -> String {
    let mut s = String::new();
    for _ in 0..r.below(12) {
        match r.below(4) {
            0 => s.push(*r.pick(NASTY)),
            1 => s.push_str(r.pick(&[
                "]]>", "<!--", "-->", "<?xml ?>", "&#x0;", "&lt;", "\"'", "<w:t>", "</w:p>", "%", "%%2", "%E2%82",
            ])),
            2 => s.push(char::from_u32(r.below(0x11_0000) as u32).unwrap_or('\u{FFFD}')),
            _ => s.push_str("가a "),
        }
    }
    s
}

#[test]
fn hostile_strings_in_every_field() {
    let t = Instant::now();
    let mut r = Rng(0xD0C5_3517_E5CA_9E01);
    let n = 3000;
    for i in 0..n {
        let h = |r: &mut Rng| hostile(r);
        let link = Style { link: Some(h(&mut r)), ..Style::default() };
        let code = Style { code: true, bold: true, ..Style::default() };
        let doc = Doc {
            title: h(&mut r),
            blocks: vec![
                Block::Heading { level: (i % 7) as u8, content: vec![Inline::text(&h(&mut r))] },
                Block::Paragraph(vec![
                    Inline::text(&h(&mut r)),
                    Inline::styled(&h(&mut r), link.clone()),
                    Inline::Break,
                    Inline::styled(&h(&mut r), code),
                ]),
                Block::Code { lang: h(&mut r), text: h(&mut r) },
                Block::Table(Table {
                    align: vec![Align::Right],
                    header: Some(vec![vec![Inline::text(&h(&mut r))]]),
                    rows: vec![vec![vec![Inline::styled(&h(&mut r), link)], vec![Inline::text(&h(&mut r))]]],
                    spans: vec![Span { row: 0, col: 0, rows: 2, cols: 1 }],
                    cells: vec![BlockCell {
                        row: 1,
                        col: 1,
                        blocks: vec![
                            Block::Aligned {
                                align: ParaAlign::Center,
                                content: vec![Inline::styled(&h(&mut r), Style { font: h(&mut r), size: 1100, ..Style::default() })],
                            },
                            Block::Image(Image { data: common::PNG.to_vec(), width: 0, height: 0, alt: h(&mut r) }),
                            Block::Image(Image { data: Vec::new(), width: 0, height: 0, alt: h(&mut r) }),
                        ],
                    }],
                }),
                Block::List(List {
                    ordered: i % 2 == 0,
                    start: r.next() as u32,
                    items: vec![ListItem { checked: Some(i % 3 == 0), blocks: vec![Block::para(&h(&mut r))] }],
                }),
                Block::Quote(vec![Block::para(&h(&mut r))]),
            ],
        };
        let mut opts = common::options(i);
        opts.fonts.body = h(&mut r);
        opts.fonts.code_hangul = h(&mut r);
        opts.creator = h(&mut r);
        opts.created = h(&mut r);
        let parts = write(&doc, &opts);
        let bad = check::check(&parts);
        assert!(bad.is_empty(), "case {i}: {bad:?}\n{doc:?}");
        assert_eq!(readback::read(&parts).unwrap(), outline(&doc, &opts), "case {i}");
        for p in parts.iter().filter(|p| !p.name.starts_with("word/media/")) {
            xml::parse(&p.data).unwrap_or_else(|e| panic!("case {i}: {}: {e}", p.name));
        }
    }
    println!(
        "escape: {n} documents with hostile strings in title, headings, runs, links, code, cells, items, quotes, fonts, author and time: well-formed, rules hold, read back equal, {:.1} s",
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn link_targets_are_uris() {
    use text::{Target, link_target};
    assert_eq!(link_target(""), Target::None);
    assert_eq!(link_target("#"), Target::None);
    assert_eq!(link_target("#책갈피"), Target::Anchor("책갈피".into()));
    assert_eq!(
        link_target("https://예시.한국/a b"),
        Target::External("https://%EC%98%88%EC%8B%9C.%ED%95%9C%EA%B5%AD/a%20b".into())
    );
    assert_eq!(link_target("https://x/?q=%41%zz#a#b"), Target::External("https://x/?q=%41%25zz#a%23b".into()));
    assert_eq!(link_target("a\"<>\\^`{|}"), Target::External("a%22%3C%3E%5C%5E%60%7B%7C%7D".into()));
    assert_eq!(link_target("x\u{0}\n\t\ry"), Target::External("xy".into()));
    assert_eq!(text::link_suffix("메일", "mailto:a@b.kr"), Some(" (a@b.kr)".into()));
    assert_eq!(text::link_suffix(" a@b.kr ", "mailto:a@b.kr"), None);
    assert_eq!(text::link_suffix("x", "#a"), None);
    // the text is the address without its scheme or trailing slash
    assert_eq!(text::link_suffix("www.a.kr", "http://www.a.kr"), None);
    assert_eq!(text::link_suffix(" www.a.kr/ ", "HTTPS://www.a.kr"), None);
    assert_eq!(text::link_suffix("http://www.a.kr", "http://www.a.kr/"), None);
    assert_eq!(text::link_suffix("a.kr", "ftp://a.kr"), Some(" (ftp://a.kr)".into()));
    assert_eq!(text::link_suffix("www.a.kr", "http://www.a.kr/x"), Some(" (http://www.a.kr/x)".into()));
    assert_eq!(text::link_suffix("", "http://"), Some(" (http://)".into()));
    assert_eq!(text::link_suffix("/", "http:///"), Some(" (http:///)".into()));
}
