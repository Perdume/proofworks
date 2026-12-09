//! PyYAML 6.0.3 (`yaml.safe_load`) and ruamel.yaml 0.19.1 (`typ='safe'`):
//! implicit resolvers (resolver.py) and the safe constructors
//! (constructor.py), YAML 1.1 for PyYAML, 1.2 or 1.1 for ruamel.

use alloc::format;
use alloc::string::String;

use super::civil::{self, Stamp};
use super::num;
use super::pat::{Cur, dig, dig_, whole};
use super::{Refusal, Value};

/// A resolved tag of the Python readers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tag {
    Bool,
    Float,
    Int,
    Merge,
    Null,
    Timestamp,
    Value,
    Str,
}

/// `[eE][-+][0-9]+` (signed exponent) or `[eE][-+]?[0-9]+`.
fn exponent(c: &mut Cur, sign_required: bool) -> bool {
    let save = c.i;
    if !(c.eat(b'e') || c.eat(b'E')) {
        return false;
    }
    let signed = c.eat(b'-') || c.eat(b'+');
    if (sign_required && !signed) || c.eat_while(dig) == 0 {
        c.i = save;
        return false;
    }
    true
}

fn special_float(s: &str) -> bool {
    let t = s.strip_prefix(['-', '+']).unwrap_or(s);
    matches!(t, ".inf" | ".Inf" | ".INF") || matches!(s, ".nan" | ".NaN" | ".NAN")
}

/// PyYAML's float pattern (YAML 1.1); `ruamel11` is ruamel's 1.1 variant.
fn float11(s: &str, ruamel11: bool) -> bool {
    if special_float(s) {
        return true;
    }
    // [-+]?[0-9][0-9_]*\.[0-9_]*(e[-+]?[0-9]+)?   (PyYAML: sign required in the exponent)
    if whole(s, |c| {
        c.sign();
        c.eat_if(dig)
            && {
                c.eat_while(dig_);
                c.eat(b'.')
            }
            && {
                c.eat_while(dig_);
                exponent(c, !ruamel11);
                true
            }
    }) {
        return true;
    }
    if ruamel11
        && whole(s, |c| {
            c.sign();
            c.eat_if(dig) && {
                c.eat_while(dig_);
                exponent(c, false)
            }
        })
    {
        return true;
    }
    // \.[0-9][0-9_]*(e[-+][0-9]+)?    (ruamel: \.[0-9_]+)
    if whole(s, |c| {
        c.eat(b'.')
            && (if ruamel11 {
                c.eat_while(dig_) > 0
            } else {
                c.eat_if(dig) && {
                    c.eat_while(dig_);
                    true
                }
            })
            && {
                exponent(c, true);
                true
            }
    }) {
        return true;
    }
    // [-+]?[0-9][0-9_]*(:[0-5]?[0-9])+\.[0-9_]*
    whole(s, |c| {
        c.sign();
        c.eat_if(dig)
            && {
                c.eat_while(dig_);
                c.sexa_groups()
            }
            && c.eat(b'.')
            && {
                c.eat_while(dig_);
                true
            }
    })
}

/// ruamel's YAML 1.2 float pattern.
fn float12(s: &str) -> bool {
    if special_float(s) {
        return true;
    }
    whole(s, |c| {
        c.sign();
        c.eat_if(dig)
            && {
                c.eat_while(dig_);
                c.eat(b'.')
            }
            && {
                c.eat_while(dig_);
                exponent(c, false);
                true
            }
    }) || whole(s, |c| {
        c.sign();
        c.eat_if(dig) && {
            c.eat_while(dig_);
            exponent(c, false)
        }
    }) || whole(s, |c| {
        c.sign();
        c.eat(b'.') && c.eat_while(dig_) > 0 && {
            exponent(c, true);
            true
        }
    })
}

/// PyYAML's int pattern (YAML 1.1); `ruamel11` allows `[-+]?0?[0-7_]+`.
fn int11(s: &str, ruamel11: bool) -> bool {
    let prefixed = |p: u8, ok: fn(u8) -> bool| {
        whole(s, |c| {
            c.sign();
            c.eat(b'0') && c.eat(p) && c.eat_while(ok) > 0
        })
    };
    prefixed(b'b', |c| c == b'0' || c == b'1' || c == b'_')
        || whole(s, |c| {
            c.sign();
            (if ruamel11 {
                c.eat(b'0');
                true
            } else {
                c.eat(b'0')
            }) && c.eat_while(|x| (b'0'..=b'7').contains(&x) || x == b'_') > 0
        })
        || whole(s, |c| {
            c.sign();
            c.eat(b'0')
                || (c.eat_if(|x| (b'1'..=b'9').contains(&x)) && {
                    c.eat_while(dig_);
                    true
                })
        })
        || prefixed(b'x', |c| c.is_ascii_hexdigit() || c == b'_')
        || whole(s, |c| {
            c.sign();
            c.eat_if(|x| (b'1'..=b'9').contains(&x)) && {
                c.eat_while(dig_);
                c.sexa_groups()
            }
        })
}

