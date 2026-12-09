//! Random documents → parts → package rules + read back → the outline the
//! model predicts. The quick gate's main check.

mod common;

use docxwrite::outline::{Kind, Line};
use docxwrite::*;
use std::time::Instant;

fn show(lines: &[Line]) -> String {
    lines.iter().map(|l| format!("{:?} pb={} left={} {:?}\n", l.kind, l.page_break, l.left, l.runs)).collect()
}

pub fn roundtrip(doc: &Doc, opts: &Options) -> Result<(), String> {
    let parts = write(doc, opts);
    let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
    if names.len() < PART_NAMES.len()
        || names[..PART_NAMES.len()] != PART_NAMES
        || !names[PART_NAMES.len()..].iter().enumerate().all(|(i, n)| n.starts_with(&format!("word/media/image{}.", i + 1)))
    {
        return Err(format!("part names {names:?}"));
    }
    let bad = check::check(&parts);
    if !bad.is_empty() {
        return Err(format!("package rules: {bad:?}"));
    }
    let got = readback::read(&parts)?;
    let want = outline(doc, opts);
    if got != want {
        let i = got.iter().zip(want.iter()).position(|(a, b)| a != b).unwrap_or(got.len().min(want.len()));
        return Err(format!(
            "outline differs at line {i} (got {} lines, want {}):\n got  {}\n want {}",
            got.len(),
            want.len(),
            show(&got[i..(i + 1).min(got.len())]),
            show(&want[i..(i + 1).min(want.len())])
        ));
    }
    // deterministic, and the stored ZIP holds exactly these parts
    if write(doc, opts) != parts {
        return Err("output differs between two runs".into());
    }
    let zip = zip::stored_zip(&parts);
    let back = zip::read_stored(&zip).ok_or("stored zip unreadable")?;
    if back != parts {
        return Err("stored zip does not give the parts back".into());
    }
    if &zip[30..49] != b"[Content_Types].xml" {
        return Err("[Content_Types].xml is not the first entry".into());
    }
    Ok(())
}

