//! Every output reads back to exactly the values written: the `.xlsx` through `ooxml::reader`,
//! the CSV files through the reader and the matching decoder.

use std::path::Path;

use csvfix::{FileOptions, Settings, Target, convert, csv, legacy_value, load, output_value};
use ooxml::reader::Cell;
use zipkit::read::Archive;

fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let a = Archive::open(bytes).expect("zip");
    a.entries
        .iter()
        .map(|e| (String::from_utf8(e.name.clone()).unwrap(), a.extract(bytes, e, 1 << 30).expect("entry")))
        .collect()
}

fn read_xlsx(bytes: &[u8]) -> Vec<ooxml::reader::Sheet> {
    let parts = unzip(bytes);
    let refs: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    ooxml::reader::read(&refs).expect("workbook")
}

/// What the output must hold for one input value.
fn expected(s: &str, st: &Settings) -> String {
    let v = output_value(s, st).into_owned();
    if st.target == Target::LegacyCsv { legacy_value(&v, st.fallback, |_, _| {}) } else { v }
}

/// Converts one file and checks that every value reads back.
fn check_file(name: &str, bytes: &[u8], st: &Settings) {
    let l = load(name, bytes, &FileOptions::default());
    let o = convert(&[(name, bytes, FileOptions::default())], st);
    let rows = &l.table.rows;
    match st.target {
        Target::Xlsx => {
            let sheets = read_xlsx(&o.bytes);
            assert_eq!(sheets.len(), 1, "{name}");
            let s = &sheets[0];
            let text_cols = &o.text_columns[0];
            for (r, row) in rows.iter().enumerate() {
                for (c, v) in row.iter().enumerate() {
                    let want = expected(v, st);
                    let got = s.rows.get(r).and_then(|x| x.get(c)).cloned().unwrap_or(Cell::Empty);
                    match got {
                        Cell::Empty => assert!(want.is_empty(), "{name} r{r} c{c}: {want:?} missing"),
                        Cell::Text(t) => assert_eq!(t, want, "{name} r{r} c{c}"),
                        Cell::Number(n) => {
                            assert_eq!(n, want, "{name} r{r} c{c}");
                            assert!(
                                !text_cols.contains(&c) && r >= l.header_rows(),
                                "{name}: number in text column {c}"
                            );
                        }
                        other => panic!("{name} r{r} c{c}: {other:?}"),
                    }
                }
                let len = s.rows.get(r).map_or(0, Vec::len);
                assert!(len <= row.len(), "{name} r{r}: extra cells");
            }
            assert!(s.rows.len() <= rows.len().max(1));
        }
        t => {
            let text = match t {
                Target::ExcelCsv => {
                    assert!(o.bytes.starts_with(b"\xEF\xBB\xBF"), "{name}: BOM");
                    String::from_utf8(o.bytes[3..].to_vec()).unwrap()
                }
                Target::WebCsv => {
                    assert!(!o.bytes.starts_with(b"\xEF\xBB\xBF"));
                    String::from_utf8(o.bytes.clone()).unwrap()
                }
                _ => hanenc::cp949::decode_strict(&o.bytes).expect("valid CP949"),
            };
            if t == Target::WebCsv {
                assert!(!text.replace("\r\n", "").contains('\r') || rows.iter().flatten().any(|v| v.contains('\r')));
            }
            let back = csv::parse(&text, b',');
            assert_eq!(back.irregular, csv::Irregular::default(), "{name}");
            let want: Vec<Vec<String>> = rows.iter().map(|r| r.iter().map(|v| expected(v, st)).collect()).collect();
            assert_eq!(back.rows, want, "{name} as {}", t.code());
        }
    }
    // the same input always gives the same bytes
    assert_eq!(convert(&[(name, bytes, FileOptions::default())], st).bytes, o.bytes, "{name}: not deterministic");
}

fn settings() -> Vec<Settings> {
    let mut v = Vec::new();
    for target in Target::ALL {
        v.push(Settings { target, ..Settings::default() });
        v.push(Settings {
            target,
            formula_guard: true,
            trim: true,
            nfc: false,
            fallback: csvfix::Fallback::NumericRef,
            ..Settings::default()
        });
    }
    v
}

