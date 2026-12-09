//! Ruby Psych 5.1.2 (Ruby 3.3), `YAML.load`: ScalarScanner#tokenize
//! (psych/scalar_scanner.rb) and ToRuby#deserialize
//! (psych/visitors/to_ruby.rb) under the restricted class loader that
//! `YAML.load` uses since Psych 4 (Symbol permitted; Date and Time refused).

use alloc::string::String;
use alloc::vec::Vec;

use super::pat::{Cur, dig};
use super::{Refusal, Value, num};

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}')
}

/// `[[:alpha:]_\s!@#$%\^&*(){}<>|/\\~;=]`
fn word_class(c: char) -> bool {
    c.is_alphabetic() || c == '_' || is_space(c) || "!@#$%^&*(){}<>|/\\~;=".contains(c)
}

/// `^[^\d.:-]?[[:alpha:]_\s!@#$%\^&*(){}<>|/\\~;=]+`
fn wordish(s: &str) -> bool {
    let mut it = s.chars();
    let Some(a) = it.next() else { return false };
    if word_class(a) {
        return true;
    }
    if a.is_ascii_digit() || matches!(a, '.' | ':' | '-') {
        return false;
    }
    it.next().is_some_and(word_class)
}

fn ascii_digits(c: &mut Cur, min: usize, max: usize) -> bool {
    let start = c.i;
    while c.i - start < max && c.peek().is_some_and(|b| b.is_ascii_digit()) {
        c.i += 1;
    }
    if c.i - start < min {
        c.i = start;
        return false;
    }
    true
}

fn ruby_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// The TIME pattern:
/// `^-?\d{4}-\d{1,2}-\d{1,2}(?:[Tt]|\s+)\d{1,2}:\d\d:\d\d(?:\.\d*)?(?:\s*(?:Z|[-+]\d{1,2}:?(?:\d\d)?))?$`
pub(super) fn time_pattern(s: &str) -> bool {
    let mut c = Cur::new(s);
    c.eat(b'-');
    if !(ascii_digits(&mut c, 4, 4) && c.eat(b'-') && ascii_digits(&mut c, 1, 2) && c.eat(b'-') && ascii_digits(&mut c, 1, 2)) {
        return false;
    }
    if !(c.eat(b'T') || c.eat(b't') || c.eat_while(ruby_space) > 0) {
        return false;
    }
    if !(ascii_digits(&mut c, 1, 2) && c.eat(b':') && ascii_digits(&mut c, 2, 2) && c.eat(b':') && ascii_digits(&mut c, 2, 2)) {
        return false;
    }
    if c.eat(b'.') {
        c.eat_while(dig);
    }
    if c.end() {
        return true;
    }
    c.eat_while(ruby_space);
    if c.eat(b'Z') {
        return c.end();
    }
    if !(c.eat(b'-') || c.eat(b'+')) {
        return false;
    }
    // \d{1,2}:?(?:\d\d)?  with backtracking over the hour width
    let rest = &s[c.i..];
    let tz_ok = |h: usize| -> bool {
        let b = rest.as_bytes();
        if b.len() < h || !b[..h].iter().all(u8::is_ascii_digit) {
            return false;
        }
        let mut r = &b[h..];
        if r.first() == Some(&b':') {
            r = &r[1..];
        }
        r.is_empty() || (r.len() == 2 && r.iter().all(u8::is_ascii_digit))
    };
    tz_ok(1) || tz_ok(2)
}

/// `^\d{4}-(?:1[012]|0\d|\d)-(?:[12]\d|3[01]|0\d|\d)$`
fn date_pattern(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 8 || !b[..4].iter().all(u8::is_ascii_digit) || b[4] != b'-' {
        return false;
    }
    let rest = &s[5..];
    let Some((m, d)) = rest.split_once('-') else { return false };
    let month_ok = match m.as_bytes() {
        [a] => a.is_ascii_digit(),
        [b'1', b'0' | b'1' | b'2'] | [b'0', b'0'..=b'9'] => true,
        _ => false,
    };
    let day_ok = match d.as_bytes() {
        [a] => a.is_ascii_digit(),
        [b'1' | b'2', b'0'..=b'9'] | [b'3', b'0' | b'1'] | [b'0', b'0'..=b'9'] => true,
        _ => false,
    };
    month_ok && day_ok
}

