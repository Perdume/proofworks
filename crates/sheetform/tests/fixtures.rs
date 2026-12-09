//! The sheetform gate on its fixtures (research/sheetform/make_fixtures.py renders three
//! order-sheet shapes from one list of true orders and computes the expected outputs from
//! that list, not from the files):
//!
//! - every shape x form: the recipe file round-trips, the output table and the findings
//!   equal the expected ones, the written file reads back as the same table (CP949: with the
//!   replaced characters), and two runs give the same bytes;
//! - the forms give their sheet name and columns; suggestions pick the right columns;
//! - the example recipe round-trips and runs;
//! - mutated sources and recipes never panic;
//! - a 100,000-row order sheet converts (time recorded).
//!
//! With `SHEETFORM_DUMP=<dir>` the outputs are written there for the reader check
//! (openpyxl, pandas, LibreOffice) in research/sheetform/check_readers.py.

use sheetform::sheetmap::{ColRef, Step};
use sheetform::{Format, OpenOptions, Plan, json};
use std::path::PathBuf;
use std::time::Instant;

fn data(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(p)
}

fn read(p: &str) -> Vec<u8> {
    std::fs::read(data(p)).unwrap_or_else(|e| panic!("{p}: {e}"))
}

fn tsv(p: &str) -> Vec<Vec<String>> {
    String::from_utf8(read(p)).unwrap().lines().map(|l| l.split('\t').map(String::from).collect()).collect()
}

const PAIRS: [(&str, &str); 6] = [
    ("a-mall.xlsx", "a-invoice"),
    ("a-mall.xlsx", "a-upload"),
    ("b-legacy.csv", "b-invoice"),
    ("b-legacy.csv", "b-upload"),
    ("c-merged.xlsx", "c-invoice"),
    ("c-merged.xlsx", "c-upload"),
];

#[test]
fn fixtures() {
    let dump = std::env::var_os("SHEETFORM_DUMP").map(PathBuf::from);
    if let Some(d) = &dump {
        std::fs::create_dir_all(d).unwrap();
    }
    let mut cells = 0usize;
    let mut findings = 0usize;
    for (src, name) in PAIRS {
        let text = String::from_utf8(read(&format!("recipes/{name}.json"))).unwrap();
        let plan = Plan::from_json(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        // recipe file round trip: parse -> write gives the file, and reads back equal
        assert_eq!(plan.to_json(), text.trim_end(), "{name}: recipe does not round-trip");
        assert_eq!(Plan::from_json(&plan.to_json()).unwrap(), plan);
        let source = read(&format!("sources/{src}"));
        let (_, c, w) = sheetform::run_file(&source, &plan).unwrap_or_else(|e| panic!("{name}: {e}"));
        let want = tsv(&format!("expected/{name}.tsv"));
        let mut got = vec![c.table.header.clone()];
        got.extend(c.table.rows.iter().cloned());
        for (i, (g, e)) in got.iter().zip(want.iter()).enumerate() {
            assert_eq!(g, e, "{name}: row {i} differs");
        }
        assert_eq!(got.len(), want.len(), "{name}: row count");
        cells += got.iter().map(Vec::len).sum::<usize>();
        // findings
        let mut all: Vec<_> = c.warnings.iter().chain(w.warnings.iter()).collect();
        all.sort_by_key(|x| (x.row, x.col));
        let got_w: Vec<Vec<String>> =
            all.iter().map(|x| vec![x.kind.into(), x.row.to_string(), x.col.to_string(), x.value.clone()]).collect();
        let want_w = tsv(&format!("expected/{name}.warnings.tsv"));
        assert_eq!(got_w, want_w, "{name}: findings differ");
        findings += got_w.len();
        // the written file reads back as the table
        let back = sheetform::reread(&w.bytes).unwrap_or_else(|e| panic!("{name}: reread: {e}"));
        let expect_back: Vec<Vec<String>> = if plan.format == Format::Csv && plan.csv == sheetform::CsvEncoding::Cp949 {
            c.table
                .rows
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|v| {
                            hanenc::cp949::decode(&hanenc::cp949::encode(v, hanenc::cp949::Fallback::Similar).bytes)
                                .text
                        })
                        .collect()
                })
                .collect()
        } else {
            c.table.rows.clone()
        };
        assert_eq!(back.header, c.table.header, "{name}: reread header");
        assert_eq!(back.rows, expect_back, "{name}: reread rows");
        // the right container
        match plan.format {
            Format::Xlsx => assert!(w.bytes.starts_with(b"PK\x03\x04") && w.ext == "xlsx"),
            Format::Csv => assert!(w.ext == "csv" && !w.bytes.starts_with(b"\xEF\xBB\xBF")),
        }
        // deterministic
        let (_, _, w2) = sheetform::run_file(&source, &plan).unwrap();
        assert_eq!(w.bytes, w2.bytes, "{name}: output differs between runs");
        if let Some(d) = &dump {
            std::fs::write(d.join(format!("{name}.{}", w.ext)), &w.bytes).unwrap();
        }
    }
    println!(
        "fixtures: 6 pairs (3 order-sheet shapes x 2 forms), {cells} cells and {findings} findings as expected; recipes round-trip; outputs read back; deterministic"
    );
}

