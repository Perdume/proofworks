//! Numbers reach Excel exactly. jsonguard (a lossless JSON reader of this workspace) reads
//! every JSON answer of the fixtures and 2,000 generated ones; for each number inside a record
//! the table must hold the same token, and the workbook a number cell of the same value
//! (when the column is a number column) or the token as text (when it is not).

mod common;

use apidata::ooxml::reader::Cell;
use apidata::treeflat::ColumnKind;
use apidata::{Input, Target, convert, write};
use common::*;
use jsonguard::Value;

fn key(k: &[u16]) -> String {
    String::from_utf16(k).unwrap()
}

/// The value at a dotted path (`response.body.items.item`).
fn at<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = v;
    for part in path.split('.') {
        match cur {
            Value::Object(m) => cur = &m.iter().rev().find(|(k, _)| key(k) == part)?.1,
            _ => return None,
        }
    }
    Some(cur)
}

/// (column, number token) of every number below a record, columns named as treeflat names
/// them with arrays numbered (`a.b[0].c`).
fn numbers(v: &Value, path: &str, out: &mut Vec<(String, String)>) {
    match v {
        Value::Number(n) => out.push((path.to_string(), n.raw.clone())),
        Value::Object(m) => {
            for (k, x) in m {
                let k = key(k);
                numbers(x, &if path.is_empty() { k } else { format!("{path}.{k}") }, out);
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                numbers(x, &format!("{path}[{i}]"), out);
            }
        }
        _ => {}
    }
}

/// The value of a decimal token as an exact (digits, exponent) pair: 82500 = ("825", 2).
fn exact(tok: &str) -> (bool, String, i64) {
    let t = tok.trim_start_matches('+');
    let neg = t.starts_with('-');
    let t = t.trim_start_matches('-');
    let (m, e) = match t.find(['e', 'E']) {
        Some(i) => (&t[..i], t[i + 1..].parse::<i64>().unwrap()),
        None => (t, 0),
    };
    let (int, frac) = m.split_once('.').unwrap_or((m, ""));
    let digits = format!("{int}{frac}");
    let exp = e - frac.len() as i64;
    let trimmed = digits.trim_start_matches('0');
    let zeros = trimmed.len() - trimmed.trim_end_matches('0').len();
    let d = trimmed.trim_end_matches('0').to_string();
    if d.is_empty() {
        return (false, String::from("0"), 0);
    }
    (neg, d, exp + zeros as i64)
}

/// Checks one JSON answer; returns how many numbers were compared.
fn check(name: &str, utf8: &[u8], bytes: &[u8]) -> usize {
    let v = jsonguard::parse(utf8).unwrap_or_else(|e| panic!("{name}: jsonguard: {e:?}"));
    let c = convert(&[Input { name, bytes }], &Default::default());
    let Some(path) = c.pages[0].record_path.clone() else { return 0 };
    let records: Vec<&Value> = match at(&v, &path) {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(x) => vec![x],
        None => panic!("{name}: jsonguard finds nothing at {path}"),
    };
    assert_eq!(records.len(), c.table.rows.len(), "{name}: records");
    let out = write(&c, Target::Xlsx);
    let sheet = &sheets(&out.bytes)[0];
    let mut n = 0;
    for (r, rec) in records.iter().enumerate() {
        let mut found = Vec::new();
        numbers(rec, "", &mut found);
        for (col_name, tok) in found {
            let col = c.table.column(&col_name).unwrap_or_else(|| panic!("{name}: no column {col_name}"));
            assert_eq!(c.table.get(r, col).unwrap().text, tok, "{name}: row {r} {col_name}: token changed");
            let cell = &sheet.rows[r + 1][col];
            match (c.table.columns[col].kind, cell) {
                (ColumnKind::Number, Cell::Number(x)) => {
                    assert_eq!(exact(x), exact(&tok), "{name}: row {r} {col_name}: {x} is not {tok}");
                    assert_eq!(x.parse::<f64>().unwrap(), tok.parse::<f64>().unwrap(), "{name}: {x} vs {tok}");
                }
                (ColumnKind::Number, Cell::Text(t)) => {
                    // only a value Excel cannot hold exactly
                    assert!(apidata::excel_number(&tok).is_none() && t == &tok, "{name}: row {r} {col_name}: {t}");
                }
                (ColumnKind::Text, Cell::Text(t)) => assert_eq!(t, &tok, "{name}: row {r} {col_name}"),
                (k, x) => panic!("{name}: row {r} {col_name}: {k:?} column holds {x:?}"),
            }
            n += 1;
        }
    }
    n
}

#[test]
fn fixture_numbers_match_jsonguard() {
    let mut n = 0;
    for dir in scenarios() {
        for (name, bytes) in inputs(&dir) {
            if !name.ends_with(".json") {
                continue;
            }
            let utf8 = if bytes.starts_with(b"\xFF\xFE") {
                let units: Vec<u16> = bytes[2..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                String::from_utf16(&units).unwrap().into_bytes()
            } else {
                bytes.clone()
            };
            n += check(&name, &utf8, &bytes);
        }
    }
    assert!(n >= 20, "{n}");
    println!("numbers: {n} JSON numbers of the fixtures reach the workbook as jsonguard reads them");
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn digits(rng: &mut Rng, n: u64) -> String {
    (0..n).map(|_| char::from(b'0' + rng.below(10) as u8)).collect()
}

/// A JSON number token of many shapes: -0, 0.0, 1.50, 1e5, 2.5E-3, 15 and 16 digits.
fn token(rng: &mut Rng) -> String {
    let int = match rng.below(5) {
        0 => String::from("0"),
        1 => format!("{}", rng.below(9) + 1),
        _ => {
            let len = rng.below(16) + 1;
            format!("{}{}", rng.below(9) + 1, digits(rng, len - 1))
        }
    };
    let mut t = String::new();
    if rng.below(4) == 0 {
        t.push('-');
    }
    t.push_str(&int);
    if rng.below(3) == 0 {
        let len = rng.below(6) + 1;
        t.push('.');
        t.push_str(&digits(rng, len));
    }
    if rng.below(6) == 0 {
        t.push(if rng.below(2) == 0 { 'e' } else { 'E' });
        match rng.below(3) {
            0 => t.push('-'),
            1 => t.push('+'),
            _ => {}
        }
        t.push_str(&format!("{}", rng.below(8)));
    }
    t
}

#[test]
fn generated_numbers_match_jsonguard() {
    let mut rng = Rng(20261218);
    let mut n = 0;
    for doc in 0..2000 {
        let rows = rng.below(6) + 1;
        let cols = rng.below(4) + 1;
        let mut items = Vec::new();
        for _ in 0..rows {
            let fields: Vec<String> = (0..cols)
                .map(|c| {
                    if rng.below(10) == 0 {
                        format!(
                            "\"v{c}\":{{\"x\":{},\"y\":[{},{}]}}",
                            token(&mut rng),
                            token(&mut rng),
                            token(&mut rng)
                        )
                    } else {
                        format!("\"v{c}\":{}", token(&mut rng))
                    }
                })
                .collect();
            items.push(format!("{{{}}}", fields.join(",")));
        }
        let text = format!(
            "{{\"response\":{{\"header\":{{\"resultCode\":\"00\"}},\"body\":{{\"items\":{{\"item\":[{}]}},\"totalCount\":{rows}}}}}}}",
            items.join(",")
        );
        n += check(&format!("generated #{doc}"), text.as_bytes(), text.as_bytes());
    }
    assert!(n > 5000, "{n}");
    println!("numbers: {n} generated JSON numbers reach the workbook as jsonguard reads them");
}