/// `^[-+]?[0-9][0-9_]*(:[0-5]?[0-9]){1,2}` then the end (`float`: then
/// `\.[0-9_]*` and the end).
fn sexagesimal(s: &str, float: bool) -> bool {
    let mut c = Cur::new(s);
    c.sign();
    if !c.eat_if(dig) {
        return false;
    }
    c.eat_while(|x| x.is_ascii_digit() || x == b'_');
    let mut groups = 0;
    while groups < 2 && c.peek() == Some(b':') {
        let save = c.i;
        c.i += 1;
        let two = c.b.get(c.i).is_some_and(|x| (b'0'..=b'5').contains(x)) && c.b.get(c.i + 1).is_some_and(u8::is_ascii_digit);
        if two {
            c.i += 2;
        } else if !c.eat_if(dig) {
            c.i = save;
            break;
        }
        groups += 1;
    }
    if groups == 0 {
        return false;
    }
    if float {
        if !c.eat(b'.') {
            return false;
        }
        c.eat_while(|x| x.is_ascii_digit() || x == b'_');
    }
    c.end()
}

/// FLOAT = `^(?:[-+]?([0-9][0-9_,]*)?\.[0-9]*([eE][-+][0-9]+)?)$`
fn float_pattern(s: &str) -> bool {
    let mut c = Cur::new(s);
    c.sign();
    if c.eat_if(dig) {
        c.eat_while(|x| x.is_ascii_digit() || x == b'_' || x == b',');
    }
    if !c.eat(b'.') {
        return false;
    }
    c.eat_while(dig);
    let save = c.i;
    if (c.eat(b'e') || c.eat(b'E')) && (c.eat(b'-') || c.eat(b'+')) && c.eat_while(dig) > 0 {
    } else {
        c.i = save;
    }
    c.end()
}

/// INTEGER_LEGACY (strict_integer: false).
fn integer_pattern(s: &str) -> bool {
    let body = s.strip_prefix(['-', '+']).unwrap_or(s);
    let b = body.as_bytes();
    if let Some(r) = body.strip_prefix("0b") {
        return !r.is_empty() && r.bytes().all(|x| matches!(x, b'0' | b'1' | b'_' | b','));
    }
    if let Some(r) = body.strip_prefix("0x") {
        return !r.is_empty() && r.bytes().all(|x| x.is_ascii_hexdigit() || x == b'_' || x == b',');
    }
    if b.first() == Some(&b'0') && b.len() > 1 && b[1..].iter().all(|x| matches!(x, b'0'..=b'7' | b'_' | b',')) {
        return true;
    }
    if body == "0" {
        return true;
    }
    // [1-9](?:[0-9]|,[0-9]|_[0-9])*
    if !b.first().is_some_and(|x| (b'1'..=b'9').contains(x)) {
        return false;
    }
    let mut i = 1;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            i += 1;
        } else if (b[i] == b',' || b[i] == b'_') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
            i += 2;
        } else {
            return false;
        }
    }
    true
}

/// Ruby `Integer(string)` for what the INTEGER pattern lets through (after
/// `,` and `_` are deleted): a sign, then `0b`, `0x`, a leading `0`
/// (octal) or decimal digits.
fn ruby_integer(s: &str) -> Result<Value, Refusal> {
    let (neg, body) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let (digits, radix) = if let Some(d) = body.strip_prefix("0b") {
        (d, 2)
    } else if let Some(d) = body.strip_prefix("0x") {
        (d, 16)
    } else if body.len() > 1 && body.starts_with('0') {
        (&body[1..], 8)
    } else {
        (body, 10)
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return Err(Refusal::BadValue);
    }
    Ok(Value::Int(num::signed(neg, &num::radix_to_decimal(digits, radix))))
}

/// The digits Ruby's `String#to_i` / `to_f` read: an optional sign, digits
/// with single `_` between them, (for `to_f`) a `.` followed by such digits
/// and an exponent. Returns the cleaned prefix.
fn ruby_numeric_prefix(s: &str, float: bool) -> String {
    let b = s.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        out.push(b[i] as char);
        i += 1;
    }
    let digits = |i: &mut usize, out: &mut String| {
        let start = *i;
        while *i < b.len() {
            if b[*i].is_ascii_digit() {
                out.push(b[*i] as char);
                *i += 1;
            } else if b[*i] == b'_' && *i > start && b.get(*i + 1).is_some_and(u8::is_ascii_digit) {
                *i += 1;
            } else {
                break;
            }
        }
        *i > start
    };
    let had = digits(&mut i, &mut out);
    if !had {
        out.push('0');
        return out;
    }
    if float {
        if i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit() {
            out.push('.');
            i += 1;
            digits(&mut i, &mut out);
        }
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            let mut j = i + 1;
            let mut e = String::from("e");
            if j < b.len() && (b[j] == b'-' || b[j] == b'+') {
                e.push(b[j] as char);
                j += 1;
            }
            if j < b.len() && b[j].is_ascii_digit() {
                let mut k = j;
                while k < b.len() && b[k].is_ascii_digit() {
                    e.push(b[k] as char);
                    k += 1;
                }
                out.push_str(&e);
            }
        }
    }
    out
}

