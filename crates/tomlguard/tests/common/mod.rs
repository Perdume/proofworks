//! Test helpers: a small JSON reader (the crate has no dependencies, tests
//! neither) and comparison of tomlguard values with toml-test's tagged JSON.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use tomlguard::{Table, Value, Version, parse};

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<Json>),
    Obj(BTreeMap<String, Json>),
}

pub fn parse_json(s: &str) -> Json {
    let mut p = JsonP { b: s.as_bytes(), i: 0 };
    let v = p.value();
    p.ws();
    assert_eq!(p.i, p.b.len(), "trailing JSON");
    v
}

struct JsonP<'a> {
    b: &'a [u8],
    i: usize,
}

impl JsonP<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }
    fn value(&mut self) -> Json {
        self.ws();
        match self.b[self.i] {
            b'{' => {
                self.i += 1;
                let mut m = BTreeMap::new();
                self.ws();
                if self.b[self.i] == b'}' {
                    self.i += 1;
                    return Json::Obj(m);
                }
                loop {
                    self.ws();
                    let k = self.string();
                    self.ws();
                    assert_eq!(self.b[self.i], b':');
                    self.i += 1;
                    let v = self.value();
                    m.insert(k, v);
                    self.ws();
                    match self.b[self.i] {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            return Json::Obj(m);
                        }
                        c => panic!("bad JSON object at {} ({})", self.i, c as char),
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                self.ws();
                if self.b[self.i] == b']' {
                    self.i += 1;
                    return Json::Arr(a);
                }
                loop {
                    a.push(self.value());
                    self.ws();
                    match self.b[self.i] {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            return Json::Arr(a);
                        }
                        c => panic!("bad JSON array at {} ({})", self.i, c as char),
                    }
                }
            }
            b'"' => Json::Str(self.string()),
            b't' => {
                self.i += 4;
                Json::Bool(true)
            }
            b'f' => {
                self.i += 5;
                Json::Bool(false)
            }
            b'n' => {
                self.i += 4;
                Json::Null
            }
            _ => {
                let s = self.i;
                while self.i < self.b.len() && matches!(self.b[self.i], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
                    self.i += 1;
                }
                Json::Num(String::from_utf8(self.b[s..self.i].to_vec()).unwrap())
            }
        }
    }
    fn hex4(&mut self) -> u32 {
        let h = std::str::from_utf8(&self.b[self.i..self.i + 4]).unwrap();
        self.i += 4;
        u32::from_str_radix(h, 16).unwrap()
    }
    fn string(&mut self) -> String {
        assert_eq!(self.b[self.i], b'"');
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = self.b[self.i];
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).unwrap(),
                b'\\' => {
                    let e = self.b[self.i];
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let mut u = self.hex4();
                            if (0xD800..0xDC00).contains(&u) && self.b[self.i] == b'\\' && self.b[self.i + 1] == b'u' {
                                self.i += 2;
                                let lo = self.hex4();
                                u = 0x10000 + ((u - 0xD800) << 10) + (lo - 0xDC00);
                            }
                            char::from_u32(u).expect("JSON escape is a scalar value")
                        }
                        _ => panic!("bad JSON escape"),
                    };
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                _ => out.push(c),
            }
        }
    }
}

/// Compares a tomlguard table with toml-test's tagged JSON. Returns a
/// description of the first difference.
pub fn compare(have: &Table, want: &Json) -> Result<(), String> {
    cmp_table(have, want, "")
}

fn cmp_table(have: &Table, want: &Json, path: &str) -> Result<(), String> {
    let Json::Obj(m) = want else { return Err(format!("{path}: expected a non-table, got a table")) };
    if have.len() != m.len() {
        return Err(format!("{path}: {} keys, expected {}", have.len(), m.len()));
    }
    for (k, w) in m {
        let p = format!("{path}.{k}");
        match have.get(k) {
            None => return Err(format!("{p}: missing")),
            Some(v) => cmp_value(v, w, &p)?,
        }
    }
    Ok(())
}