#[test]
fn corpus_round_trips_in_every_output() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/diag");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let name = e.unwrap().file_name().into_string().unwrap();
        if name.ends_with(".expect") {
            continue;
        }
        let bytes = std::fs::read(dir.join(&name)).unwrap();
        for st in settings() {
            check_file(&name, &bytes, &st);
            n += 1;
        }
    }
    assert!(n >= 100, "{n}");
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const PIECES: &[&str] = &[
    "0",
    "007",
    "01012345678",
    "1234567812345678",
    "202412090001",
    "1.5",
    "1.50",
    "-0",
    "1,000",
    "50%",
    "1-2",
    "SEP1",
    "10:30",
    "TRUE",
    "true",
    "=1+1",
    "+82 10",
    "@x",
    "-",
    "가",
    "한글",
    "\u{1112}\u{1161}\u{11ab}",
    "😀",
    "₩",
    "똠",
    "é",
    " ",
    "\u{3000}",
    "\t",
    "\"",
    ",",
    ";",
    "|",
    "\n",
    "\r\n",
    "\r",
    "a",
    "x_x000D_",
    "_x005F_",
    "<&>",
    "\u{1}",
    "\u{FFFE}",
    "3.14159265358979",
];

fn random_value(rng: &mut Rng) -> String {
    let mut s = String::new();
    for _ in 0..rng.below(4) {
        s.push_str(PIECES[rng.below(PIECES.len())]);
    }
    s
}

#[test]
fn random_tables_round_trip() {
    let mut rng = Rng(0x5eed_c5f1);
    let mut tables = 0;
    for _ in 0..300 {
        let width = 1 + rng.below(6);
        let height = 1 + rng.below(12);
        let rows: Vec<Vec<String>> =
            (0..height).map(|_| (0..width).map(|_| random_value(&mut rng)).collect()).collect();
        let delim = csv::DELIMITERS[rng.below(4)];
        let mut src = String::new();
        for r in &rows {
            let refs: Vec<&str> = r.iter().map(String::as_str).collect();
            csv::write_row(&mut src, &refs, delim, if rng.below(2) == 0 { "\r\n" } else { "\n" });
        }
        // (a short file without a byte order mark can be valid in two encodings: that is
        // detection's business, tested in hanenc, so it is named here)
        let (bytes, encoding) = match rng.below(3) {
            0 => (src.clone().into_bytes(), Some(csvfix::Encoding::Utf8)),
            1 => (hanenc::utf8::encode_with_bom(&src), None),
            _ => (hanenc::utf16::encode(&src, hanenc::utf16::Endian::Little, true), None),
        };
        // the reader gets the table back when told the delimiter
        let fo = FileOptions { delimiter: Some(delim), encoding, ..FileOptions::default() };
        let l = load("t.csv", &bytes, &fo);
        assert_eq!(l.table.rows, rows, "{src:?}");
        for st in settings() {
            let o = convert(&[("t.csv", &bytes, fo.clone())], &st);
            if st.target == Target::Xlsx {
                let sheets = read_xlsx(&o.bytes);
                for (r, row) in rows.iter().enumerate() {
                    for (c, v) in row.iter().enumerate() {
                        let want = expected(v, &st);
                        let got = sheets[0].rows.get(r).and_then(|x| x.get(c)).cloned().unwrap_or(Cell::Empty);
                        let got = match got {
                            Cell::Empty => String::new(),
                            Cell::Text(t) | Cell::Number(t) => t,
                            other => panic!("{other:?}"),
                        };
                        assert_eq!(got, want, "r{r} c{c} of {src:?}");
                    }
                }
            } else {
                let text = match st.target {
                    Target::ExcelCsv => String::from_utf8(o.bytes[3..].to_vec()).unwrap(),
                    Target::WebCsv => String::from_utf8(o.bytes.clone()).unwrap(),
                    _ => hanenc::cp949::decode_strict(&o.bytes).unwrap(),
                };
                let want: Vec<Vec<String>> =
                    rows.iter().map(|r| r.iter().map(|v| expected(v, &st)).collect()).collect();
                assert_eq!(csv::parse(&text, b',').rows, want, "{src:?}");
            }
        }
        tables += 1;
    }
    assert_eq!(tables, 300);
}

