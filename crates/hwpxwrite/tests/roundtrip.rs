//! Random documents → parts → package rules + read back → the outline the
//! model predicts. The quick gate's main check.

mod common;

use hwpxwrite::outline::{Kind, Line};
use hwpxwrite::*;
use std::time::Instant;

fn show(lines: &[Line]) -> String {
    lines.iter().map(|l| format!("{:?} pb={} {:?}\n", l.kind, l.page_break, l.runs)).collect()
}

fn roundtrip(doc: &Doc, opts: &Options) -> Result<(), String> {
    let parts = write(doc, opts);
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
    // the stored ZIP holds exactly these parts, mimetype first
    let zip = zip::stored_zip(&parts);
    let back = zip::read_stored(&zip).ok_or("stored zip unreadable")?;
    if back != parts {
        return Err("stored zip does not give the parts back".into());
    }
    if &zip[30..38] != b"mimetype" || &zip[38..57] != MIMETYPE.as_bytes() {
        return Err("mimetype is not the first entry at offset 30".into());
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
    let mut pictures = 0usize;
    for seed in 0..n {
        let doc = common::doc(seed);
        let opts = common::options(seed);
        if let Err(e) = roundtrip(&doc, &opts) {
            panic!("seed {seed}: {e}\n{doc:#?}");
        }
        for l in outline(&doc, &opts) {
            lines += 1;
            kinds[match l.kind {
                Kind::Heading(_) => 0,
                Kind::Para => 1,
                Kind::Quote => 2,
                Kind::Item { .. } => 3,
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
        pictures += write(&doc, &opts).iter().filter(|p| p.name.starts_with("BinData/")).count();
    }
    println!(
        "roundtrip: {n} random documents, {lines} lines (heading {}, para {}, aligned {}, quote {}, item {}, code {}, rule {}, picture {} ({pictures} BinData parts), table {}, cell {} ({spans} merged)): package rules hold and read back equal, {:.1} s",
        kinds[0],
        kinds[1],
        kinds[8],
        kinds[2],
        kinds[3],
        kinds[4],
        kinds[5],
        kinds[9],
        kinds[6],
        kinds[7],
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn demo_round_trips_with_every_preset() {
    for name in ["basic", "report", "gongmun"] {
        let opts = Options::preset(name).unwrap();
        roundtrip(&demo::demo(), &opts).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn empty_document_has_one_paragraph_with_page_settings() {
    let parts = write(&Doc::default(), &Options::basic());
    assert!(check::check(&parts).is_empty());
    let lines = readback::read(&parts).unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].kind, Kind::Para);
}

#[test]
fn document_starting_with_a_table_keeps_page_settings_in_the_holder() {
    let doc = Doc {
        title: String::new(),
        blocks: vec![Block::Table(Table {
            align: vec![],
            header: None,
            rows: vec![vec![vec![Inline::text("a")]]],
            ..Table::default()
        })],
    };
    roundtrip(&doc, &Options::basic()).unwrap();
}

#[test]
fn deep_nesting_is_bounded_in_indent() {
    let mut b = Block::para("깊은 곳");
    for i in 0..60 {
        b = if i % 2 == 0 {
            Block::Quote(vec![b])
        } else {
            Block::List(List { ordered: true, start: 1, items: vec![ListItem { checked: None, blocks: vec![b] }] })
        };
    }
    let doc = Doc { title: String::new(), blocks: vec![b] };
    roundtrip(&doc, &Options::basic()).unwrap();
    let header = String::from_utf8(write(&doc, &Options::basic())[2].data.clone()).unwrap();
    let max_left = header
        .split(r#"<hc:left value=""#)
        .skip(1)
        .map(|s| s.split('"').next().unwrap().parse::<i64>().unwrap())
        .max()
        .unwrap();
    // half the text width plus the code-block inset, doubled in the default branch
    assert!(max_left <= 2 * (Page::A4_HANGUL.text_width() as i64 / 2 + 600), "{max_left}");
}

#[test]
fn numbered_headings_never_skip_a_level() {
    // An answer that starts at ### and later has #: with heading numbers a
    // heading's level is its depth among the open headings; siblings stay
    // siblings (no 1, 2, 3 staircase); basic keeps the levels.
    let doc = Doc {
        title: String::new(),
        blocks: vec![
            Block::heading(3, "a"),
            Block::heading(3, "a2"),
            Block::heading(5, "b"),
            Block::Quote(vec![Block::heading(6, "c")]),
            Block::heading(4, "c2"),
            Block::heading(5, "c3"),
            Block::heading(1, "d"),
            Block::heading(4, "e"),
            Block::heading(4, "e2"),
            Block::heading(2, "e3"),
            Block::heading(0, "f"),
        ],
    };
    let levels = |opts: &Options| -> Vec<u8> {
        roundtrip(&doc, opts).unwrap();
        readback::read(&write(&doc, opts))
            .unwrap()
            .iter()
            .filter_map(|l| if let Kind::Heading(n) = l.kind { Some(n) } else { None })
            .collect()
    };
    assert_eq!(levels(&Options::basic()), [3, 3, 5, 6, 4, 5, 1, 4, 4, 2, 1]);
    assert_eq!(levels(&Options::report()), [1, 1, 2, 3, 2, 3, 1, 2, 2, 2, 1]);
    assert_eq!(levels(&Options::gongmun()), [1, 1, 2, 3, 2, 3, 1, 2, 2, 2, 1]);
}
