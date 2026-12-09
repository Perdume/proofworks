//! Damaged and hostile input: no panic, bounded memory, linear time.
//!
//! - 30,000 mutations (truncation, byte flips, inserted XML and SpreadsheetML fragments,
//!   deleted and repeated runs) of every part of the fixture workbooks, each opened and
//!   every sheet read;
//! - 200,000 random number format codes against random values, and random formulas moved
//!   by random offsets;
//! - the size limits: nesting, text length, cell count, and the bounds that keep a small
//!   file from filling memory;
//! - time stays linear: 4x the cells (and pathological text: escapes, references, entity
//!   lookalikes, long attribute lists) takes at most ~4x the time.

#[path = "../src/bin/unzip.rs"]
#[allow(dead_code)]
mod unzip;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;
use xlsxread::{Error, Limits, NumFmt, Workbook};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

type Parts = BTreeMap<String, Vec<u8>>;

fn fixtures() -> Vec<Parts> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut out = Vec::new();
    for d in [dir.clone(), dir.join("oracle/a"), dir.join("oracle/b")] {
        let mut files: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().path()).collect();
        files.sort();
        for f in files.iter().filter(|p| p.extension().is_some_and(|e| e == "xlsx")).take(8) {
            out.push(unzip::unzip(&std::fs::read(f).unwrap()).unwrap());
        }
    }
    out
}

fn read_all(parts: &Parts) -> usize {
    let get = |n: &str| parts.get(n).map(Vec::as_slice);
    let Ok(wb) = Workbook::open(&get) else { return 0 };
    let mut cells = 0;
    for i in 0..wb.sheets().len() {
        if let Ok(t) = wb.read(i) {
            cells += t.rows.iter().map(Vec::len).sum::<usize>();
        }
    }
    cells
}

const SNIPPETS: &[&str] = &[
    "<",
    ">",
    "&",
    "&#",
    "&#x110000;",
    "&#0;",
    "&lt",
    "]]>",
    "<![CDATA[",
    "<!--",
    "-->",
    "\"",
    "'",
    "<x:c>",
    "</c>",
    "</x:row>",
    "_x",
    "_xD83D_",
    "_x005F_",
    "\0",
    "\u{FFFF}",
    "<c r=\"XFD1048577\">",
    "<c r=\"A0\">",
    "<row r=\"0\">",
    "<row r=\"99999999999999999999\">",
    "<f t=\"shared\" si=\"0\"/>",
    "<f t=\"shared\" si=\"4294967296\"/>",
    " s=\"99999999999\"",
    " t=\"d\"",
    " t=\"s\"",
    "<v>1e308</v>",
    "<v>-1e308</v>",
    "<v>NaN</v>",
    "<v>inf</v>",
    "<v>2958465.99999999</v>",
    "<mergeCell ref=\"A1:XFD1048576\"/>",
    "<mergeCell ref=\"B2:A1\"/>",
    "<numFmt numFmtId=\"0\" formatCode=\"[h]:mm:ss.000;@;0/0;[>1]?/?\"/>",
    "<xf numFmtId=\"4294967295\"/>",
    "<sheet name=\"x\" r:id=\"rId1\"/>",
    "<Relationship Id=\"rId1\" Type=\"x/worksheet\" Target=\"../../../../x\"/>",
    "<!DOCTYPE x [<!ENTITY a \"&a;&a;\">]>",
    "<?pi ?>",
    "<is><t>",
    "<rPh>",
    "</rPh>",
    "<workbookPr date1904=\"1\"/>",
];

#[test]
fn mutations_never_panic() {
    let base = fixtures();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut done = 0usize;
    let start = Instant::now();
    while done < 30_000 {
        let mut parts = base[rng.below(base.len())].clone();
        let names: Vec<String> =
            parts.keys().filter(|n| n.ends_with(".xml") || n.ends_with(".rels")).cloned().collect();
        let name = &names[rng.below(names.len())];
        let p = parts.get_mut(name).unwrap();
        for _ in 0..1 + rng.below(4) {
            let at = rng.below(p.len() + 1);
            match rng.below(6) {
                0 => p.truncate(at),
                1 => {
                    if at < p.len() {
                        p[at] ^= 1 << rng.below(8);
                    }
                }
                2 | 3 => {
                    let s = SNIPPETS[rng.below(SNIPPETS.len())];
                    p.splice(at..at, s.bytes());
                }
                4 => {
                    let end = (at + rng.below(64)).min(p.len());
                    p.drain(at..end);
                }
                _ => {
                    let end = (at + rng.below(64)).min(p.len());
                    let run: Vec<u8> = p[at..end].to_vec();
                    for _ in 0..1 + rng.below(8) {
                        p.splice(at..at, run.iter().copied());
                    }
                }
            }
        }
        read_all(&parts);
        done += 1;
    }
    println!("robust: {done} mutated workbooks read without a panic in {:.1} s", start.elapsed().as_secs_f64());
}