fn cmp_value(have: &Value, want: &Json, path: &str) -> Result<(), String> {
    match have {
        Value::Table(t) => cmp_table(t, want, path),
        Value::Array(a) => {
            let Json::Arr(w) = want else { return Err(format!("{path}: got an array")) };
            if a.len() != w.len() {
                return Err(format!("{path}: {} elements, expected {}", a.len(), w.len()));
            }
            for (i, (x, y)) in a.iter().zip(w).enumerate() {
                cmp_value(x, y, &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        scalar => {
            let Json::Obj(m) = want else { return Err(format!("{path}: got a scalar")) };
            let (Some(Json::Str(ty)), Some(Json::Str(val))) = (m.get("type"), m.get("value")) else {
                return Err(format!("{path}: got a scalar, expected a table"));
            };
            if scalar.type_name() != ty {
                return Err(format!("{path}: type {}, expected {ty}", scalar.type_name()));
            }
            let ok = match scalar {
                Value::String(s) => s == val,
                Value::Integer(i) => i.to_string() == *val,
                Value::Boolean(b) => b.to_string() == *val,
                Value::Float(f) => float_eq(*f, val),
                Value::Datetime(d) => {
                    // Normalise the expected RFC 3339 text through a TOML parse
                    // (the inputs were written in many forms; this compares
                    // fields, offset included).
                    match parse(&format!("x = {val}"), Version::V1_1) {
                        Ok(t) => t.get("x") == Some(&Value::Datetime(*d)),
                        Err(_) => false,
                    }
                }
                _ => unreachable!(),
            };
            if ok { Ok(()) } else { Err(format!("{path}: value {scalar:?}, expected {val}")) }
        }
    }
}

fn float_eq(have: f64, want: &str) -> bool {
    let w = want.to_ascii_lowercase();
    if w.ends_with("nan") {
        return have.is_nan();
    }
    let wf: f64 = match w.trim_start_matches('+') {
        "inf" => f64::INFINITY,
        "-inf" => f64::NEG_INFINITY,
        x => x.parse().expect("expected float"),
    };
    wf.to_bits() == have.to_bits()
}

pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn read_list(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path).unwrap().lines().filter(|l| !l.trim().is_empty()).map(String::from).collect()
}

// ---- the oracle record's canonical form (research/tomlguard/oracles/run.py) ----

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + (m <= 2) as i64, m, d)
}

fn json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// The canonical JSON run.py writes for a value (`json.dumps(sort_keys=True,
/// separators=(",", ":"), ensure_ascii=False)` of the tagged form).
pub fn canonical(v: &Value) -> String {
    let mut out = String::new();
    canon_into(&mut out, v);
    out
}

fn pair(out: &mut String, tag: &str, s: &str) {
    out.push('[');
    json_str(out, tag);
    out.push(',');
    json_str(out, s);
    out.push(']');
}

fn canon_into(out: &mut String, v: &Value) {
    use tomlguard::Offset;
    match v {
        Value::String(s) => pair(out, "s", s),
        Value::Integer(i) => pair(out, "i", &i.to_string()),
        Value::Float(f) => pair(out, "f", &if f.is_nan() { "nan".to_string() } else { format!("{:016x}", f.to_bits()) }),
        Value::Boolean(b) => out.push_str(&format!("[\"b\",{b}]")),
        Value::Datetime(d) => {
            let frac = |t: &tomlguard::Time| format!("{:09}", t.nanosecond);
            match (d.date, d.time, d.offset) {
                (Some(dt), Some(t), Some(off)) => {
                    let shift = match off {
                        Offset::Z => 0,
                        Offset::Minutes(m) => m as i64,
                    };
                    let total = days_from_civil(dt.year as i64, dt.month as i64, dt.day as i64) * 1440 + t.hour as i64 * 60 + t.minute as i64 - shift;
                    let (days, mins) = (total.div_euclid(1440), total.rem_euclid(1440));
                    let (y, m, dd) = civil_from_days(days);
                    pair(out, "odt", &format!("{y:04}-{m:02}-{dd:02}T{:02}:{:02}:{:02}.{}Z", mins / 60, mins % 60, t.second, frac(&t)));
                }
                (Some(dt), Some(t), None) => {
                    pair(out, "ldt", &format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{}", dt.year, dt.month, dt.day, t.hour, t.minute, t.second, frac(&t)))
                }
                (Some(dt), None, _) => pair(out, "ld", &format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day)),
                (None, Some(t), _) => pair(out, "lt", &format!("{:02}:{:02}:{:02}.{}", t.hour, t.minute, t.second, frac(&t))),
                (None, None, _) => unreachable!(),
            }
        }
        Value::Array(a) => {
            out.push_str("[\"a\",[");
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canon_into(out, x);
            }
            out.push_str("]]");
        }
        Value::Table(t) => {
            out.push_str("[\"t\",{");
            let mut keys: Vec<&str> = t.keys().collect();
            keys.sort();
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_str(out, k);
                out.push(':');
                canon_into(out, t.get(k).unwrap());
            }
            out.push_str("}]");
        }
    }
}
