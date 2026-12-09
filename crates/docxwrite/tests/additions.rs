//! The additions for converters: merged cells, cells holding blocks (nested
//! tables included), aligned paragraphs, run size and font, pictures.

mod common;

use docxwrite::outline::Kind;
use docxwrite::*;

fn doc(blocks: Vec<Block>) -> Doc {
    Doc { title: String::new(), blocks }
}

fn body(parts: &[Part]) -> String {
    String::from_utf8(parts.iter().find(|p| p.name == "word/document.xml").unwrap().data.clone()).unwrap()
}

fn sound(d: &Doc) -> Vec<Part> {
    let o = Options::basic();
    let parts = write(d, &o);
    let bad = check::check(&parts);
    assert!(bad.is_empty(), "{bad:?}");
    assert_eq!(readback::read(&parts).unwrap(), outline(d, &o));
    parts
}

fn cells(rows: &[&[&str]]) -> Vec<Vec<Cell>> {
    rows.iter().map(|r| r.iter().map(|c| vec![Inline::text(c)]).collect()).collect()
}

#[test]
fn merged_cells() {
    // 가 spans two rows, 나다 two columns
    let t = Table {
        rows: cells(&[&["가", "나다", ""], &["", "라", "마"], &["바", "사", "아"]]),
        spans: vec![
            Span { row: 0, col: 0, rows: 2, cols: 1 },
            Span { row: 0, col: 1, rows: 1, cols: 2 },
            // overlaps the first: ignored
            Span { row: 1, col: 0, rows: 1, cols: 2 },
            // past the edge: cut to 2 × 2
            Span { row: 1, col: 1, rows: 9, cols: 9 },
        ],
        ..Table::default()
    };
    let parts = sound(&doc(vec![Block::Table(t)]));
    let xml = body(&parts);
    assert_eq!(xml.matches(r#"<w:gridSpan w:val="2"/>"#).count(), 3);
    assert_eq!(xml.matches(r#"<w:vMerge w:val="restart"/>"#).count(), 2);
    assert_eq!(xml.matches("<w:vMerge/>").count(), 2);
    let lines = readback::read(&parts).unwrap();
    let spans: Vec<(u32, u32, u32, u32)> = lines
        .iter()
        .filter_map(|l| match l.kind {
            Kind::Cell { row, col, rows, cols, .. } => Some((row, col, rows, cols)),
            _ => None,
        })
        .collect();
    assert_eq!(spans, vec![(0, 0, 2, 1), (0, 1, 1, 2), (1, 1, 2, 2), (2, 0, 1, 1)]);
    println!("additions: merged cells written as gridSpan / vMerge and read back at their grid places");
}

#[test]
fn block_cells_and_nesting() {
    let inner = Block::Table(Table { rows: cells(&[&["안1", "안2"]]), ..Table::default() });
    let t = Table {
        rows: cells(&[&["바깥", "x"]]),
        cells: vec![BlockCell {
            row: 0,
            col: 1,
            blocks: vec![
                Block::Aligned { align: ParaAlign::Center, content: vec![Inline::text("가운데")] },
                inner.clone(),
                inner.clone(),
            ],
        }],
        ..Table::default()
    };
    let parts = sound(&doc(vec![Block::PageBreak, Block::Table(t)]));
    let xml = body(&parts);
    assert_eq!(xml.matches("<w:tbl>").count(), 3);
    assert!(xml.contains(r#"<w:jc w:val="center"/>"#));
    // twenty tables inside each other: the innermost are flattened to paragraphs
    let mut b = Block::Table(Table { rows: cells(&[&["속"]]), ..Table::default() });
    for k in 0..20 {
        b = Block::Table(Table {
            rows: vec![vec![vec![Inline::text(&format!("{k}"))], vec![]]],
            cells: vec![BlockCell { row: 0, col: 1, blocks: vec![b] }],
            ..Table::default()
        });
    }
    let parts = sound(&doc(vec![b]));
    assert_eq!(body(&parts).matches("<w:tbl>").count(), 16);
    println!(
        "additions: cells holding paragraphs and touching nested tables; 21 nested tables written 16 deep, the rest as text"
    );
}

#[test]
fn runs_paragraphs_and_pictures() {
    let big = Style { size: 2050, font: String::from("바탕체"), bold: true, ..Style::default() };
    let d = doc(vec![
        Block::Aligned { align: ParaAlign::Distribute, content: vec![Inline::styled("배분", big)] },
        Block::Image(Image { data: common::PNG.to_vec(), width: 0, height: 0, alt: String::from("점 하나") }),
        Block::Image(Image { data: common::PNG.to_vec(), width: 200_000, height: 100_000, alt: String::new() }),
        Block::Image(Image { data: common::GIF.to_vec(), width: 7200, height: 7200, alt: String::new() }),
        Block::Image(Image { data: b"%PDF".to_vec(), width: 0, height: 0, alt: String::new() }),
    ]);
    let parts = sound(&d);
    let xml = body(&parts);
    assert!(xml.contains(r#"<w:jc w:val="distribute"/>"#));
    // 20.5 pt = 41 half points
    assert!(xml.contains(r#"<w:sz w:val="41"/><w:szCs w:val="41"/>"#));
    assert!(xml.contains(r#"w:eastAsia="바탕체""#));
    // the same PNG twice is one part; the PDF is a placeholder paragraph
    let media: Vec<&str> = parts.iter().map(|p| p.name.as_str()).filter(|n| n.starts_with("word/media/")).collect();
    assert_eq!(media, ["word/media/image1.png", "word/media/image2.gif"]);
    assert!(xml.contains("[그림]"));
    assert!(xml.contains(r#"descr="점 하나""#));
    let lines = readback::read(&parts).unwrap();
    let sizes: Vec<(u32, u32)> = lines
        .iter()
        .filter_map(|l| match l.kind {
            Kind::Image { width, height } => Some((width, height)),
            _ => None,
        })
        .collect();
    // 1 px at 96 dpi = 0.75 pt, raised to the 1 pt least; 2000 pt wide scaled to the 451.3 pt text column
    let col = Options::basic().page.text_width() * 5;
    assert_eq!(sizes, vec![(100, 100), (col, (100_000u64 * col as u64 / 200_000) as u32), (7200, 7200)]);
    let ct = String::from_utf8(parts[0].data.clone()).unwrap();
    assert!(ct.contains(r#"<Default Extension="png" ContentType="image/png"/>"#));
    println!(
        "additions: distributed paragraph, 20.5 pt 바탕체 run, pictures deduplicated, sized and scaled to the column, a non-picture as text"
    );
}
