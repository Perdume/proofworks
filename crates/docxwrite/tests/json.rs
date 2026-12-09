//! The JSON model: documents through JSON and back unchanged, the documented
//! example read, and mutated JSON never panics (parse errors or documents that
//! still write a sound package).

mod common;

use common::Rng;
use docxwrite::*;
use std::time::Instant;

#[test]
fn documents_through_json_and_back() {
    for seed in 0..1000 {
        let doc = common::doc(seed);
        let text = json::to_json(&doc);
        let back = json::doc_from_json(text.as_bytes()).unwrap_or_else(|e| panic!("seed {seed}: {e}\n{text}"));
        // characters JSON cannot hold raw are escaped; everything comes back
        assert_eq!(back, doc, "seed {seed}");
    }
    println!("json: 1000 random documents through JSON and back unchanged");
}

#[test]
fn documented_example_reads() {
    let s = r#"{"title": "보고서",
     "blocks": [
      {"type": "heading", "level": 1, "content": "제목"},
      {"type": "paragraph", "content": ["보통 ", {"text": "굵게", "bold": true},
                                        {"text": "링크", "link": "https://example.com"}, {"type": "break"}]},
      {"type": "list", "ordered": true, "start": 1,
       "items": [{"blocks": [{"type": "paragraph", "content": "항목"}]}, {"checked": true, "blocks": []}]},
      {"type": "table", "align": ["left", "center", "right", null],
       "header": ["가", "나", "다", "라"], "rows": [["1", [{"text": "2", "italic": true}], "3", "4"]]},
      {"type": "quote", "blocks": [{"type": "paragraph", "content": "인용"}]},
      {"type": "code", "lang": "rust", "text": "fn main() {}\n"},
      {"type": "rule"}, {"type": "pagebreak"}]}"#;
    let d = json::doc_from_json(s.as_bytes()).unwrap();
    assert_eq!(d.title, "보고서");
    assert_eq!(d.blocks.len(), 8);
    let parts = write(&d, &Options::report());
    assert!(check::check(&parts).is_empty());
    assert_eq!(readback::read(&parts).unwrap(), outline(&d, &Options::report()));
    // an array of blocks is a document too; unknown types are errors
    assert!(json::doc_from_json(br#"[{"type":"rule"}]"#).is_ok());
    assert!(json::doc_from_json(br#"[{"type":"video"}]"#).is_err());
    assert!(json::doc_from_json(br#"[{"type":"paragraph","align":"middle"}]"#).is_err());
    assert!(json::doc_from_json(br#"[{"type":"image","data":"*"}]"#).is_err());
    // the additions: aligned paragraphs, sizes and fonts, pictures, merged and block cells
    let s = r#"[{"type": "paragraph", "align": "center", "content": [{"text": "큰 제목", "size": 2000, "font": "바탕"}]},
      {"type": "image", "data": "R0lGODlhAQABAIAAAP///wAAACH5BAEAAAAALAAAAAABAAEAAAICRAEAOw==", "width": 7200, "height": 3600, "alt": "점"},
      {"type": "table", "rows": [["가", "나"], ["", "다"]], "spans": [{"row": 0, "col": 0, "rows": 2, "cols": 1}],
       "cells": [{"row": 1, "col": 1, "blocks": [{"type": "paragraph", "align": "right", "content": "오른쪽"},
                 {"type": "table", "rows": [["안"]]}]}]}]"#;
    let d = json::doc_from_json(s.as_bytes()).unwrap();
    match &d.blocks[0] {
        Block::Aligned { align: ParaAlign::Center, content } => match &content[0] {
            Inline::Text { style, .. } => assert_eq!((style.size, style.font.as_str()), (2000, "바탕")),
            x => panic!("{x:?}"),
        },
        x => panic!("{x:?}"),
    }
    match &d.blocks[1] {
        Block::Image(im) => assert_eq!((im.data.len(), im.width, im.height, im.alt.as_str()), (43, 7200, 3600, "점")),
        x => panic!("{x:?}"),
    }
    match &d.blocks[2] {
        Block::Table(t) => {
            assert_eq!(t.spans, vec![Span { row: 0, col: 0, rows: 2, cols: 1 }]);
            assert_eq!((t.cells.len(), t.cells[0].blocks.len()), (1, 2));
        }
        x => panic!("{x:?}"),
    }
    assert_eq!(json::doc_from_json(json::to_json(&d).as_bytes()).unwrap(), d);
    let parts = write(&d, &Options::basic());
    assert!(check::check(&parts).is_empty(), "{:?}", check::check(&parts));
    assert_eq!(readback::read(&parts).unwrap(), outline(&d, &Options::basic()));
    assert!(json::doc_from_json(br#"[{"type":"paragraph","content":[{"type":"emoji"}]}]"#).is_err());
}

#[test]
fn mutated_json_never_panics() {
    let t = Instant::now();
    let mut r = Rng(0x005E_ED0F_D0C5);
    let seeds: Vec<String> = (0..50).map(|s| json::to_json(&common::doc(s))).collect();
    let n = 50_000;
    let (mut ok, mut err) = (0, 0);
    for i in 0..n {
        let mut b = seeds[i % seeds.len()].clone().into_bytes();
        for _ in 0..1 + r.below(4) {
            if b.is_empty() {
                break;
            }
            let at = r.below(b.len() as u64) as usize;
            match r.below(4) {
                0 => b[at] = r.next() as u8,
                1 => {
                    b.remove(at);
                }
                2 => b.insert(at, *r.pick(b"{}[]\",:\\0123456789tfn-e.")),
                _ => b.truncate(at),
            }
        }
        match json::doc_from_json(&b) {
            Ok(d) => {
                ok += 1;
                let parts = write(&d, &Options::basic());
                assert!(check::check(&parts).is_empty(), "mutant {i}");
            }
            Err(_) => err += 1,
        }
    }
    // deep nesting is refused, not a stack overflow
    let deep = "[".repeat(100_000);
    assert!(json::doc_from_json(deep.as_bytes()).is_err());
    println!(
        "json: {n} mutated inputs without a panic ({ok} still documents with sound packages, {err} refused), deep nesting refused, {:.1} s",
        t.elapsed().as_secs_f64()
    );
}