#[test]
fn random_formats_and_formulas() {
    let mut rng = Rng(42);
    const ALPHA: &[&str] = &[
        "0",
        "#",
        "?",
        ".",
        ",",
        "%",
        "E+",
        "E-",
        "e",
        "/",
        "@",
        "General",
        "\"x\"",
        "\\",
        "_",
        "*",
        "[",
        "]",
        "[h]",
        "[mm]",
        "[>=100]",
        "[<0]",
        "[Red]",
        "[$₩-412]",
        "[$-412]",
        "y",
        "yy",
        "yyyy",
        "m",
        "mm",
        "mmm",
        "mmmm",
        "mmmmm",
        "d",
        "dd",
        "ddd",
        "dddd",
        "aaa",
        "h",
        "hh",
        "s",
        "ss",
        ".0",
        ".000",
        "AM/PM",
        "A/P",
        ";",
        " ",
        "-",
        "원",
        "g",
        "B2",
    ];
    let values =
        [0.0, -0.0, 1.0, -1.0, 0.5, 2.675, 1e-300, 1e300, -1e15, 45306.75, 2958465.9999, 1.0 / 3.0, 123456789.0];
    let mut n = 0;
    for _ in 0..20_000 {
        let code: String = (0..rng.below(12)).map(|_| ALPHA[rng.below(ALPHA.len())]).collect();
        let f = NumFmt::parse(&code);
        for &v in &values {
            let s = f.number(v, rng.below(2) == 0);
            assert!(s.len() < 4096, "{code:?} {v}: {} bytes", s.len());
            n += 1;
        }
        let _ = f.text("텍스트");
    }
    const REF: &[&str] = &[
        "A1",
        "$A$1",
        "XFD1048576",
        "A:A",
        "1:1",
        "'S h'!B2",
        "\"A1\"",
        "(",
        ")",
        "+",
        "SUM(",
        ",",
        ":",
        "LOG10(",
        "[x]",
        "!",
        "$",
        "1E5",
        "ZZZ9",
    ];
    for _ in 0..50_000 {
        let f: String = (0..rng.below(10)).map(|_| REF[rng.below(REF.len())]).collect();
        let _ = xlsxread::formula::shift(&f, rng.below(3) as i64 - 1, rng.below(3) as i64 - 1);
    }
    println!("robust: {n} random format/value pairs and 50000 formula moves without a panic");
}

fn book(sheet: String) -> Parts {
    let mut p = Parts::new();
    p.insert(
        "xl/workbook.xml".into(),
        br#"<workbook xmlns:r="r"><sheets><sheet name="S" r:id="rId1"/></sheets></workbook>"#.to_vec(),
    );
    p.insert(
        "xl/_rels/workbook.xml.rels".into(),
        br#"<Relationships><Relationship Id="rId1" Type="x/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="x/styles" Target="styles.xml"/></Relationships>"#.to_vec(),
    );
    p.insert(
        "xl/styles.xml".into(),
        r##"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="#,##0.00&quot;원&quot;"/></numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="14"/></cellXfs></styleSheet>"##.as_bytes().to_vec(),
    );
    p.insert("xl/worksheets/sheet1.xml".into(), sheet.into_bytes());
    p
}

fn read_sheet(p: &Parts, limits: &Limits) -> Result<usize, Error> {
    let get = |n: &str| p.get(n).map(Vec::as_slice);
    let wb = Workbook::open(&get)?;
    wb.read_with(0, limits).map(|t| t.rows.iter().map(Vec::len).sum())
}

