//! The fixture pairs in apps/sheetdiff/tests/fixtures against the results
//! recorded in apps/sheetdiff/tests/golden.json (the Node test runs the page's
//! WebAssembly engine against the same file), and the report read back.
//!
//! `UPDATE_GOLDEN=1 cargo test -p sheetdiff --test golden` rewrites the file.
use sheetdiff::json::{self, Json};
use sheetdiff::{Entry, compare, options, pack, read_report, run};
use std::fmt::Write as _;
use std::path::PathBuf;

fn app() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/sheetdiff/tests")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(app().join("fixtures").join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// (name, old, new, options)
const CASES: &[(&str, &str, &str, &str)] = &[
    ("roster", "roster-old.xlsx", "roster-new.xlsx", "{}"),
    ("roster-exact", "roster-old.xlsx", "roster-new.xlsx", r#"{"trim":false,"commas":false}"#),
    ("roster-by-name", "roster-old.xlsx", "roster-new.xlsx", r#"{"key":["이름"]}"#),
    ("memo", "memo-old.xlsx", "memo-new.xlsx", "{}"),
    ("memo-any-order", "memo-old.xlsx", "memo-new.xlsx", r#"{"order":true}"#),
    ("stock-dup-key", "stock-old.xlsx", "stock-new.xlsx", r#"{"key":["품번"]}"#),
    ("stock-order", "stock-old.xlsx", "stock-new.xlsx", r#"{"key":[]}"#),
    ("vendors", "vendors-old.xlsx", "vendors-new.xlsx", "{}"),
    ("vendors-commas", "vendors-old.xlsx", "vendors-new.xlsx", r#"{"commas":false,"case":true}"#),
    ("students-cp949", "students-old.csv", "students-new.csv", "{}"),
    ("mixed-csv-xlsx", "students-old.csv", "mixed-new.xlsx", "{}"),
];

const INSPECT: &[(&str, &str)] = &[
    ("roster-old.xlsx", "{}"),
    ("roster-old.xlsx", r#"{"sheet":0}"#),
    ("students-old.csv", "{}"),
    ("vendors-new.xlsx", r#"{"header":1}"#),
];

fn crc(b: &[u8]) -> String {
    format!("{:08x}", zipkit::crc32::crc32(b))
}

fn record() -> String {
    let mut g = String::from("{\n\"cases\": [\n");
    for (i, (name, old, new, opts)) in CASES.iter().enumerate() {
        let input = pack(&fixture(old), &fixture(new));
        let cmp = run("compare", &input, opts.as_bytes());
        let rep = run("report", &input, opts.as_bytes());
        let csv = run("csv", &input, opts.as_bytes());
        let _ = write!(
            g,
            "{{\"name\":\"{name}\",\"old\":\"{old}\",\"new\":\"{new}\",\"opts\":{opts},\"report\":{{\"bytes\":{},\"crc32\":\"{}\"}},\"csv\":{{\"bytes\":{},\"crc32\":\"{}\"}},\n \"compare\":{}}}{}\n",
            rep.data.len(),
            crc(&rep.data),
            csv.data.len(),
            crc(&csv.data),
            cmp.meta,
            if i + 1 < CASES.len() { "," } else { "" }
        );
    }
    g.push_str("],\n\"inspect\": [\n");
    for (i, (file, opts)) in INSPECT.iter().enumerate() {
        let r = run("inspect", &fixture(file), opts.as_bytes());
        let _ = write!(g, "{{\"file\":\"{file}\",\"opts\":{opts},\"meta\":{}}}{}\n", r.meta, if i + 1 < INSPECT.len() { "," } else { "" });
    }
    g.push_str("]\n}\n");
    g
}

#[test]
fn golden() {
    let path = app().join("golden.json");
    let fresh = record();
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &fresh).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).expect("golden.json missing: run with UPDATE_GOLDEN=1");
    let (a, b) = (json::parse(&fresh).unwrap(), json::parse(&want).unwrap());
    if a != b {
        // say which case differs
        let ca = a.get("cases").and_then(Json::as_arr).unwrap();
        let cb = b.get("cases").and_then(Json::as_arr).unwrap();
        for (x, y) in ca.iter().zip(cb) {
            assert_eq!(x, y, "case {:?} differs from golden.json", x.get("name"));
        }
        assert_eq!(a, b, "golden.json differs (inspect or case list)");
    }
}

/// Fill id of each cell style, and the styled cells of a sheet: ((row, col), fill).
fn fills(xlsx: &[u8], sheet: usize) -> Vec<((usize, usize), u32)> {
    let ar = zipkit::read::Archive::open(xlsx).unwrap();
    let part = |n: &str| {
        let e = &ar.entries[ar.find(n.as_bytes()).unwrap()];
        String::from_utf8(ar.extract(xlsx, e, 1 << 28).unwrap()).unwrap()
    };
    let styles = part("xl/styles.xml");
    let xfs = &styles[styles.find("<cellXfs").unwrap()..];
    let fill_of: Vec<u32> = xfs
        .split("<xf ")
        .skip(1)
        .map(|x| {
            let i = x.find("fillId=\"").unwrap() + 8;
            x[i..x[i..].find('"').unwrap() + i].parse().unwrap()
        })
        .collect();
    let sx = part(&format!("xl/worksheets/sheet{}.xml", sheet + 1));
    let mut out = Vec::new();
    for c in sx.split("<c r=\"").skip(1) {
        let r = &c[..c.find('"').unwrap()];
        let split = r.find(|ch: char| ch.is_ascii_digit()).unwrap();
        let col = r[..split].bytes().fold(0usize, |n, b| n * 26 + (b - b'A' + 1) as usize) - 1;
        let row: usize = r[split..].parse::<usize>().unwrap() - 1;
        let s: usize = c.find(" s=\"").map_or(0, |i| c[i + 4..i + 4 + c[i + 4..].find('"').unwrap()].parse().unwrap());
        let f = fill_of[s];
        if f >= 2 {
            out.push(((row, col), f));
        }
    }
    out
}

/// The report, read back with the input reader, shows what the comparison found.
#[test]
fn report_reads_back() {
    for (name, old, new, opts) in CASES {
        let o = options(&json::parse(opts).unwrap());
        let c = compare(&fixture(old), &fixture(new), &o).unwrap();
        let x = sheetdiff::report_xlsx(&c);
        let sheets = read_report(&x).unwrap();
        let names: Vec<&str> = sheets.iter().map(|s| s.0.as_str()).collect();
        assert_eq!(names, ["요약", "새 판(표시)", "바뀐 칸", "추가된 줄", "삭제된 줄"], "{name}");
        let s = c.summary();
        // 새 판(표시): every row of the new version, same texts, a note column
        let shown = &sheets[1].1;
        let wb = c.b.table.width();
        assert_eq!(shown.len(), c.b.table.rows.len() + 1, "{name}");
        for (rb, row) in shown[1..].iter().enumerate() {
            for col in 0..wb {
                assert_eq!(row.get(col).map_or("", |s| s.as_str()), c.b.table.cell(rb, col), "{name} row {rb} col {col}");
            }
        }
        // marks: green rows for additions, yellow cells for changes, nothing else
        let mut want: Vec<((usize, usize), u32)> = Vec::new();
        for e in &c.entries {
            match e {
                Entry::Add { b } => want.extend((0..=wb).map(|col| ((b + 1, col), 2))),
                Entry::Chg { b, cells, .. } => {
                    for (oc, _) in cells {
                        if let Some(j) = c.layout.b[*oc] {
                            want.push(((b + 1, j), 4));
                        }
                    }
                    want.push(((b + 1, wb), 4));
                }
                Entry::Del { .. } => {}
            }
        }
        let mut got = fills(&x, 1);
        want.sort_unstable();
        want.dedup();
        got.sort_unstable();
        assert_eq!(got, want, "{name}: marked cells");
        // the lists
        assert_eq!(sheets[2].1.len().saturating_sub(1), s.changed_cells, "{name}: 바뀐 칸");
        assert_eq!(sheets[3].1.len().saturating_sub(1), s.added, "{name}: 추가된 줄");
        assert_eq!(sheets[4].1.len().saturating_sub(1), s.removed, "{name}: 삭제된 줄");
        assert!(fills(&x, 4).iter().all(|(_, f)| *f == 3), "{name}: removed rows red");
        // 요약 numbers
        let summary = &sheets[0].1;
        let count = |label: &str| summary.iter().find(|r| r.first().map(String::as_str) == Some(label)).and_then(|r| r.get(1)).cloned();
        assert_eq!(count("추가된 줄"), Some(s.added.to_string()), "{name}");
        assert_eq!(count("삭제된 줄"), Some(s.removed.to_string()), "{name}");
        assert_eq!(count("바뀐 칸"), Some(s.changed_cells.to_string()), "{name}");
    }
}

/// What each fixture pair is about, checked in words rather than bytes.
#[test]
fn fixture_meanings() {
    let get = |old: &str, new: &str, opts: &str| {
        let o = options(&json::parse(opts).unwrap());
        compare(&fixture(old), &fixture(new), &o).unwrap()
    };
    let c = get("roster-old.xlsx", "roster-new.xlsx", "{}");
    assert_eq!((c.a.sheet_name.as_str(), c.a.header), ("명단", 2), "hidden sheet skipped, title row skipped");
    assert_eq!(c.key, vec![0], "사번 recommended");
    let s = c.summary();
    assert_eq!((s.added, s.removed, s.changed_rows), (2, 1, 2), "trailing space ignored");
    let c = get("roster-old.xlsx", "roster-new.xlsx", r#"{"trim":false}"#);
    assert_eq!(c.summary().changed_rows, 3, "trailing space counted");
    let c = get("memo-old.xlsx", "memo-new.xlsx", "{}");
    assert!(c.key.is_empty(), "no unique column: row order");
    let s = c.summary();
    assert_eq!((s.added, s.removed, s.changed_cells), (1, 1, 1));
    let c = get("stock-old.xlsx", "stock-new.xlsx", r#"{"key":["품번"]}"#);
    assert_eq!(c.diff.dup_keys_a.len(), 1);
    assert_eq!(c.diff.dup_keys_a[0].key, vec!["A-103".to_string()]);
    let c = get("vendors-old.xlsx", "vendors-new.xlsx", "{}");
    assert_eq!(c.key, vec![0], "거래처코드");
    assert_eq!(c.diff.columns.fuzzy.len(), 1, "단가(원) ~ 단가");
    assert_eq!(c.summary().changed_cells, 2, "1,000 = 1000");
    let c = get("vendors-old.xlsx", "vendors-new.xlsx", r#"{"commas":false}"#);
    assert_eq!(c.summary().changed_cells, 3);
    let c = get("students-old.csv", "students-new.csv", "{}");
    assert_eq!(c.book_a.encoding, Some("cp949"));
    assert_eq!(c.a.table.cell(0, 0), "0101");
    let m = get("students-old.csv", "mixed-new.xlsx", "{}");
    assert_eq!(m.summary(), c.summary(), "CSV and xlsx of the same list compare alike");
}

#[test]
fn errors_are_metadata() {
    let r = run("compare", b"\x01", b"{}");
    assert!(r.meta.contains("\"error\":\"input\""));
    let r = run("compare", &pack(b"", b"a,b\n1,2\n"), b"{}");
    assert!(r.meta.contains("\"error\":\"empty\""), "{}", r.meta);
    let mut xls = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    xls.extend([0u8; 600]);
    let r = run("inspect", &xls, b"{}");
    assert!(r.meta.contains("\"error\":\"xls\""), "{}", r.meta);
    let r = run("inspect", b"PK\x03\x04garbage", b"{}");
    assert!(r.meta.contains("\"error\":\"zip\""), "{}", r.meta);
    let r = run("compare", &pack(b"a,b\n1,2\n", b"a,b\n1,3\n"), br#"{"key":["c"]}"#);
    assert!(r.meta.contains("\"error\":\"key\""), "{}", r.meta);
    let r = run("nope", b"", b"{}");
    assert!(r.meta.contains("\"error\":\"input\""));
    let r = run("inspect", b"a,b\n", b"{bad");
    assert!(r.meta.contains("\"error\":\"input\""));
}

/// Truncated and corrupted workbooks never panic.
#[test]
fn damaged_files_do_not_panic() {
    let good = fixture("roster-old.xlsx");
    let other = fixture("roster-new.xlsx");
    let mut s = 0x2545F4914F6CDD1Du64;
    let mut rnd = |n: usize| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s % n as u64) as usize
    };
    for cut in (0..good.len()).step_by(97) {
        let _ = run("compare", &pack(&good[..cut], &other), b"{}");
    }
    for _ in 0..300 {
        let mut b = good.clone();
        for _ in 0..1 + rnd(8) {
            let i = rnd(b.len());
            b[i] = rnd(256) as u8;
        }
        let _ = run("compare", &pack(&b, &other), b"{}");
        let _ = run("report", &pack(&other, &b), b"{}");
    }
    // random text tables
    for _ in 0..300 {
        let n = rnd(300);
        let t: Vec<u8> = (0..n).map(|_| b"ab,\"\n\r\t 1\xea\xb0\x80"[rnd(12)]).collect();
        let _ = run("compare", &pack(&t, &t[..t.len() / 2]), b"{}");
    }
}