#[test]
fn forms_and_suggestions() {
    let inv = sheetform::template(&read("forms/invoice-form.xlsx"), &OpenOptions::default()).unwrap();
    assert_eq!(inv.sheet, "송장업로드");
    assert_eq!(
        inv.headers,
        [
            "받는분성명",
            "받는분전화번호",
            "받는분우편번호",
            "받는분주소(전체)",
            "품목명",
            "내품수량",
            "배송메세지",
            "운임구분",
            "주문번호"
        ]
    );
    let up = sheetform::template(&read("forms/upload-form.csv"), &OpenOptions::default()).unwrap();
    assert_eq!(up.headers, ["주문일자", "수취인", "휴대폰", "우편번호", "주소", "상품", "수량", "배송요청사항"]);
    // suggestions for shape a -> invoice
    let a = sheetform::open(&read("sources/a-mall.xlsx"), &OpenOptions::default()).unwrap();
    let r = sheetform::suggest(&a.headers, &inv.headers);
    let first = |i: usize| r.columns[i].steps.first().cloned();
    assert_eq!(first(0), Some(Step::Col(ColRef::Name("수령인".into()))));
    assert_eq!(
        r.columns[1].steps,
        vec![Step::Col(ColRef::Name("수령인연락처1".into())), Step::Phone(sheetform::sheetmap::PhoneStyle::Hyphen)]
    );
    assert_eq!(r.columns[2].steps, vec![Step::Col(ColRef::Name("우편번호".into())), Step::Zip5]);
    assert_eq!(
        r.columns[3].steps,
        vec![Step::Join {
            cols: vec![ColRef::Name("배송지".into()), ColRef::Name("상세주소".into())],
            sep: " ".into()
        }]
    );
    assert_eq!(first(4), Some(Step::Col(ColRef::Name("상품명".into()))));
    assert_eq!(first(5), Some(Step::Col(ColRef::Name("수량".into()))));
    assert_eq!(first(6), Some(Step::Col(ColRef::Name("배송메세지".into()))));
    assert!(r.columns[7].steps.is_empty(), "운임구분 has no source column");
    assert_eq!(first(8), Some(Step::Col(ColRef::Name("주문번호".into()))));
    // shape c -> upload form
    let c = sheetform::open(&read("sources/c-merged.xlsx"), &OpenOptions::default()).unwrap();
    let r = sheetform::suggest(&c.headers, &up.headers);
    let picked: Vec<Option<Step>> = r.columns.iter().map(|c| c.steps.first().cloned()).collect();
    let col = |n: &str| Some(Step::Col(ColRef::Name(n.into())));
    assert_eq!(picked[0], col("주문일"));
    assert_eq!(picked[1], col("받는 사람"));
    assert_eq!(picked[2], col("연락처"));
    assert_eq!(picked[3], col("우편"));
    assert_eq!(picked[5], col("상품"));
    assert_eq!(picked[6], col("수량"));
    assert_eq!(picked[7], col("요청사항"));
    println!(
        "forms and suggestions: 2 forms read; 15 suggested columns as a person would pick them, 운임구분 (no source column) left empty"
    );
}

#[test]
fn example_recipe() {
    let p = sheetform::example_plan();
    let t = p.to_json();
    assert_eq!(Plan::from_json(&t).unwrap(), p);
    assert_eq!(Plan::from_json(&t).unwrap().to_json(), t);
    let csv = "수령인,연락처,우편번호,주소,상세주소,상품명,옵션,수량,배송메모\r\n홍길동,010.1111.2222,4524,서울 중구 세종대로 110,3층,사과,5kg,,\r\n";
    let (_, c, w) = sheetform::run_file(csv.as_bytes(), &p).unwrap();
    assert_eq!(
        c.table.rows[0],
        ["홍길동", "010-1111-2222", "04524", "서울 중구 세종대로 110 3층", "사과 / 5kg", "1", "", "선불"]
    );
    assert!(c.warnings.is_empty());
    assert_eq!(w.ext, "xlsx");
    // the version gate
    let bumped = t.replacen("\"sheetform\":1", "\"sheetform\":2", 1);
    assert!(Plan::from_json(&bumped).unwrap_err().to_string().contains("버전"));
    let bumped = t.replacen("\"version\":1", "\"version\":9", 1);
    assert!(Plan::from_json(&bumped).unwrap_err().to_string().contains("버전"));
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
        (self.next() % n.max(1) as u64) as usize
    }
}

