//! The fixture gates: truth sentences, agreement with pdftotext, tables,
//! overprint and dot leaders, unmapped codes, scans, rotated reading order.
mod common;
use common::*;
use pdftext::{
    FormInput, ImageInput, Mode, Options, PageInput, Resources, lines, page, plain, tables,
};
use std::collections::{BTreeMap, HashMap};

fn texts() -> BTreeMap<String, (String, bool)> {
    let mut m = BTreeMap::new();
    for n in dumps() {
        let p = pages(&n);
        let blind = pdftotext_blind(&p);
        m.insert(n, (plain(&run(&p, &Options::default())), blind));
    }
    m
}

/// Truth sentences (P26: 1,441 in mk9's seven files) found in the text.
#[test]
fn truth_sentences() {
    let t = texts();
    let (mut found, mut all, mut p26_found, mut p26_all) = (0, 0, 0, 0);
    let p26 = [
        "lo_doc",
        "lo_tbl_border",
        "lo_tbl_plain",
        "raw_ops",
        "rl_cid",
        "rl_std",
        "rl_ttf",
    ];
    let mut missing = Vec::new();
    for (k, f, v) in truth() {
        if k != "text" {
            continue;
        }
        let hay = squash(&t[&f].0);
        let ok = hay.contains(&squash(&v[0]));
        all += 1;
        found += ok as usize;
        if p26.contains(&f.as_str()) {
            p26_all += 1;
            p26_found += ok as usize;
        }
        if !ok {
            missing.push(format!("{f}: {}", v[0]));
        }
    }
    println!(
        "truth: {found}/{all} sentences and cells found ({p26_found}/{p26_all} in the P26 set)"
    );
    assert!(missing.is_empty(), "missing: {missing:?}");
    assert_eq!(p26_all, 1441);
}

/// Characters in common with pdftotext (multiset, white space ignored) on
/// every file pdftotext can read: 100 %.
#[test]
fn pdftotext_agreement() {
    let t = texts();
    let mut checked = 0;
    let mut worst = 100.0f64;
    for (n, (ours, blind)) in &t {
        let pt = String::from_utf8_lossy(&read(&format!("{n}.pt.txt"))).into_owned();
        if *blind || squash(&pt).is_empty() && squash(ours).is_empty() {
            continue;
        }
        let count = |s: &str| {
            let mut m: HashMap<char, i64> = HashMap::new();
            for c in s.chars().filter(|c| !c.is_whitespace()) {
                *m.entry(c).or_default() += 1;
            }
            m
        };
        let (a, b) = (count(ours), count(&pt));
        let common: i64 = a
            .iter()
            .map(|(c, n)| (*n).min(*b.get(c).unwrap_or(&0)))
            .sum();
        let la: i64 = a.values().sum();
        let lb: i64 = b.values().sum();
        let pct = common as f64 / la.max(lb).max(1) as f64 * 100.0;
        worst = worst.min(pct);
        checked += 1;
        assert!(
            pct >= 100.0,
            "{n}: {pct:.2}% of characters in common with pdftotext"
        );
    }
    println!(
        "pdftotext: {checked} files pdftotext reads, characters in common {worst:.2}% at worst (CID files without poppler-data: truth only)"
    );
}

fn tsv_rows(kind: &str) -> Vec<(String, Vec<String>)> {
    truth()
        .into_iter()
        .filter(|r| r.0 == kind)
        .map(|r| (r.1, r.2))
        .collect()
}

/// Table cells (P27's measure): the rows found with as many cells as the
/// truth's, in page order, equal the truth rows.
#[test]
fn table_cells() {
    let mut by: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
    for (f, r) in tsv_rows("table") {
        by.entry(f).or_default().push(r);
    }
    let mut total = (0, 0);
    for (f, want) in &by {
        let pts = run(&pages(f), &Options::default());
        let w = want[0].len();
        let mut rows = Vec::new();
        let mut modes = Vec::new();
        for p in &pts {
            for tb in tables(p, Mode::Auto) {
                modes.push(tb.mode);
                for r in tb.rows {
                    if r.len() == w && r.iter().any(|c| !c.text.trim().is_empty()) {
                        rows.push(
                            r.into_iter()
                                .map(|c| c.text.trim().to_string())
                                .collect::<Vec<_>>(),
                        );
                    }
                }
            }
        }
        let mut good = 0;
        let mut cells = 0;
        for (i, rw) in want.iter().enumerate() {
            for (j, c) in rw.iter().enumerate() {
                cells += 1;
                if rows
                    .get(i)
                    .and_then(|r| r.get(j))
                    .is_some_and(|g| g == c.trim())
                {
                    good += 1;
                }
            }
        }
        println!(
            "tables: {f}: {good}/{cells} cells, {} rows ({:?})",
            rows.len(),
            modes.first()
        );
        assert_eq!(
            good,
            cells,
            "{f}: first rows {:?}",
            &rows[..rows.len().min(3)]
        );
        total.0 += good;
        total.1 += cells;
    }
    println!(
        "tables: {}/{} cells in {} files",
        total.0,
        total.1,
        by.len()
    );
}

