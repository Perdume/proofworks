//! XML escaping: every character a model can hold, in every place text goes
//! (runs, links, cells, code, title, font names), gives well-formed parts
//! whose text reads back as the model's text with only unusable characters
//! dropped.

mod common;

use common::{NASTY, Rng};
use hwpxwrite::outline::Kind;
use hwpxwrite::*;

fn every_char_doc(chars: &[char]) -> Doc {
    let s: String = chars.iter().collect();
    let st = Style { link: Some(s.clone()), ..Style::default() };
    Doc {
        title: s.clone(),
        blocks: vec![
            Block::Heading { level: 1, content: vec![Inline::text(&s)] },
            Block::Paragraph(vec![Inline::text(&s), Inline::styled(&s, st)]),
            Block::Code { lang: s.clone(), text: s.clone() },
            Block::Table(Table {
                align: vec![],
                header: Some(vec![vec![Inline::text(&s)]]),
                rows: vec![vec![vec![Inline::text(&s)], vec![]]],
                spans: vec![Span { row: 0, col: 0, rows: 2, cols: 1 }],
                cells: vec![BlockCell {
                    row: 1,
                    col: 1,
                    blocks: vec![
                        Block::Aligned {
                            align: ParaAlign::Center,
                            content: vec![Inline::styled(&s, Style { font: s.clone(), size: 1100, ..Style::default() })],
                        },
                        Block::Image(Image { data: common::PNG.to_vec(), width: 0, height: 0, alt: s.clone() }),
                        Block::Image(Image { data: Vec::new(), width: 0, height: 0, alt: s.clone() }),
                    ],
                }],
            }),
        ],
    }
}

fn check_doc(doc: &Doc, opts: &Options) {
    let parts = write(doc, opts);
    let bad = check::check(&parts);
    assert!(bad.is_empty(), "{bad:?}");
    assert_eq!(readback::read(&parts).unwrap(), outline(doc, opts));
}

#[test]
fn all_c0_controls_and_noncharacters() {
    let mut chars: Vec<char> = (0u32..0x20).filter_map(char::from_u32).collect();
    chars.extend([
        '\u{7F}',
        '\u{80}',
        '\u{9F}',
        '\u{D7FF}',
        '\u{E000}',
        '\u{FFFD}',
        '\u{FFFE}',
        '\u{FFFF}',
        '\u{10FFFF}',
    ]);
    chars.extend("<>&\"'\\|:;?#%]]>".chars());
    let doc = every_char_doc(&chars);
    check_doc(&doc, &Options::basic());
    // the text that survives: tab and line feed, everything from space up except U+FFFE/U+FFFF
    let lines = readback::read(&write(&doc, &Options::basic())).unwrap();
    let heading: String = lines[0].runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(heading, "\t\n\u{7F}\u{80}\u{9F}\u{D7FF}\u{E000}\u{FFFD}\u{10FFFF}<>&\"'\\|:;?#%]]>");
    assert_eq!(lines[0].kind, Kind::Heading(1));
}

#[test]
fn every_bmp_and_astral_sample_round_trips() {
    // every BMP scalar value in blocks of 512, plus astral samples
    let mut n = 0;
    let all: Vec<char> = (0u32..0x11_0000)
        .step_by(1)
        .filter_map(char::from_u32)
        .filter(|c| (*c as u32) < 0x1_0000 || (*c as u32) % 97 == 0)
        .collect();
    for chunk in all.chunks(512) {
        let doc = Doc {
            title: String::new(),
            blocks: vec![Block::Paragraph(vec![Inline::text(&chunk.iter().collect::<String>())])],
        };
        check_doc(&doc, &Options::basic());
        n += chunk.len();
    }
    println!("escape: {n} code points (all of the BMP, every 97th astral) through runs: well-formed, read back exact");
}

#[test]
fn fonts_and_metadata_are_escaped_too() {
    let mut o = Options::gongmun();
    o.fonts.body = String::from("\"<&>\"글꼴\u{1}");
    o.fonts.heading = String::from("'\t\n'");
    o.creator = String::from("<작성자 & 부서>");
    o.created = String::from("2026-12-09T10:00:00Z");
    check_doc(&demo::demo(), &o);
}

#[test]
fn random_nasty_strings() {
    let mut r = Rng(0x005E_ED0F_E5CA_9E00);
    for _ in 0..3000 {
        let chars: Vec<char> = (0..r.below(40)).map(|_| *r.pick(NASTY)).collect();
        check_doc(&every_char_doc(&chars), &common::options(r.below(10)));
    }
    println!(
        "escape: 3,000 random strings of hostile characters in title, heading, runs, links, code, cells: well-formed, read back exact"
    );
}