/// ruamel's YAML 1.2 int pattern: `[-+]?0b[0-1_]+ | [-+]?0o?[0-7_]+ |
/// [-+]?[0-9_]+ | [-+]?0x[0-9a-fA-F_]+`.
fn int12(s: &str) -> bool {
    whole(s, |c| {
        c.sign();
        c.eat(b'0') && c.eat(b'b') && c.eat_while(|x| x == b'0' || x == b'1' || x == b'_') > 0
    }) || whole(s, |c| {
        c.sign();
        c.eat(b'0')
            && {
                c.eat(b'o');
                true
            }
            && c.eat_while(|x| (b'0'..=b'7').contains(&x) || x == b'_') > 0
    }) || whole(s, |c| {
        c.sign();
        c.eat_while(dig_) > 0
    }) || whole(s, |c| {
        c.sign();
        c.eat(b'0') && c.eat(b'x') && c.eat_while(|x| x.is_ascii_hexdigit() || x == b'_') > 0
    })
}

/// The timestamp resolver pattern (PyYAML, ruamel, SnakeYAML).
pub(super) fn timestamp_pattern(s: &str) -> bool {
    match civil::parse_stamp(s, false) {
        Some(st) if st.hour.is_none() => st.month.len() == 2 && st.day.len() == 2,
        Some(_) => true,
        None => false,
    }
}

fn is_null(s: &str) -> bool {
    matches!(s, "" | "~" | "null" | "Null" | "NULL")
}

/// Which Python reader, and for ruamel which YAML version is in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Py {
    PyYaml,
    Ruamel12,
    Ruamel11,
}

/// Implicit resolution of a plain scalar (resolver.py, first character
/// selects the candidate resolvers, first pattern that matches wins).
pub(super) fn resolve(py: Py, s: &str) -> Tag {
    let first = s.as_bytes().first().copied();
    let cands: &[Tag] = match first {
        None => &[Tag::Null],
        Some(b'y' | b'Y' | b'o' | b'O') => &[Tag::Bool],
        Some(b'n' | b'N') => &[Tag::Bool, Tag::Null],
        Some(b't' | b'T' | b'f' | b'F') => &[Tag::Bool],
        Some(b'-' | b'+') => &[Tag::Float, Tag::Int],
        Some(b'0'..=b'9') => &[Tag::Float, Tag::Int, Tag::Timestamp],
        Some(b'.') => &[Tag::Float],
        Some(b'<') => &[Tag::Merge],
        Some(b'~') => &[Tag::Null],
        Some(b'=') => &[Tag::Value],
        _ => &[],
    };
    for &t in cands {
        let hit = match t {
            Tag::Bool => match py {
                Py::Ruamel12 => matches!(s, "true" | "True" | "TRUE" | "false" | "False" | "FALSE"),
                Py::Ruamel11 => matches!(
                    s,
                    "y" | "Y"
                        | "yes"
                        | "Yes"
                        | "YES"
                        | "n"
                        | "N"
                        | "no"
                        | "No"
                        | "NO"
                        | "true"
                        | "True"
                        | "TRUE"
                        | "false"
                        | "False"
                        | "FALSE"
                        | "on"
                        | "On"
                        | "ON"
                        | "off"
                        | "Off"
                        | "OFF"
                ),
                Py::PyYaml => matches!(
                    s,
                    "yes"
                        | "Yes"
                        | "YES"
                        | "no"
                        | "No"
                        | "NO"
                        | "true"
                        | "True"
                        | "TRUE"
                        | "false"
                        | "False"
                        | "FALSE"
                        | "on"
                        | "On"
                        | "ON"
                        | "off"
                        | "Off"
                        | "OFF"
                ),
            },
            Tag::Float => match py {
                Py::Ruamel12 => float12(s),
                Py::Ruamel11 => float11(s, true),
                Py::PyYaml => float11(s, false),
            },
            Tag::Int => match py {
                Py::Ruamel12 => int12(s),
                Py::Ruamel11 => int11(s, true),
                Py::PyYaml => int11(s, false),
            },
            Tag::Merge => s == "<<",
            Tag::Null => is_null(s),
            Tag::Timestamp => timestamp_pattern(s),
            Tag::Value => s == "=",
            Tag::Str => false,
        };
        if hit {
            return t;
        }
    }
    Tag::Str
}

