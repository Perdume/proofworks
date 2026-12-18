//! Helpers shared by the tests: fixtures, the engine's JSON, an .xlsx writer, a seeded RNG.
#![allow(dead_code)]

use labelprint::jv;
pub use jsonguard::Value;

pub const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// A fixture of apps/labelprint/tests/fixtures (written by research/labelprint/make_fixtures.py).
pub fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{ROOT}/apps/labelprint/tests/fixtures/{name}")).unwrap()
}

/// Run an operation and parse its metadata.
pub fn run(op: &str, input: &[u8], opts: &str) -> (Value, Vec<u8>) {
    let o = labelprint::run(op, input, opts.as_bytes());
    (jv::parse(o.meta.as_bytes()).unwrap(), o.data)
}

pub fn err(v: &Value) -> Option<String> {
    jv::get(v, "error").and_then(jv::as_str)
}

pub fn s(v: &Value, k: &str) -> String {
    jv::str_of(v, k)
}

pub fn n(v: &Value, k: &str) -> i64 {
    jv::get(v, k).and_then(jv::as_f64).map_or(-999, |x| x as i64)
}

/// The rules of the findings, in order.
pub fn rules(v: &Value) -> Vec<(String, i64)> {
    jv::arr_of(v, "findings").iter().map(|f| (s(f, "rule").trim_start_matches("labelprint/").to_string(), n(f, "row"))).collect()
}

/// An .xlsx of `rows` (the first a heading row), cells of digits stored as numbers.
pub fn xlsx(rows: &[Vec<&str>]) -> Vec<u8> {
    let mut w = ooxml::WorkbookWriter::new();
    w.start_sheet("주소", ooxml::SheetOptions { header_rows: 1, text_columns: vec![], autofilter: false });
    for r in rows {
        let vals: Vec<ooxml::Value<'_>> = r
            .iter()
            .map(|c| if c.is_empty() { ooxml::Value::Empty } else if c.bytes().all(|b| b.is_ascii_digit()) && !c.starts_with('0') { ooxml::Value::Number(c) } else { ooxml::Value::Text(c) })
            .collect();
        w.push_row(&vals);
    }
    let pkg = w.finish();
    let mut z = zipkit::write::Writer::new();
    let opt = zipkit::write::FileOptions { method: zipkit::write::Method::Deflate(6), ..Default::default() };
    for p in &pkg.parts {
        z.add_file(p.name.as_bytes(), &p.data, &opt).unwrap();
    }
    z.finish(b"")
}

/// SplitMix64.
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

/// Words to make addresses and names from.
pub const SIDO: &[&str] = &["서울특별시", "부산광역시", "대구광역시", "인천광역시", "대전광역시", "울산광역시", "세종특별자치시", "경기도", "강원특별자치도", "충청북도", "충청남도", "전북특별자치도", "경상북도", "경상남도", "제주특별자치도"];
pub const ROADS: &[&str] = &["세종대로", "테헤란로", "중앙대로", "올림픽로", "한누리대로", "도청로", "문연로", "효자로", "공평로", "둔산로"];
pub const NAMES: &[&str] = &["김민준", "이서연", "박도윤", "최하은", "정시우", "강지우", "조예준", "윤수아", "장주원", "임지호", "남궁민수", "Kim Minsu"];
