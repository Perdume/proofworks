//! The line format shared with the Go oracle (`research/k8squantity/oracle`).
//! Used by the differential tests and by `k8sq oracle`.

use crate::{Format, ParseError, Quantity, Repr};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;

/// Escape bytes: 0x20..=0x7e except `\` verbatim, `\` as `\\`, else `\xHH`.
pub fn esc(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len());
    for &c in b {
        match c {
            b'\\' => s.push_str("\\\\"),
            0x20..=0x7e => s.push(c as char),
            _ => s.push_str(&format!("\\x{c:02x}")),
        }
    }
    s
}

/// Inverse of [`esc`].
pub fn unesc(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            if b[i + 1] == b'\\' {
                out.push(b'\\');
                i += 2;
                continue;
            }
            if b[i + 1] == b'x' && i + 3 < b.len() {
                if let Ok(v) = u8::from_str_radix(&s[i + 2..i + 4], 16) {
                    out.push(v);
                    i += 4;
                    continue;
                }
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

fn err_kind(e: ParseError) -> String {
    match e {
        ParseError::FormatWrong => "ERR\tformat".into(),
        ParseError::Numeric => "ERR\tnumeric".into(),
        ParseError::Suffix => "ERR\tsuffix".into(),
        ParseError::Panic(_) => "PANIC".into(),
    }
}

fn s_or_panic(r: Result<String, crate::Fault>) -> String {
    match r {
        Ok(s) => esc(s.as_bytes()),
        Err(_) => "PANIC".into(),
    }
}

/// The oracle's `parse` result columns for one input.
pub fn parse_line(input: &[u8]) -> String {
    let q = match Quantity::parse_bytes(input) {
        Ok(q) => q,
        Err(e) => return err_kind(e),
    };
    let string = q.try_string();
    let canon = q.try_canonical();
    if string.is_err() || canon.is_err() {
        return "PANIC".into();
    }
    let d = q.amount.as_dec();
    let mut unscaled = String::new();
    match d.unscaled.materialize(crate::MAX_DIGITS) {
        Ok(m) => m.write_decimal(&mut unscaled),
        Err(_) => unscaled.push_str("TOO-LARGE"),
    }
    let i64s = match q.as_int64() {
        Some(v) => v.to_string(),
        None => "-".into(),
    };
    format!(
        "OK\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:016x}",
        s_or_panic(string),
        s_or_panic(canon),
        q.format(),
        match q.repr() {
            Repr::Int64 => "I",
            Repr::InfDec => "D",
        },
        unscaled,
        d.scale,
        q.value(),
        q.milli_value(),
        i64s,
        q.as_approximate_f64().to_bits()
    )
}

fn ord_str(o: Ordering) -> &'static str {
    match o {
        Ordering::Less => "-1",
        Ordering::Equal => "0",
        Ordering::Greater => "1",
    }
}

fn result_cols(r: Result<Quantity, crate::Fault>) -> String {
    match r {
        Ok(q) => match q.try_string() {
            Ok(s) => format!("{}\t{}", esc(s.as_bytes()), q.format()),
            Err(_) => "PANIC".into(),
        },
        Err(_) => "PANIC".into(),
    }
}

/// The oracle's `pairs` result columns: Cmp, Add (String, Format), Sub (String, Format).
pub fn pair_line(a: &[u8], b: &[u8]) -> String {
    let (qa, qb) = match (Quantity::parse_bytes(a), Quantity::parse_bytes(b)) {
        (Ok(x), Ok(y)) => (x, y),
        _ => return "SKIP".into(),
    };
    let c = match qa.apimachinery_cmp(&qb) {
        Ok(o) => ord_str(o).into(),
        Err(_) => String::from("PANIC"),
    };
    format!("{}\t{}\t{}", c, result_cols(qa.try_add(&qb)), result_cols(qa.try_sub(&qb)))
}

/// The oracle's `mul` result columns.
pub fn mul_line(a: &[u8], y: &str) -> String {
    let (q, y) = match (Quantity::parse_bytes(a), y.parse::<i64>()) {
        (Ok(q), Ok(y)) => (q, y),
        _ => return "SKIP".into(),
    };
    let (r, exact) = q.mul(y);
    match r.try_string() {
        Ok(s) => format!("{}\t{}\t{}", esc(s.as_bytes()), r.format(), exact),
        Err(_) => "PANIC".into(),
    }
}

/// The oracle's `json` result columns.
pub fn json_line(raw: &[u8]) -> String {
    match Quantity::from_json(raw) {
        Ok(q) => format!("OK\t{}\t{}", esc(q.to_string().as_bytes()), q.format()),
        Err(e) => err_kind(e),
    }
}

/// Run one oracle mode over a whole input (one escaped record per line).
pub fn run(mode: &str, input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 4);
    for line in input.lines() {
        let res = match mode {
            "parse" => parse_line(&unesc(line)),
            "pairs" | "mul" => {
                let mut it = line.splitn(2, '\t');
                let a = unesc(it.next().unwrap_or(""));
                let b = it.next().unwrap_or("");
                if mode == "pairs" { pair_line(&a, &unesc(b)) } else { mul_line(&a, b) }
            }
            "json" => json_line(&unesc(line)),
            _ => "UNKNOWN-MODE".into(),
        };
        out.push_str(line);
        out.push('\t');
        out.push_str(&res);
        out.push('\n');
    }
    out
}

/// Format helper so the CLI can print the Go name of a format.
pub fn format_name(f: Format) -> &'static str {
    f.as_str()
}