#[test]
fn random_documents_round_trip() {
    let t = Instant::now();
    let n = 1000u64;
    let mut lines = 0usize;
    let mut kinds = [0usize; 10];
    let mut spans = 0usize;
    let mut deepest = 0u8;
    let mut page_breaks = 0usize;
    for seed in 0..n {
        let doc = common::doc(seed);
        let opts = common::options(seed);
        if let Err(e) = roundtrip(&doc, &opts) {
            panic!("seed {seed}: {e}\n{doc:#?}");
        }
        for l in outline(&doc, &opts) {
            lines += 1;
            page_breaks += usize::from(l.page_break);
            kinds[match l.kind {
                Kind::Heading(_) => 0,
                Kind::Para => 1,
                Kind::Quote => 2,
                Kind::Item { depth, .. } => {
                    deepest = deepest.max(depth);
                    3
                }
                Kind::Code => 4,
                Kind::Rule => 5,
                Kind::Table { .. } => 6,
                Kind::Cell { rows, cols, .. } => {
                    spans += usize::from(rows > 1 || cols > 1);
                    7
                }
                Kind::Aligned(_) => 8,
                Kind::Image { .. } => 9,
            }] += 1;
        }
    }
    assert_eq!(deepest, 8, "the generator reaches Word's ninth list level");
    println!(
        "roundtrip: {n} random documents, {lines} lines (heading {}, para {}, aligned {}, quote {}, item {} to level {}, code {}, rule {}, picture {}, table {}, cell {} ({spans} merged), {page_breaks} page breaks): package rules hold and read back equal, {:.1} s",
        kinds[0],
        kinds[1],
        kinds[8],
        kinds[2],
        kinds[3],
        deepest + 1,
        kinds[4],
        kinds[5],
        kinds[9],
        kinds[6],
        kinds[7],
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn demo_round_trips_in_every_preset() {
    for name in ["basic", "report", "gongmun"] {
        let mut o = Options::preset(name).unwrap();
        roundtrip(&demo::demo(), &o).unwrap_or_else(|e| panic!("{name}: {e}"));
        o.list_numbers = ListNumbers::Arabic;
        o.link_urls = false;
        roundtrip(&demo::demo(), &o).unwrap_or_else(|e| panic!("{name} arabic: {e}"));
    }
}

#[test]
fn edge_documents() {
    let o = Options::basic();
    let cases: Vec<Doc> = vec![
        Doc::default(),
        Doc { title: String::new(), blocks: vec![Block::PageBreak] },
        Doc { title: String::new(), blocks: vec![Block::PageBreak, Block::PageBreak, Block::Rule] },
        Doc { title: String::new(), blocks: vec![Block::Table(Table::default())] },
        Doc {
            title: String::new(),
            blocks: vec![Block::Table(Table { align: vec![], header: None, rows: vec![vec![], vec![]], ..Table::default() })],
        },
        Doc {
            title: String::new(),
            blocks: vec![Block::List(List { ordered: true, start: 5, items: vec![ListItem::default()] })],
        },
        Doc {
            title: String::new(),
            blocks: vec![Block::Quote(vec![]), Block::Code { lang: String::new(), text: String::new() }],
        },
        Doc {
            title: String::new(),
            blocks: vec![Block::Heading { level: 0, content: vec![] }, Block::heading(200, "x")],
        },
    ];
    for (i, d) in cases.iter().enumerate() {
        roundtrip(d, &o).unwrap_or_else(|e| panic!("case {i}: {e}"));
    }
    // an empty document is one empty paragraph
    let lines = outline(&Doc::default(), &o);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].kind, Kind::Para);
    // a list start past Word's range is clamped, 0 kept
    let d = Doc {
        title: String::new(),
        blocks: vec![
            Block::List(List { ordered: true, start: u32::MAX, items: vec![ListItem::default()] }),
            Block::List(List { ordered: true, start: 0, items: vec![ListItem::default()] }),
        ],
    };
    let n = String::from_utf8(write(&d, &o)[5].data.clone()).unwrap();
    assert!(n.contains(r#"<w:start w:val="32767"/>"#) && n.contains(r#"<w:start w:val="0"/>"#));
}

/// Written levels by definition: a heading's parent is the nearest earlier
/// heading with a smaller model level, and its level is its parent's plus 1.
fn outline_levels(model: &[u8]) -> Vec<u8> {
    let m: Vec<u8> = model.iter().map(|l| (*l).clamp(1, 6)).collect();
    let mut out: Vec<u8> = Vec::new();
    for i in 0..m.len() {
        let parent = (0..i).rev().find(|&j| m[j] < m[i]);
        out.push(parent.map_or(1, |j| out[j] + 1));
    }
    out
}

fn heading_levels(doc: &Doc, opts: &Options) -> Vec<u8> {
    outline(doc, opts)
        .iter()
        .filter_map(|l| match l.kind {
            Kind::Heading(n) => Some(n),
            _ => None,
        })
        .collect()
}

#[test]
fn numbered_headings_follow_the_outline() {
    let heads = |levels: &[u8]| Doc {
        title: String::new(),
        blocks: levels.iter().enumerate().map(|(i, l)| Block::heading(*l, &format!("h{i}"))).collect(),
    };
    // "### A / ### B / ### C / #### D / ## E": siblings stay siblings
    let d = heads(&[3, 3, 3, 4, 2]);
    for name in ["report", "gongmun"] {
        let o = Options::preset(name).unwrap();
        assert_eq!(heading_levels(&d, &o), [1, 1, 1, 2, 1], "{name}");
        roundtrip(&d, &o).unwrap();
        let x = String::from_utf8(write(&d, &o)[2].data.clone()).unwrap();
        let styles: Vec<&str> = x.match_indices("w:pStyle w:val=\"").map(|(i, _)| &x[i + 16..i + 24]).collect();
        assert_eq!(styles, ["Heading1", "Heading1", "Heading1", "Heading2", "Heading1"]);
    }
    // unnumbered headings keep their (clamped) levels
    assert_eq!(heading_levels(&heads(&[3, 3, 0, 9, 2]), &Options::basic()), [3, 3, 1, 6, 2]);
    // clean outlines are unchanged
    let clean = [1, 2, 3, 2, 3, 4, 5, 6, 1, 2, 1];
    assert_eq!(heading_levels(&heads(&clean), &Options::report()), clean);
    // random level sequences against the definition
    let mut r = common::Rng(0x5eed_1e7e1);
    let o = Options::report();
    for _ in 0..20_000 {
        let n = r.below(14) as usize;
        let m: Vec<u8> = (0..n).map(|_| r.below(9) as u8).collect();
        let want = outline_levels(&m);
        assert_eq!(heading_levels(&heads(&m), &o), want, "model levels {m:?}");
        assert!(want.first().is_none_or(|l| *l == 1));
        assert!(want.windows(2).all(|w| w[1] <= w[0] + 1));
    }
}

#[test]
fn deep_nesting_does_not_grow_the_stack() {
    // 20,000 nested quotes and 20,000 nested lists, written on a 256 KiB stack
    let quotes = (0..20_000).fold(vec![Block::para("안")], |inner, _| vec![Block::Quote(inner)]);
    let lists = (0..20_000).fold(vec![Block::para("목록")], |inner, i| {
        vec![Block::List(List {
            ordered: i % 2 == 0,
            start: 1,
            items: vec![ListItem { checked: None, blocks: inner }],
        })]
    });
    let doc = Doc { title: String::new(), blocks: quotes.into_iter().chain(lists).collect() };
    let (lines, parts) = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let o = Options::basic();
            let r = (outline(&doc, &o).len(), write(&doc, &o));
            std::mem::forget(doc); // dropping the nested model itself recurses
            r
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(check::check(&parts).is_empty());
    let back = readback::read(&parts).unwrap();
    assert_eq!(back.len(), lines);
    // every list sits at Word's ninth level or above, indents capped at 2/3 of the text width
    let max_left = Options::basic().page.text_width() * 2 / 3;
    assert!(back.iter().all(|l| l.left <= max_left + text::STEP));
    println!(
        "roundtrip: 20,000 nested quotes and 20,000 nested lists written on a 256 KiB stack, {lines} lines read back"
    );
}