#[test]
fn formula_guard_and_fallbacks() {
    let src = "name,comment\na,=1+1\nb,-2+3\nc,-5\nd,\t=x\ne,@SUM(1)\nf,😀 café\n";
    let st = Settings { target: Target::ExcelCsv, formula_guard: true, ..Settings::default() };
    let o = convert(&[("f.csv", src.as_bytes(), FileOptions::default())], &st);
    let text = String::from_utf8(o.bytes[3..].to_vec()).unwrap();
    assert_eq!(text, "name,comment\r\na,'=1+1\r\nb,'-2+3\r\nc,-5\r\nd,'\t=x\r\ne,'@SUM(1)\r\nf,😀 café\r\n");
    assert_eq!(o.guarded, 4);
    // the xlsx never needs the guard: values are text
    let x = convert(
        &[("f.csv", src.as_bytes(), FileOptions::default())],
        &Settings { formula_guard: true, ..Settings::default() },
    );
    assert_eq!(x.guarded, 0);
    let cases = [
        (csvfix::Fallback::Similar, "f,? cafe"),
        (csvfix::Fallback::Question, "f,? caf?"),
        (csvfix::Fallback::Drop, "f, caf"),
        (csvfix::Fallback::NumericRef, "f,&#128512; caf&#233;"),
    ];
    for (fb, last) in cases {
        let st = Settings { target: Target::LegacyCsv, fallback: fb, ..Settings::default() };
        let o = convert(&[("f.csv", src.as_bytes(), FileOptions::default())], &st);
        let text = hanenc::cp949::decode_strict(&o.bytes).unwrap();
        assert!(text.ends_with(&format!("{last}\r\n")), "{fb:?}: {text:?}");
        assert_eq!(o.replaced.len(), 2, "{fb:?}");
        assert_eq!((o.replaced[0].row, o.replaced[0].col), (7, 1));
    }
}

#[test]
fn several_files() {
    let a = "이름,전화\n김,010\n".as_bytes();
    let b = "x;y\n1;2\n".as_bytes();
    let c = "이름,전화\n이,011\n".as_bytes();
    let files = [
        ("고객.csv", a, FileOptions::default()),
        ("b.csv", b, FileOptions::default()),
        ("고객.CSV", c, FileOptions::default()),
    ];
    let o = convert(&files, &Settings::default());
    assert_eq!(o.filename, "고객 외 2개.xlsx");
    let sheets = read_xlsx(&o.bytes);
    let names: Vec<&str> = sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["고객", "b", "고객 (2)"]);
    assert_eq!(sheets[1].rows[1], [Cell::Number("1".into()), Cell::Number("2".into())]);
    assert_eq!(sheets[2].rows[1][1], Cell::Text("011".into()));
    let z = convert(&files, &Settings { target: Target::ExcelCsv, ..Settings::default() });
    assert_eq!(z.filename, "고객 외 2개 (엑셀용).zip");
    assert_eq!(z.mime, "application/zip");
    let names: Vec<String> = unzip(&z.bytes).into_iter().map(|e| e.0).collect();
    assert_eq!(names, ["고객 (엑셀용).csv", "b (엑셀용).csv", "고객 (엑셀용) (2).csv"]);
}

#[test]
fn text_columns_can_be_chosen() {
    let src = "a,b\n1,2\n3,4\n".as_bytes();
    let fo = FileOptions { text_columns: Some(vec![1]), ..FileOptions::default() };
    let o = convert(&[("t.csv", src, fo)], &Settings::default());
    let s = &read_xlsx(&o.bytes)[0];
    assert_eq!(s.rows[1], [Cell::Number("1".into()), Cell::Text("2".into())]);
    assert_eq!(o.text_columns, [vec![1]]);
}