#[test]
fn robustness() {
    let mut rng = Rng(0x5eed_f0f0);
    let plan = Plan::from_json(&String::from_utf8(read("recipes/a-invoice.json")).unwrap()).unwrap();
    let mut runs = 0;
    for src in ["sources/a-mall.xlsx", "sources/b-legacy.csv", "sources/c-merged.xlsx", "forms/invoice-form.xlsx"] {
        let base = read(src);
        for _ in 0..1500 {
            let mut b = base.clone();
            match rng.below(3) {
                0 => {
                    let n = rng.below(b.len());
                    b.truncate(n)
                }
                1 => {
                    for _ in 0..1 + rng.below(8) {
                        let i = rng.below(b.len());
                        b[i] = rng.next() as u8;
                    }
                }
                _ => {
                    let i = rng.below(b.len());
                    let j = rng.below(b.len());
                    let chunk = b[i.min(j)..i.max(j)].to_vec();
                    let k = rng.below(b.len());
                    b.splice(k..k, chunk);
                }
            }
            let _ = sheetform::open(&b, &OpenOptions::default());
            let _ = sheetform::run_file(&b, &plan);
            runs += 1;
        }
    }
    // the workbook parts themselves (inside the ZIP a flip mostly breaks the CRC first)
    let zip = read("sources/c-merged.xlsx");
    let ar = zipkit::read::Archive::open(&zip[..]).unwrap();
    let parts: Vec<(String, Vec<u8>)> = ar
        .entries
        .iter()
        .map(|e| (String::from_utf8_lossy(&e.name).into_owned(), ar.extract(&zip[..], e, 1 << 24).unwrap()))
        .collect();
    for _ in 0..4000 {
        let k = rng.below(parts.len());
        let mut p = parts.clone();
        let b = &mut p[k].1;
        for _ in 0..1 + rng.below(6) {
            if b.is_empty() {
                break;
            }
            let i = rng.below(b.len());
            match rng.below(3) {
                0 => b[i] = b"<>/\"&;=_x0\xff"[rng.below(11)],
                1 => {
                    b.remove(i);
                }
                _ => b.truncate(i),
            }
        }
        let get = |n: &str| p.iter().find(|(x, _)| x == n).map(|(_, d)| d.as_slice());
        if let Ok(wb) = sheetform::standin::xlsxread::Workbook::open(&get) {
            for i in 0..wb.sheets().len() {
                let _ = wb.read(i);
            }
        }
        runs += 1;
    }
    let text = String::from_utf8(read("recipes/c-upload.json")).unwrap();
    let chars: Vec<char> = text.chars().collect();
    for _ in 0..4000 {
        let mut c = chars.clone();
        for _ in 0..1 + rng.below(4) {
            let i = rng.below(c.len());
            match rng.below(3) {
                0 => {
                    c.remove(i);
                }
                1 => c.insert(i, ['{', '}', '[', ']', '"', ',', ':', '0', '-', 'x', '\\'][rng.below(11)]),
                _ => c[i] = ['{', '}', '"', '1', ' '][rng.below(5)],
            }
        }
        let s: String = c.into_iter().collect();
        if let Ok(p) = Plan::from_json(&s) {
            let _ = sheetform::run_file(&read("sources/c-merged.xlsx"), &p);
            assert_eq!(Plan::from_json(&p.to_json()).unwrap(), p);
        }
        let _ = json::parse(&s);
        runs += 1;
    }
    println!("sheetform robustness: {runs} mutated sources, forms and recipes, no panic");
}

#[test]
fn hundred_thousand_rows() {
    let mut csv = String::from("주문번호,주문일시,수령인,연락처,우편번호,주소,상세주소,상품명,옵션,수량,배송메모\r\n");
    let mut rng = Rng(42);
    for i in 0..100_000 {
        let phone = match i % 4 {
            0 => format!("010{:08}", rng.below(100_000_000)),
            1 => format!("010-{:04}-{:04}", rng.below(10_000), rng.below(10_000)),
            2 => format!("+82 10 {:04} {:04}", rng.below(10_000), rng.below(10_000)),
            _ => format!("02-{:03}-{:04}", 200 + rng.below(800), rng.below(10_000)),
        };
        csv.push_str(&format!(
            "2026{:04},2026-12-09 {:02}:{:02}:00,고객{i},{phone},{},서울특별시 중구 세종대로 {},{}층,상품 {},옵션 {},{},\r\n",
            i,
            i % 24,
            i % 60,
            1000 + rng.below(60_000),
            1 + rng.below(200),
            1 + rng.below(30),
            rng.below(500),
            rng.below(5),
            1 + rng.below(5)
        ));
    }
    let mut p = sheetform::example_plan();
    p.title = String::from("10만 줄");
    let t = Instant::now();
    let (_, c, w) = sheetform::run_file(csv.as_bytes(), &p).unwrap();
    let ms = t.elapsed().as_millis();
    assert_eq!(c.table.rows.len(), 100_000);
    assert_eq!(c.warnings.iter().filter(|w| w.kind == "phone").count(), 0);
    let back = sheetform::reread(&w.bytes).unwrap();
    assert_eq!(back.rows.len(), 100_000);
    assert_eq!(back.rows[99_999], c.table.rows[99_999]);
    println!(
        "sheetform 100,000 rows: CSV {:.1} MB -> .xlsx {:.1} MB in {ms} ms (read, recipe, write, zip), read back equal",
        csv.len() as f64 / 1e6,
        w.bytes.len() as f64 / 1e6
    );
}