fn to_i(s: &str) -> String {
    let p = ruby_numeric_prefix(s, false);
    let (neg, mag) = match p.strip_prefix('-') {
        Some(m) => (true, m),
        None => (false, p.trim_start_matches('+')),
    };
    num::signed(neg, mag)
}

fn to_f(s: &str) -> f64 {
    ruby_numeric_prefix(s, true).parse::<f64>().unwrap_or(0.0)
}

/// `Float(string)` for what the FLOAT pattern lets through.
fn ruby_float(s: &str) -> Result<f64, Refusal> {
    let cleaned: String = s.chars().filter(|&c| c != ',' && c != '_').collect();
    // gsub(/\.([Ee]|$)/, '\1')
    let mut t = String::new();
    let cb: Vec<char> = cleaned.chars().collect();
    for (i, &ch) in cb.iter().enumerate() {
        if ch == '.' && (i + 1 == cb.len() || cb[i + 1] == 'e' || cb[i + 1] == 'E') {
            continue;
        }
        t.push(ch);
    }
    let body = t.strip_prefix(['-', '+']).unwrap_or(&t);
    let mantissa_digits = body.split(['e', 'E']).next().unwrap_or("").bytes().any(|b| b.is_ascii_digit());
    if !mantissa_digits {
        return Err(Refusal::BadValue);
    }
    t.parse::<f64>().map_err(|_| Refusal::BadValue)
}

/// ScalarScanner#tokenize.
pub(super) fn tokenize(s: &str) -> Result<Value, Refusal> {
    if s.is_empty() {
        return Ok(Value::Null);
    }
    if wordish(s) || s.contains('\n') {
        if s.chars().count() > 5 {
            return Ok(Value::Str(String::from(s)));
        }
        let first = s.chars().next().unwrap_or(' ').to_ascii_lowercase();
        if !"ytonf~".contains(first) {
            return Ok(Value::Str(String::from(s)));
        }
        let lower = s.to_ascii_lowercase();
        return Ok(match lower.as_str() {
            "~" | "null" => Value::Null,
            "yes" | "true" | "on" => Value::Bool(true),
            "no" | "false" | "off" => Value::Bool(false),
            _ => Value::Str(String::from(s)),
        });
    }
    if time_pattern(s) || date_pattern(s) {
        // class_loader.load 'Time' / class_loader.date under YAML.load
        return Err(Refusal::DisallowedClass);
    }
    let lower = s.to_ascii_lowercase();
    if lower == ".inf" || lower == "+.inf" {
        return Ok(Value::Float(f64::INFINITY));
    }
    if lower == "-.inf" {
        return Ok(Value::Float(f64::NEG_INFINITY));
    }
    if lower == ".nan" {
        return Ok(Value::Float(f64::NAN));
    }
    if s.starts_with(':') && s.chars().count() > 1 {
        let rest = &s[1..];
        if let Some(q) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') {
            if let Some(end) = rest[1..].rfind(q) {
                let inner = &rest[1..1 + end];
                return Ok(Value::Symbol(String::from(inner.strip_prefix(':').unwrap_or(inner))));
            }
        }
        return Ok(Value::Symbol(String::from(rest)));
    }
    if sexagesimal(s, false) {
        // i += n.to_i * 60 ** (e - 2).abs
        let mut total: i128 = 0;
        let mut exact = true;
        for (e, part) in s.split(':').enumerate() {
            let p = to_i(part);
            let Ok(v) = p.parse::<i128>() else {
                exact = false;
                break;
            };
            let w = 60i128.pow((e as i32 - 2).unsigned_abs());
            total += v * w;
        }
        if exact {
            return Ok(Value::Int(alloc::format!("{total}")));
        }
        return Ok(Value::Str(String::from(s)));
    }
    if sexagesimal(s, true) {
        let mut total = 0.0f64;
        for (e, part) in s.split(':').enumerate() {
            let w = (0..(e as i32 - 2).abs()).fold(1.0f64, |w, _| w * 60.0);
            total += to_f(part) * w;
        }
        return Ok(Value::Float(total));
    }
    if float_pattern(s) {
        if matches!(s, "." | "-." | "+.") {
            return Ok(Value::Str(String::from(s)));
        }
        return ruby_float(s).map(Value::Float);
    }
    if integer_pattern(s) {
        let cleaned: String = s.chars().filter(|&c| c != ',' && c != '_').collect();
        return ruby_integer(&cleaned);
    }
    Ok(Value::Str(String::from(s)))
}

