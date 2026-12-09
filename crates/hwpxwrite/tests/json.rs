//! JSON model input.

mod common;

use hwpxwrite::json::{doc_from_json, parse, to_json};
use hwpxwrite::*;

#[test]
fn random_documents_survive_json() {
    for seed in 0..1000 {
        let doc = common::doc(seed);
        let back = doc_from_json(to_json(&doc).as_bytes()).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert_eq!(back, doc, "seed {seed}");
    }
    let demo = demo::demo();
    assert_eq!(doc_from_json(to_json(&demo).as_bytes()).unwrap(), demo);
    println!("json: 1,000 random documents and the demo -> JSON -> the same document");
}

#[test]
fn shorthand_forms() {
    let d = doc_from_json(
        br#"[{"type":"heading","content":"t"},{"type":"paragraph","content":["a",{"text":"b","bold":true},{"type":"break"}]},
            {"type":"table","rows":[["x",[{"text":"y"}]]]},{"type":"list","items":[{"blocks":[]}]}]"#,
    )
    .unwrap();
    assert_eq!(d.blocks[0], Block::heading(1, "t"));
    assert_eq!(
        d.blocks[1],
        Block::Paragraph(vec![
            Inline::text("a"),
            Inline::styled("b", Style { bold: true, ..Style::default() }),
            Inline::Break
        ])
    );
    match &d.blocks[3] {
        Block::List(l) => assert!(!l.ordered && l.start == 1 && l.items.len() == 1),
        b => panic!("{b:?}"),
    }
}

#[test]
fn additions() {
    assert!(doc_from_json(br#"[{"type":"video"}]"#).is_err());
    assert!(doc_from_json(br#"[{"type":"paragraph","align":"middle"}]"#).is_err());
    assert!(doc_from_json(br#"[{"type":"image","data":"*"}]"#).is_err());
    // aligned paragraphs, sizes and fonts, pictures, merged and block cells:
    // the same JSON docxwrite reads
    let s = r#"[{"type": "paragraph", "align": "center", "content": [{"text": "큰 제목", "size": 2000, "font": "바탕"}]},
      {"type": "image", "data": "R0lGODlhAQABAIAAAP///wAAACH5BAEAAAAALAAAAAABAAEAAAICRAEAOw==", "width": 7200, "height": 3600, "alt": "점"},
      {"type": "table", "rows": [["가", "나"], ["", "다"]], "spans": [{"row": 0, "col": 0, "rows": 2, "cols": 1}],
       "cells": [{"row": 1, "col": 1, "blocks": [{"type": "paragraph", "align": "right", "content": "오른쪽"},
                 {"type": "table", "rows": [["안"]]}]}]}]"#;
    let d = doc_from_json(s.as_bytes()).unwrap();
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
    assert_eq!(doc_from_json(to_json(&d).as_bytes()).unwrap(), d);
    let parts = write(&d, &Options::basic());
    assert!(check::check(&parts).is_empty(), "{:?}", check::check(&parts));
    assert_eq!(readback::read(&parts).unwrap(), outline(&d, &Options::basic()));
}

#[test]
fn escapes_and_surrogates() {
    let d = doc_from_json(br#"{"title":"\ud83d\ude80 \ud800\ud83d\ude80 \udc00 \u00e9\n\"\\\/"}"#).unwrap();
    assert_eq!(d.title, "🚀 \u{FFFD}🚀 \u{FFFD} é\n\"\\/");
}

#[test]
fn errors_are_reported_not_panics() {
    for bad in [&b"{"[..], b"[1,]", b"{\"blocks\":[{\"type\":\"nope\"}]}", b"\"\x01\"", b"nul", b"[\"\\x\"]", b"{} x"] {
        assert!(doc_from_json(bad).is_err(), "{:?}", String::from_utf8_lossy(bad));
    }
    let deep = "[".repeat(200) + &"]".repeat(200);
    assert!(parse(deep.as_bytes()).is_err());
}

#[test]
fn fuzz_without_panic() {
    let mut r = common::Rng(42);
    let seeds: Vec<Vec<u8>> = (0..20).map(|s| to_json(&common::doc(s)).into_bytes()).collect();
    for i in 0..50_000 {
        let mut b = seeds[i % seeds.len()].clone();
        for _ in 0..1 + r.below(4) {
            let n = b.len().max(1) as u64;
            match r.below(3) {
                0 if !b.is_empty() => {
                    let p = r.below(n) as usize;
                    b[p] = r.next() as u8;
                }
                1 => b.truncate(r.below(n + 1) as usize),
                _ => {
                    let p = r.below(n) as usize;
                    b.insert(p.min(b.len()), *r.pick(b"[]{}\",:\\u0"));
                }
            }
        }
        if let Ok(d) = doc_from_json(&b) {
            let parts = write(&d, &Options::basic());
            assert!(check::check(&parts).is_empty());
        }
    }
    println!("json: 50,000 mutated inputs without a panic; every accepted one writes a valid package");
}