/// Merged headers (down and across) as row and column spans; two tables on
/// one page stay two.
#[test]
fn merged_and_separate_tables() {
    let mut by: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
    for (f, r) in tsv_rows("merged") {
        by.entry(f).or_default().push(r);
    }
    for (f, want) in &by {
        let t = run(&pages(f), &Options::default());
        let lat: Vec<_> = tables(&t[0], Mode::Lattice);
        assert!(!lat.is_empty(), "{f}: no lattice table");
        let got = &lat[0].rows;
        assert_eq!(got.len(), want.len(), "{f}: rows");
        let mut merged = 0;
        for (rw, rg) in want.iter().zip(got) {
            assert_eq!(rw.len(), rg.len(), "{f}: columns");
            for (cw, cg) in rw.iter().zip(rg) {
                if cw == "-" {
                    assert_eq!(
                        (cg.row_span, cg.col_span),
                        (0, 0),
                        "{f}: covered cell {cg:?}"
                    );
                } else {
                    let p: Vec<&str> = cw.rsplitn(3, '|').collect();
                    let (text, rs, cs) = (
                        p[2],
                        p[1].parse::<u32>().unwrap(),
                        p[0].parse::<u32>().unwrap(),
                    );
                    assert_eq!(
                        (cg.text.trim(), cg.row_span, cg.col_span),
                        (text, rs, cs),
                        "{f}"
                    );
                    merged += (rs * cs > 1) as usize;
                }
            }
        }
        println!(
            "tables: {f}: {} rows with {merged} merged header cells (down and across) as spans",
            want.len()
        );
    }
    for (f, v) in tsv_rows("tables") {
        let t = run(&pages(&f), &Options::default());
        let n = tables(&t[0], Mode::Lattice).len();
        assert_eq!(n.to_string(), v[0], "{f}: lattice tables");
        println!("tables: {f}: {n} bordered tables on one page kept apart");
    }
}

/// Overprinting (11 times within 0.5 pt) leaves one; dot leaders 2.88 pt
/// apart at 11.5 pt all stay.
#[test]
fn overprint_and_dots() {
    for (f, v) in tsv_rows("once") {
        let t = run(&pages(&f), &Options::default());
        let s = squash(&plain(&t));
        let n = s.matches(&squash(&v[0])).count();
        assert_eq!(n, 1, "{f}: '{}' {n} times", v[0]);
        // Without the dedupe step the copies interleave into one smeared
        // line; the glyph counts tell how many were printed.
        let raw = run(
            &pages(&f),
            &Options {
                dedupe: false,
                ..Options::default()
            },
        );
        let (n_raw, n_kept) = (raw[0].glyphs.len(), t[0].glyphs.len());
        let heading = v[0].chars().filter(|c| !c.is_whitespace()).count();
        assert_eq!(n_raw - n_kept, t[0].removed_duplicates as usize);
        assert!(
            t[0].removed_duplicates as usize >= 10 * heading,
            "{f}: {} removed",
            t[0].removed_duplicates
        );
        println!(
            "overprint: {f}: {n_raw} glyphs printed, {} overprinted copies removed, heading kept once",
            t[0].removed_duplicates
        );
    }
    for (f, v) in tsv_rows("dots") {
        let t = run(&pages(&f), &Options::default());
        let n = plain(&t).matches('.').count();
        // the numbered headings carry a '.' each
        let headings = plain(&t)
            .lines()
            .filter(|l| {
                l.trim_start()
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_digit())
            })
            .count();
        assert_eq!(n - headings, v[0].parse::<usize>().unwrap(), "{f}: dots");
        println!("overprint: {f}: all {} dot-leader dots kept", v[0]);
    }
}

#[test]
fn unmapped_scanned_order() {
    for (f, v) in tsv_rows("unmapped") {
        let t = run(&pages(&f), &Options::default());
        let n: u32 = t.iter().map(|p| p.unmapped).sum();
        assert_eq!(n.to_string(), v[0], "{f}: unmapped");
        println!("unmapped: {f}: {n} codes without Unicode reported, none made up");
    }
    for (f, v) in tsv_rows("exact_line") {
        let t = run(&pages(&f), &Options::default());
        assert!(
            t.iter().flat_map(lines).any(|l| l.text.trim() == v[0]),
            "{f}: no line that is exactly '{}'",
            v[0]
        );
    }
    for (f, v) in tsv_rows("scanned") {
        let t = run(&pages(&f), &Options::default());
        let got: Vec<String> = t
            .iter()
            .enumerate()
            .filter(|(_, p)| p.scanned)
            .map(|(i, _)| (i + 1).to_string())
            .collect();
        assert_eq!(got, v, "{f}: scanned pages");
        println!(
            "scanned: {f}: pages {} are scans (XObject and inline image)",
            got.join(", ")
        );
    }
    for (f, v) in tsv_rows("order") {
        let t = run(&pages(&f), &Options::default());
        let ls: Vec<String> = t.iter().flat_map(lines).map(|l| l.text).collect();
        assert_eq!(ls, v, "{f}: reading order");
        println!("rotated: {f}: /Rotate 90 page read in the order shown");
    }
}