/// Python's `int(s, radix)` on the digits after the prefix: digits with
/// optional single underscores between them (the constructor removed `_`
/// already, so only digits arrive). Empty is a ValueError.
fn py_int(digits: &str, radix: u32) -> Result<String, Refusal> {
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return Err(Refusal::BadValue);
    }
    Ok(num::radix_to_decimal(digits, radix))
}

/// construct_yaml_int.
pub(super) fn construct_int(py: Py, raw: &str) -> Result<Value, Refusal> {
    let v: String = raw.chars().filter(|&c| c != '_').collect();
    if v.is_empty() {
        return Err(Refusal::BadValue);
    }
    let neg = v.starts_with('-');
    let body = v.strip_prefix(['-', '+']).unwrap_or(&v);
    if body.is_empty() {
        return Err(Refusal::BadValue);
    }
    let mag = if body == "0" {
        String::from("0")
    } else if let Some(d) = body.strip_prefix("0b") {
        py_int(d, 2)?
    } else if let Some(d) = body.strip_prefix("0x") {
        py_int(d, 16)?
    } else if py != Py::PyYaml && body.starts_with("0o") {
        py_int(&body[2..], 8)?
    } else if py != Py::Ruamel12 && body.starts_with('0') {
        // int(value, 8) also takes a "0o" prefix
        let d = body.strip_prefix("0o").or_else(|| body.strip_prefix("0O")).unwrap_or(body);
        py_int(d, 8)?
    } else if py != Py::Ruamel12 && body.contains(':') {
        // sum of parts times powers of 60, exact
        let mut total = String::from("0");
        for part in body.split(':') {
            let p = py_int(part, 10)?;
            total = add_dec(&mul_small(&total, 60), &p);
        }
        total
    } else {
        py_int(body, 10)?
    };
    Ok(Value::Int(num::signed(neg, &mag)))
}

fn mul_small(a: &str, m: u32) -> String {
    let mut out: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
    let mut carry = 0u32;
    for c in a.bytes().rev() {
        let v = (c - b'0') as u32 * m + carry;
        out.push(b'0' + (v % 10) as u8);
        carry = v / 10;
    }
    while carry > 0 {
        out.push(b'0' + (carry % 10) as u8);
        carry /= 10;
    }
    out.reverse();
    String::from(num::trim_zeros(core::str::from_utf8(&out).unwrap()))
}

fn add_dec(a: &str, b: &str) -> String {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut out: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
    let (mut i, mut j, mut carry) = (a.len(), b.len(), 0u8);
    while i > 0 || j > 0 || carry > 0 {
        let x = if i > 0 {
            i -= 1;
            a[i] - b'0'
        } else {
            0
        };
        let y = if j > 0 {
            j -= 1;
            b[j] - b'0'
        } else {
            0
        };
        let s = x + y + carry;
        out.push(b'0' + s % 10);
        carry = s / 10;
    }
    out.reverse();
    String::from(num::trim_zeros(core::str::from_utf8(&out).unwrap()))
}

/// Python's `float(s)` for the strings the constructor passes it.
pub(super) fn py_float(s: &str) -> Result<f64, Refusal> {
    let t = s.strip_prefix(['-', '+']).unwrap_or(s);
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("inf") || lower.starts_with("nan") || t.is_empty() || t == "." {
        return Err(Refusal::BadValue);
    }
    // Python accepts "1.", ".5", "1e5", "1.e5", "1_0" is already gone
    let ok = {
        let mut c = Cur::new(t);
        let a = c.eat_while(dig);
        let mut b = 0;
        if c.eat(b'.') {
            b = c.eat_while(dig);
        }
        (a > 0 || b > 0) && {
            exponent(&mut c, false);
            c.end()
        }
    };
    if !ok {
        return Err(Refusal::BadValue);
    }
    s.parse::<f64>().map_err(|_| Refusal::BadValue)
}

/// construct_yaml_float.
pub(super) fn construct_float(py: Py, raw: &str) -> Result<Value, Refusal> {
    let v: String = raw.chars().filter(|&c| c != '_').collect::<String>().to_ascii_lowercase();
    if v.is_empty() {
        return Err(Refusal::BadValue);
    }
    let neg = v.starts_with('-');
    let body = v.strip_prefix(['-', '+']).unwrap_or(&v);
    let sign = if neg { -1.0 } else { 1.0 };
    if body == ".inf" {
        return Ok(Value::Float(sign * f64::INFINITY));
    }
    if body == ".nan" {
        return Ok(Value::Float(f64::NAN));
    }
    if py != Py::Ruamel12 && body.contains(':') {
        let parts: alloc::vec::Vec<&str> = body.split(':').collect();
        let mut value = 0.0f64;
        let mut base = 1.0f64;
        for p in parts.iter().rev() {
            value += py_float(p)? * base;
            base *= 60.0;
        }
        return Ok(Value::Float(sign * value));
    }
    Ok(Value::Float(sign * py_float(body)?))
}