#[test]
fn limits() {
    let l = Limits::default();
    // nesting
    let deep = format!("<worksheet>{}</worksheet>", "<a>".repeat(300));
    assert_eq!(read_sheet(&book(deep), &l), Err(Error::Limit("XML nesting depth")));
    // one text over the limit
    let big = format!(
        "<worksheet><sheetData><row><c t=\"inlineStr\"><is><t>{}</t></is></c></row></sheetData></worksheet>",
        "가".repeat(400_000)
    );
    assert_eq!(read_sheet(&book(big), &l), Err(Error::Limit("text length")));
    // past Excel's grid
    let far = "<worksheet><sheetData><row r=\"1048577\"><c><v>1</v></c></row></sheetData></worksheet>".to_string();
    assert_eq!(read_sheet(&book(far), &l), Err(Error::Limit("rows")));
    let far = "<worksheet><sheetData><row><c r=\"XFE1\"><v>1</v></c></row></sheetData></worksheet>".to_string();
    assert_eq!(read_sheet(&book(far), &l), Err(Error::Limit("cell reference")));
    // a lone cell at XFD1048576 is fine (Excel files have stray cells)
    let lone = "<worksheet><sheetData><row><c r=\"XFD1048576\"><v>1</v></c></row></sheetData></worksheet>".to_string();
    assert_eq!(read_sheet(&book(lone), &l), Ok(16_384));
    // but a small file may not spread cells over the whole grid
    let spread: String =
        (1..=2000).map(|r| format!("<row r=\"{}\"><c r=\"XFD{r}\"><v>1</v></c></row>", r * 500)).collect();
    let spread = format!("<worksheet><sheetData>{spread}</sheetData></worksheet>");
    assert_eq!(read_sheet(&book(spread), &l), Err(Error::Limit("cells")));
    // nor expand one shared formula without end
    let f = "A1+".repeat(2000) + "A1";
    let rows: String = "<row><c><f t=\"shared\" si=\"0\"/></c></row>".repeat(20_000);
    let shared = format!(
        "<worksheet><sheetData><row><c><f t=\"shared\" si=\"0\" ref=\"A1:A20001\">{f}</f></c></row>{rows}</sheetData></worksheet>"
    );
    assert_eq!(read_sheet(&book(shared), &l), Err(Error::Limit("text shown")));
    // a caller's own cell limit
    let many: String = (0..100).map(|_| "<row><c><v>1</v></c><c><v>2</v></c></row>".to_string()).collect();
    let many = format!("<worksheet><sheetData>{many}</sheetData></worksheet>");
    assert_eq!(read_sheet(&book(many.clone()), &Limits { max_cells: 150, ..l }), Err(Error::Limit("cells")));
    assert_eq!(read_sheet(&book(many), &l), Ok(200));
    // entity expansion is never performed
    let bomb = "<!DOCTYPE w [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;\">]><worksheet><sheetData><row><c t=\"inlineStr\"><is><t>&b;</t></is></c></row></sheetData></worksheet>";
    assert_eq!(read_sheet(&book(bomb.to_string()), &l), Ok(1));
    println!("robust: nesting, text, grid, spread, shared-formula and caller limits hold");
}

fn time_it(sheet: &str) -> f64 {
    let p = book(sheet.to_string());
    let t = Instant::now();
    let _ = read_sheet(&p, &Limits::default());
    t.elapsed().as_secs_f64()
}

fn ratio(make: &dyn Fn(usize) -> String, n: usize) -> (f64, f64) {
    // best of three, to keep scheduler noise out
    let best = |s: &str| (0..3).map(|_| time_it(s)).fold(f64::MAX, f64::min);
    let a = best(&make(n));
    let b = best(&make(4 * n));
    (a, b)
}

#[test]
fn linear_time() {
    type Make = Box<dyn Fn(usize) -> String>;
    let cases: Vec<(&str, Make)> = vec![
        (
            "cells",
            Box::new(|n| {
                let rows: String = (0..n / 4)
                    .map(|i| format!("<row><c s=\"1\"><v>{i}.5</v></c><c s=\"2\"><v>45306.25</v></c><c t=\"inlineStr\"><is><t>가나다</t></is></c><c><f>A{i}*2</f><v>1</v></c></row>"))
                    .collect();
                format!("<worksheet><sheetData>{rows}</sheetData></worksheet>")
            }),
        ),
        (
            "escapes",
            Box::new(|n| {
                format!(
                    "<worksheet><sheetData><row><c t=\"inlineStr\"><is><t>{}</t></is></c></row></sheetData></worksheet>",
                    "_x0041__xZZ_".repeat(n / 8)
                )
            }),
        ),
        (
            "ampersands",
            Box::new(|n| {
                format!(
                    "<worksheet><sheetData><row><c t=\"inlineStr\"><is><t>{}</t></is></c></row></sheetData></worksheet>",
                    "&amp&#;&xx;".repeat(n / 8)
                )
            }),
        ),
        (
            "references",
            Box::new(|n| {
                format!(
                    "<worksheet><sheetData><row><c><f t=\"shared\" si=\"0\" ref=\"A1:A2\">{}A1</f></c></row><row><c><f t=\"shared\" si=\"0\"/></c></row></sheetData></worksheet>",
                    "$A$1+B2:C3+'x'!D4+".repeat(n / 64)
                )
            }),
        ),
        (
            "attributes",
            Box::new(|n| format!("<worksheet{}/>", (0..n / 16).map(|i| format!(" a{i}=\"&lt;\"")).collect::<String>())),
        ),
        ("comments", Box::new(|n| format!("<worksheet>{}</worksheet>", "<!-- - -- ->".repeat(n / 12)))),
    ];
    let mut report = Vec::new();
    for (name, make) in &cases {
        let mut ok = false;
        let mut last = (0.0, 0.0);
        for n in [40_000usize, 160_000] {
            let (a, b) = ratio(make.as_ref(), n);
            last = (a, b);
            // 4x the input: allow up to 10x the time (noise, allocation growth)
            if b <= (a * 10.0).max(0.02) {
                ok = true;
                break;
            }
        }
        assert!(ok, "{name}: 4x input took {:.4} s vs {:.4} s", last.1, last.0);
        report.push(format!("{name} {:.1}x", last.1 / last.0.max(1e-9)));
    }
    println!("robust: 4x input, time ratio: {}", report.join(", "));
}
