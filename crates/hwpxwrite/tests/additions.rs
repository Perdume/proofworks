//! The additions for converters: merged cells, cells holding blocks (nested
//! tables included), aligned paragraphs, run size and font, pictures.

mod common;

use hwpxwrite::outline::Kind;
use hwpxwrite::*;

fn doc(blocks: Vec<Block>) -> Doc {
    Doc { title: String::new(), blocks }
}

fn part(parts: &[Part], name: &str) -> String {
    String::from_utf8(parts.iter().find(|p| p.name == name).unwrap().data.clone()).unwrap()
}

fn body(parts: &[Part]) -> String {
    part(parts, "Contents/section0.xml")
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
    // covered places are left out, as Hangul writes them: 4 cells of 9 places
    assert_eq!(xml.matches("<hp:tc ").count(), 4);
    assert!(xml.contains(r#"<hp:cellAddr colAddr="0" rowAddr="0"/><hp:cellSpan colSpan="1" rowSpan="2"/>"#));
    assert!(xml.contains(r#"<hp:cellAddr colAddr="1" rowAddr="0"/><hp:cellSpan colSpan="2" rowSpan="1"/>"#));
    assert!(xml.contains(r#"<hp:cellAddr colAddr="1" rowAddr="1"/><hp:cellSpan colSpan="2" rowSpan="2"/>"#));
    let lines = readback::read(&parts).unwrap();
    let spans: Vec<(u32, u32, u32, u32)> = lines
        .iter()
        .filter_map(|l| match l.kind {
            Kind::Cell { row, col, rows, cols, .. } => Some((row, col, rows, cols)),
            _ => None,
        })
        .collect();
    assert_eq!(spans, vec![(0, 0, 2, 1), (0, 1, 1, 2), (1, 1, 2, 2), (2, 0, 1, 1)]);
    println!("additions: merged cells written once with cellSpan, covered places left out, read back at their grid places");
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
    assert_eq!(xml.matches("<hp:tbl ").count(), 3);
    // a page break goes to the body paragraph holding the table, not into a cell
    assert_eq!(xml.matches(r#"pageBreak="1""#).count(), 1);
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
    assert_eq!(body(&parts).matches("<hp:tbl ").count(), 16);
    // an empty block cell still holds a paragraph
    let t = Table { rows: cells(&[&["a", "b"]]), cells: vec![BlockCell { row: 0, col: 0, blocks: vec![] }], ..Table::default() };
    sound(&doc(vec![Block::Table(t)]));
    println!(
        "additions: cells holding paragraphs and touching nested tables; 21 nested tables written 16 deep, the rest as text"
    );
}

#[test]
fn runs_paragraphs_and_pictures() {
    let big = Style { size: 2050, font: String::from("바탕체"), bold: true, ..Style::default() };
    let d = doc(vec![
        Block::Image(Image { data: common::PNG.to_vec(), width: 0, height: 0, alt: String::from("점 하나") }),
        Block::Aligned { align: ParaAlign::Distribute, content: vec![Inline::styled("배분", big)] },
        Block::Image(Image { data: common::PNG.to_vec(), width: 200_000, height: 100_000, alt: String::new() }),
        Block::Image(Image { data: common::GIF.to_vec(), width: 7200, height: 7200, alt: String::new() }),
        Block::Image(Image { data: common::JPEG.to_vec(), width: 0, height: 0, alt: String::new() }),
        Block::Image(Image { data: b"%PDF".to_vec(), width: 0, height: 0, alt: String::new() }),
    ]);
    let parts = sound(&d);
    let xml = body(&parts);
    let header = part(&parts, "Contents/header.xml");
    assert!(header.contains(r#"<hh:align horizontal="DISTRIBUTE""#));
    assert!(header.contains(r#"height="2050""#));
    assert!(header.contains(r#"face="바탕체""#));
    // the same PNG twice is one part; the PDF is a placeholder paragraph
    let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
    let media: Vec<&str> = names.iter().copied().filter(|n| n.starts_with("BinData/")).collect();
    assert_eq!(media, ["BinData/image1.png", "BinData/image2.gif", "BinData/image3.jpg"]);
    // Hangul's order: pictures right after the header, stored
    assert_eq!(&names[2..6], ["Contents/header.xml", "BinData/image1.png", "BinData/image2.gif", "BinData/image3.jpg"]);
    assert!(parts.iter().filter(|p| p.name.starts_with("BinData/")).all(|p| !p.compress));
    let hpf = part(&parts, "Contents/content.hpf");
    assert!(hpf.contains(r#"<opf:item id="image1" href="BinData/image1.png" media-type="image/png" isEmbeded="1"/>"#));
    assert!(hpf.contains(r#"<opf:item id="image3" href="BinData/image3.jpg" media-type="image/jpg" isEmbeded="1"/>"#));
    assert!(xml.contains("[그림]"));
    assert!(xml.contains("<hp:shapeComment>점 하나</hp:shapeComment>"));
    // the first paragraph is a picture: it still carries the page settings
    assert!(xml.find("<hp:secPr").unwrap() < xml.find("<hp:pic ").unwrap());
    let lines = readback::read(&parts).unwrap();
    let sizes: Vec<(u32, u32)> = lines
        .iter()
        .filter_map(|l| match l.kind {
            Kind::Image { width, height } => Some((width, height)),
            _ => None,
        })
        .collect();
    // 1 px at 96 dpi = 75 HWPUNIT, raised to the 1 pt least; 2000 pt wide scaled to the text column; 3 × 2 px
    let col = Options::basic().page.text_width();
    assert_eq!(
        sizes,
        vec![(100, 100), (col, (100_000u64 * col as u64 / 200_000) as u32), (7200, 7200), (225, 150)]
    );
    // the stored ZIP has them too
    let zip = zip::stored_zip(&parts);
    assert_eq!(zip::read_stored(&zip).unwrap(), parts);
    println!(
        "additions: distributed paragraph, 20.5 pt 바탕체 run, pictures deduplicated into BinData, sized and scaled to the column, a non-picture as text"
    );
}