/// construct_yaml_timestamp: a date, or a datetime converted to UTC (a naive
/// one taken as UTC). Python's datetime rejects out-of-range fields.
pub(super) fn construct_timestamp(py: Py, raw: &str) -> Result<Value, Refusal> {
    let st: Stamp = civil::parse_stamp(raw, false).ok_or(Refusal::BadValue)?;
    let year = civil::num(st.year) as i64;
    let month = civil::num(st.month);
    let day = civil::num(st.day);
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || day < 1 || day > civil::days_in_month(year, month) {
        return Err(Refusal::BadValue);
    }
    let Some(hour) = st.hour else {
        return Ok(Value::Date { year, month, day });
    };
    let (hh, mm, ss) = (civil::num(hour), civil::num(st.minute), civil::num(st.second));
    if hh > 23 || mm > 59 || ss > 59 {
        return Err(Refusal::BadValue);
    }
    let mut micros = 0u64;
    if let Some(f) = st.fraction.filter(|f| !f.is_empty()) {
        let mut six: String = f.chars().take(6).collect();
        while six.len() < 6 {
            six.push('0');
        }
        micros = six.parse::<u64>().unwrap_or(0);
        if py != Py::PyYaml && f.len() > 6 && f.as_bytes()[6] > b'4' {
            micros += 1;
            if micros > 999_999 {
                micros = 0;
            }
        }
    }
    let mut offset = 0i64;
    if let Some((sign, h, m)) = st.tz {
        let mins = civil::num(h) as i64 * 60 + m.map_or(0, |m| civil::num(m) as i64);
        if mins >= 24 * 60 {
            return Err(Refusal::BadValue);
        }
        offset = if sign == '-' { -mins * 60 } else { mins * 60 };
    }
    let (days, nanos) = civil::instant(year, month, day, hh, mm, ss, micros * 1000, offset);
    Ok(Value::Time { days, nanos })
}

/// construct_yaml_bool: the lower-cased word.
pub(super) fn construct_bool(raw: &str) -> Result<Value, Refusal> {
    match raw.to_ascii_lowercase().as_str() {
        "yes" | "true" | "on" => Ok(Value::Bool(true)),
        "no" | "false" | "off" => Ok(Value::Bool(false)),
        "y" => Ok(Value::Bool(true)),
        "n" => Ok(Value::Bool(false)),
        _ => Err(Refusal::BadValue),
    }
}

/// construct_yaml_binary: standard base64, whitespace ignored, padding
/// required (binascii.a2b_base64 in non-strict mode).
pub(super) fn construct_binary(raw: &str) -> Result<Value, Refusal> {
    // `value.encode('ascii')` first, then base64.decodebytes.
    if !raw.is_ascii() {
        return Err(Refusal::BadValue);
    }
    super::b64::cpython(raw.as_bytes()).map(Value::Binary).ok_or(Refusal::BadValue)
}

/// The value of a scalar with its resolved tag.
pub(super) fn construct(py: Py, tag: Tag, raw: &str) -> Result<Value, Refusal> {
    match tag {
        Tag::Null => Ok(Value::Null),
        Tag::Bool => construct_bool(raw),
        Tag::Int => construct_int(py, raw),
        Tag::Float => construct_float(py, raw),
        Tag::Timestamp => construct_timestamp(py, raw),
        Tag::Str => Ok(Value::Str(String::from(raw))),
        Tag::Merge | Tag::Value => Err(Refusal::Constructor),
    }
}

/// Python `==` (and hash equality) between two hashable keys: numbers
/// compare by value across bool, int and float; the one NaN object PyYAML
/// hands out equals itself.
pub(super) fn key_eq(a: &Value, b: &Value) -> bool {
    fn numeric(v: &Value) -> Option<Result<String, f64>> {
        match v {
            Value::Bool(b) => Some(Ok(String::from(if *b { "1" } else { "0" }))),
            Value::Int(i) => Some(Ok(i.clone())),
            Value::Float(f) => Some(Err(*f)),
            _ => None,
        }
    }
    match (numeric(a), numeric(b)) {
        (Some(x), Some(y)) => match (x, y) {
            (Ok(i), Ok(j)) => i == j,
            (Err(f), Err(g)) => (f.is_nan() && g.is_nan()) || f == g,
            (Ok(i), Err(f)) | (Err(f), Ok(i)) => {
                f.is_finite()
                    && super::num::is_integral(f)
                    && format!("{f:.0}").trim_start_matches('-') == i.trim_start_matches('-')
                    && ((f < 0.0) == i.starts_with('-') || i == "0")
            }
        },
        (None, None) => a == b,
        _ => false,
    }
}