/// Ruby `Float(x)` of a tokenized value (`!!float`).
fn to_float(v: Value) -> Result<Value, Refusal> {
    match v {
        Value::Float(f) => Ok(Value::Float(f)),
        Value::Int(i) => Ok(Value::Float(num::decimal_to_f64(&i))),
        Value::Str(s) => {
            // Float(string): digits with single underscores, optional
            // fraction and exponent, blanks around
            let t = s.trim_matches(is_space);
            let cleaned: String = {
                let b: Vec<char> = t.chars().collect();
                let mut out = String::new();
                for (i, &c) in b.iter().enumerate() {
                    if c == '_' {
                        let ok = i > 0 && b[i - 1].is_ascii_digit() && b.get(i + 1).is_some_and(|x| x.is_ascii_digit());
                        if !ok {
                            return Err(Refusal::BadValue);
                        }
                        continue;
                    }
                    out.push(c);
                }
                out
            };
            match super::java::parse_double(&cleaned) {
                Some(f) if !cleaned.ends_with(['f', 'F', 'd', 'D']) && !cleaned.ends_with('.') && !cleaned.contains("Infinity") && !cleaned.contains("NaN") => {
                    Ok(Value::Float(f))
                }
                _ => Err(Refusal::BadValue),
            }
        }
        _ => Err(Refusal::BadValue),
    }
}

/// ToRuby#deserialize: `quoted` is libyaml's quoted_implicit (a quoted or
/// block scalar without a tag).
pub(super) fn deserialize(tag: Option<&str>, value: &str, quoted: bool) -> Result<Value, Refusal> {
    if quoted {
        return Ok(Value::Str(String::from(value)));
    }
    let Some(tag) = tag else {
        return tokenize(value);
    };
    match tag {
        "!binary" | "tag:yaml.org,2002:binary" => {
            let bytes = super::b64::ruby(value.as_bytes());
            Ok(match String::from_utf8(bytes) {
                Ok(s) => Value::Str(s),
                Err(e) => Value::Binary(e.into_bytes()),
            })
        }
        "tag:yaml.org,2002:str" | "!str" | "!ruby/string" => Ok(Value::Str(String::from(value))),
        "tag:yaml.org,2002:float" | "!float" => to_float(tokenize(value)?),
        t if t.starts_with("!str:") || t.starts_with("!ruby/string:") => Ok(Value::Str(String::from(value))),
        _ => tokenize(value),
    }
}

/// `eql?` between hash keys (Float::NAN is one object, so equal to itself;
/// 0.0 and -0.0 are equal).
pub(super) fn key_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => x == y || (x.is_nan() && y.is_nan()),
        (Value::Seq(x), Value::Seq(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| key_eq(p, q)),
        (Value::Map(x), Value::Map(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.iter().any(|(k2, v2)| key_eq(k, k2) && key_eq(v, v2))),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens() {
        assert_eq!(tokenize("nO"), Ok(Value::Bool(false)));
        assert_eq!(tokenize("y"), Ok(Value::Str(String::from("y"))));
        assert_eq!(tokenize("1:30"), Ok(Value::Int(String::from("5400"))));
        assert_eq!(tokenize("1,000"), Ok(Value::Int(String::from("1000"))));
        assert_eq!(tokenize("010"), Ok(Value::Int(String::from("8"))));
        assert_eq!(tokenize("0b_"), Err(Refusal::BadValue));
        assert_eq!(tokenize(".e+5"), Err(Refusal::BadValue));
        assert_eq!(tokenize(":sym"), Ok(Value::Symbol(String::from("sym"))));
        assert_eq!(tokenize("2001-12-14"), Err(Refusal::DisallowedClass));
        assert_eq!(tokenize("1."), Ok(Value::Float(1.0)));
    }
}