/// How much of a page its images cover: strips and layers add up once, clips and the page's
/// edge cut, and text on the page changes nothing.
#[test]
fn image_cover() {
    let cover = |media_box: [f64; 4], content: &str| {
        let mut resources = Resources::default();
        let im = ImageInput {
            width: 8,
            height: 8,
        };
        resources.images.push((b"Im0".to_vec(), im));
        resources.forms.push((
            b"X0".to_vec(),
            FormInput {
                matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                bbox: Some([0.0, 0.0, 595.0, 421.0]),
                content: b"q 595 0 0 842 0 0 cm /Im0 Do Q".to_vec(),
                resources: None,
            },
        ));
        let p = PageInput {
            media_box,
            rotate: 0,
            content: content.as_bytes().to_vec(),
            resources,
        };
        let on = Options {
            paint_log: true,
            ..Options::default()
        };
        let t = page(&p, &Options::default());
        assert_eq!(t.image_cover, page(&p, &on).image_cover, "{content}");
        t.image_cover
    };
    let a4 = [0.0, 0.0, 595.0, 842.0];
    let near = |got: f32, want: f32, what: &str| {
        assert!((got - want).abs() <= 0.04, "{what}: {got}, not {want}");
    };
    for (f, v) in tsv_rows("scanned") {
        for t in run(&pages(&f), &Options::default()) {
            assert_eq!(t.image_cover, 1.0, "{f}: pages {v:?}");
        }
    }
    assert_eq!(cover(a4, "BT ET 0 0 595 842 re f"), 0.0);
    // a scan stored as 60 strips, with a second layer over half of it
    let mut strips = String::from("q 595 0 0 421 0 0 cm /Im0 Do Q ");
    for i in 0..60 {
        let h = 842.0 / 60.0;
        strips += &format!("q 595 0 0 {h} 0 {} cm /Im0 Do Q ", i as f64 * h);
    }
    assert_eq!(cover(a4, &strips), 1.0);
    // turned a quarter, mirrored, inline
    assert_eq!(cover(a4, "q 0 842 -595 0 595 0 cm /Im0 Do Q"), 1.0);
    assert_eq!(cover(a4, "q 595 0 0 -842 0 842 cm /Im0 Do Q"), 1.0);
    let inline = "q 595 0 0 842 0 0 cm BI /W 1 /H 1 /BPC 8 /CS /G ID x EI Q";
    assert_eq!(cover(a4, inline), 1.0);
    near(
        cover(a4, "q 595 0 0 421 0 421 cm /Im0 Do Q"),
        0.5,
        "top half",
    );
    // the clip box and a form's box cut it
    let clipped = "0 0 297.5 842 re W n q 595 0 0 842 0 0 cm /Im0 Do Q";
    near(cover(a4, clipped), 0.5, "clip");
    near(cover(a4, "/X0 Do"), 0.5, "form box");
    // off the page, a page whose box starts elsewhere, a page with no size
    assert_eq!(cover(a4, "q 100 0 0 100 700 0 cm /Im0 Do Q"), 0.0);
    near(
        cover(
            [100.0, 100.0, 695.0, 942.0],
            "q 595 0 0 842 0 0 cm /Im0 Do Q",
        ),
        0.733,
        "moved box",
    );
    assert_eq!(cover([0.0; 4], "q 595 0 0 842 0 0 cm /Im0 Do Q"), 0.0);
    println!(
        "scanned: image_cover: strips, layers, clips, forms, turned and inline images, page edges"
    );
}

/// The hand-made operators (P26 raw_ops) give exactly these lines.
#[test]
fn raw_ops_lines() {
    let t = run(&pages("raw_ops"), &Options::default());
    let ls: Vec<String> = lines(&t[0]).into_iter().map(|l| l.text).collect();
    assert_eq!(
        ls,
        [
            "Kerning works here Right column (parens) \\ back",
            "Second line by T-star",
            "Third line by quote",
            "Fourth with dquoteWide narrow",
            "BA swapped 가€",
            "Text inside form xobject"
        ]
    );
}

/// Native speed: at least 1,000,000 glyphs per second over every fixture.
#[test]
fn speed() {
    let all: Vec<_> = dumps().iter().map(|n| pages(n)).collect();
    let o = Options::default();
    let mut glyphs = 0usize;
    let t0 = std::time::Instant::now();
    let mut rounds = 0;
    while t0.elapsed().as_secs_f64() < 1.0 || rounds < 3 {
        for p in &all {
            for pg in p {
                glyphs += pdftext::page(pg, &o).glyphs.len();
            }
        }
        rounds += 1;
    }
    let rate = glyphs as f64 / t0.elapsed().as_secs_f64();
    println!(
        "speed: {:.2} M glyphs/s native, page() over {} fixtures x {rounds}",
        rate / 1e6,
        all.len()
    );
    if cfg!(debug_assertions) {
        return;
    }
    assert!(rate >= 1e6, "{rate:.0} glyphs/s");
}
