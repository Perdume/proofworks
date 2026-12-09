//! The pieces of Go's standard library whose exact behaviour shows in compose-go's
//! output and errors: `strconv` number parsing, `fmt` verbs on dynamic values,
//! `path`/`path/filepath` (Unix), `net.SplitHostPort` / `net.ParseIP`, and the
//! `unicode` lower-casing used for project names.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use crate::goyaml::go_quote;
use crate::value::Value;

// ---------------------------------------------------------------------------------------
// strconv

/// `*strconv.NumError`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumError {
    pub func: &'static str,
    pub input: String,
    /// `true`: "value out of range", `false`: "invalid syntax"
    pub range: bool,
    /// `invalid base N` / `invalid bit size N`, never produced by the callers here
    pub other: Option<String>,
}

impl core::fmt::Display for NumError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let why = match (&self.other, self.range) {
            (Some(o), _) => o.as_str(),
            (None, true) => "value out of range",
            (None, false) => "invalid syntax",
        };
        write!(f, "strconv.{}: parsing {}: {}", self.func, go_quote(&self.input), why)
    }
}

fn syntax(func: &'static str, s: &str) -> NumError {
    NumError { func, input: String::from(s), range: false, other: None }
}

fn range_err(func: &'static str, s: &str) -> NumError {
    NumError { func, input: String::from(s), range: true, other: None }
}

/// strconv `underscoreOK`.
fn underscore_ok(s: &str) -> bool {
    let b = s.as_bytes();
    let mut saw = b'^';
    let mut i = 0;
    let mut s = b;
    if !s.is_empty() && (s[0] == b'-' || s[0] == b'+') {
        s = &s[1..];
    }
    let mut hex = false;
    if s.len() >= 2 && s[0] == b'0' && matches!(s[1] | 0x20, b'b' | b'o' | b'x') {
        i = 2;
        saw = b'0';
        hex = (s[1] | 0x20) == b'x';
    }
    while i < s.len() {
        let c = s[i];
        if c.is_ascii_digit() || (hex && (b'a'..=b'f').contains(&(c | 0x20))) {
            saw = b'0';
        } else if c == b'_' {
            if saw != b'0' {
                return false;
            }
            saw = b'_';
        } else {
            if saw == b'_' {
                return false;
            }
            saw = b'!';
        }
        i += 1;
    }
    saw != b'_'
}

/// `strconv.ParseUint(s, base, bits)` for `base` 0 (prefixes, underscores) or 2..=36.
pub fn parse_uint(s: &str, base: u32, bits: u32) -> Result<u64, NumError> {
    parse_uint_fn("ParseUint", s, base, bits)
}

fn parse_uint_fn(func: &'static str, s0: &str, base: u32, bits: u32) -> Result<u64, NumError> {
    if s0.is_empty() {
        return Err(syntax(func, s0));
    }
    let base0 = base == 0;
    let mut s = s0;
    let mut base = base;
    if base == 0 {
        base = 10;
        let b = s.as_bytes();
        if b[0] == b'0' {
            if b.len() >= 3 && matches!(b[1] | 0x20, b'b' | b'o' | b'x') {
                base = match b[1] | 0x20 {
                    b'b' => 2,
                    b'o' => 8,
                    _ => 16,
                };
                s = &s[2..];
            } else {
                base = 8;
                s = &s[1..];
            }
        }
    }
    let max_val: u64 = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
    let mut underscores = false;
    let mut n: u64 = 0;
    let mut overflow = false;
    for c in s.bytes() {
        let d = match c {
            b'_' if base0 => {
                underscores = true;
                continue;
            }
            b'0'..=b'9' => (c - b'0') as u32,
            b'a'..=b'z' => (c - b'a') as u32 + 10,
            b'A'..=b'Z' => (c - b'A') as u32 + 10,
            _ => return Err(syntax(func, s0)),
        };
        if d >= base {
            return Err(syntax(func, s0));
        }
        if overflow {
            continue;
        }
        match n.checked_mul(base as u64).and_then(|m| m.checked_add(d as u64)) {
            Some(v) if v <= max_val => n = v,
            _ => overflow = true,
        }
    }
    if underscores && !underscore_ok(s0) {
        return Err(syntax(func, s0));
    }
    if overflow {
        return Err(range_err(func, s0));
    }
    Ok(n)
}

/// `strconv.ParseInt(s, base, bits)`.
pub fn parse_int(s: &str, base: u32, bits: u32) -> Result<i64, NumError> {
    parse_int_fn("ParseInt", s, base, bits)
}

fn parse_int_fn(func: &'static str, s0: &str, base: u32, bits: u32) -> Result<i64, NumError> {
    if s0.is_empty() {
        return Err(syntax(func, s0));
    }
    let (neg, body) = match s0.as_bytes()[0] {
        b'+' => (false, &s0[1..]),
        b'-' => (true, &s0[1..]),
        _ => (false, s0),
    };
    let un = match parse_uint_fn(func, body, base, bits) {
        Ok(v) => v,
        Err(e) if e.range => {
            return Err(range_err(func, s0));
        }
        Err(_) => return Err(syntax(func, s0)),
    };
    let cutoff: u64 = 1u64 << (bits - 1);
    if !neg && un >= cutoff {
        return Err(range_err(func, s0));
    }
    if neg && un > cutoff {
        return Err(range_err(func, s0));
    }
    Ok(if neg { (un as i128).wrapping_neg() as i64 } else { un as i64 })
}

/// `strconv.Atoi(s)` (64-bit `int`).
pub fn atoi(s: &str) -> Result<i64, NumError> {
    parse_int_fn("Atoi", s, 10, 64)
}

/// `strconv.ParseFloat(s, bits)`; `bits` 32 rounds to `f32` (returned widened).
pub fn parse_float(s: &str, bits: u32) -> Result<f64, NumError> {
    let func = "ParseFloat";
    if let Some(f) = special_float(s) {
        return Ok(f);
    }
    let (neg, body) = match s.as_bytes().first() {
        Some(b'+') => (false, &s[1..]),
        Some(b'-') => (true, &s[1..]),
        _ => (false, s),
    };
    let v = if body.len() > 2 && body.as_bytes()[0] == b'0' && (body.as_bytes()[1] | 0x20) == b'x' {
        let Some(v) = parse_hex_float(&body[2..], s) else { return Err(syntax(func, s)) };
        v
    } else {
        // decimal: digits [. digits] [e [+-] digits], at least one digit, underscores per underscoreOK
        let b = body.as_bytes();
        let mut i = 0;
        let mut digits = 0;
        let mut clean = String::with_capacity(body.len());
        let mut underscores = false;
        let mut saw_dot = false;
        while i < b.len() {
            let c = b[i];
            if c == b'_' {
                underscores = true;
            } else if c == b'.' && !saw_dot {
                saw_dot = true;
                clean.push('.');
            } else if c.is_ascii_digit() {
                digits += 1;
                clean.push(c as char);
            } else {
                break;
            }
            i += 1;
        }
        if digits == 0 {
            return Err(syntax(func, s));
        }
        if i < b.len() && (b[i] | 0x20) == b'e' {
            clean.push('e');
            i += 1;
            if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
                clean.push(b[i] as char);
                i += 1;
            }
            let st = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_') {
                if b[i] == b'_' {
                    underscores = true;
                } else {
                    clean.push(b[i] as char);
                }
                i += 1;
            }
            if i == st {
                return Err(syntax(func, s));
            }
        }
        if i != b.len() {
            return Err(syntax(func, s));
        }
        if underscores && !underscore_ok(s) {
            return Err(syntax(func, s));
        }
        if bits == 32 {
            match clean.parse::<f32>() {
                Ok(f) => f as f64,
                Err(_) => return Err(syntax(func, s)),
            }
        } else {
            match clean.parse::<f64>() {
                Ok(f) => f,
                Err(_) => return Err(syntax(func, s)),
            }
        }
    };
    let v = if bits == 32 { (v as f32) as f64 } else { v };
    if v.is_infinite() {
        return Err(range_err(func, s));
    }
    Ok(if neg { -v } else { v })
}

fn special_float(s: &str) -> Option<f64> {
    let (sign, body) = match s.as_bytes().first() {
        Some(b'+') => (1.0, &s[1..]),
        Some(b'-') => (-1.0, &s[1..]),
        _ => (1.0, s),
    };
    let l = body.to_ascii_lowercase();
    if l == "inf" || l == "infinity" {
        return Some(sign * f64::INFINITY);
    }
    if l == "nan" && body.len() == s.len() {
        return Some(f64::NAN);
    }
    None
}

/// Hex mantissa (after `0x`) with its mandatory `p` exponent.
fn parse_hex_float(body: &str, whole: &str) -> Option<f64> {
    let b = body.as_bytes();
    let mut i = 0;
    let mut mant: f64 = 0.0;
    let mut digits = 0;
    let mut frac_digits = 0i32;
    let mut saw_dot = false;
    let mut underscores = false;
    while i < b.len() {
        let c = b[i];
        if c == b'_' {
            underscores = true;
        } else if c == b'.' && !saw_dot {
            saw_dot = true;
        } else if let Some(d) = (c as char).to_digit(16) {
            mant = mant * 16.0 + d as f64;
            digits += 1;
            if saw_dot {
                frac_digits += 1;
            }
        } else {
            break;
        }
        i += 1;
    }
    if digits == 0 || i >= b.len() || (b[i] | 0x20) != b'p' {
        return None;
    }
    i += 1;
    let mut eneg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        eneg = b[i] == b'-';
        i += 1;
    }
    let st = i;
    let mut e: i32 = 0;
    while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_') {
        if b[i] == b'_' {
            underscores = true;
        } else {
            e = e.saturating_mul(10).saturating_add((b[i] - b'0') as i32);
        }
        i += 1;
    }
    if i == st || i != b.len() {
        return None;
    }
    if underscores && !underscore_ok(whole) {
        return None;
    }
    let e = if eneg { -e } else { e } - 4 * frac_digits;
    Some(mant * pow2(e))
}

fn pow2(e: i32) -> f64 {
    let mut r = 1.0f64;
    if e >= 0 {
        for _ in 0..e.min(2000) {
            r *= 2.0;
        }
    } else {
        for _ in 0..(-e).min(2000) {
            r /= 2.0;
        }
    }
    r
}

/// `strconv.ParseBool`.
pub fn parse_bool(s: &str) -> Result<bool, NumError> {
    match s {
        "1" | "t" | "T" | "true" | "TRUE" | "True" => Ok(true),
        "0" | "f" | "F" | "false" | "FALSE" | "False" => Ok(false),
        _ => Err(syntax("ParseBool", s)),
    }
}

// ---------------------------------------------------------------------------------------
// fmt

/// Go `strings.ToLower`: simple (one rune to one rune) case mapping.
pub fn to_lower(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    s.chars()
        .map(|c| {
            if c == '\u{130}' {
                return 'i';
            }
            let mut l = c.to_lowercase();
            match (l.next(), l.next()) {
                (Some(x), None) => x,
                _ => c,
            }
        })
        .collect()
}

/// Go `fmt.Sprintf("%s", v)` / `"%d"` / `"%v"` on a dynamic value.
pub fn fmt_verb(v: &Value, verb: char) -> String {
    let mut out = String::new();
    write_verb(&mut out, v, verb, true);
    out
}

fn write_verb(out: &mut String, v: &Value, verb: char, top: bool) {
    let bad = |out: &mut String, v: &Value| {
        out.push_str("%!");
        out.push(verb);
        out.push('(');
        out.push_str(v.go_type());
        out.push('=');
        out.push_str(&v.go_sprint());
        out.push(')');
    };
    match (v, verb) {
        (_, 'v') => out.push_str(&v.go_sprint()),
        (Value::Null, _) => {
            if top {
                out.push_str("%!");
                out.push(verb);
                out.push_str("(<nil>)");
            } else {
                out.push_str("<nil>");
            }
        }
        (Value::Str(s), 's') => out.push_str(s),
        (Value::Time { go, .. }, 's') => out.push_str(go),
        (Value::Int(_) | Value::Int64(_) | Value::Uint(_) | Value::U32(_), 'd') => out.push_str(&v.go_sprint()),
        (Value::Seq(items), _) => {
            out.push('[');
            for (i, e) in items.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                write_verb(out, e, verb, false);
            }
            out.push(']');
        }
        (Value::Map(m), _) => {
            out.push_str("map[");
            for (i, (k, e)) in m.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                write_verb(out, &Value::Str(k.clone()), verb, false);
                out.push(':');
                write_verb(out, e, verb, false);
            }
            out.push(']');
        }
        _ => bad(out, v),
    }
}

/// Go `%#v` of a scalar map key (the keys go-yaml can decode).
pub fn fmt_sharp_v(v: &Value) -> String {
    match v {
        Value::Str(s) => go_quote(s),
        Value::Uint(u) => format!("0x{u:x}"),
        Value::U32(u) => format!("0x{u:x}"),
        Value::Null => String::from("<nil>"),
        Value::Time { go, .. } => go.clone(),
        _ => v.go_sprint(),
    }
}

// ---------------------------------------------------------------------------------------
// unicode

/// Go `strings.ToLower` restricted to what matters for project names: ASCII, plus the two
/// non-ASCII letters whose Go lower case is ASCII (U+0130 → `i`, U+212A KELVIN → `k`).
/// Every other character is lowered with Rust's mapping; only `[a-z0-9_-]` is kept by the
/// caller, so a non-ASCII result never survives.
pub fn go_lower(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\u{130}' => o.push('i'),
            '\u{212A}' => o.push('k'),
            c if c.is_ascii() => o.push(c.to_ascii_lowercase()),
            // keep non-ASCII as is: it can only lower to non-ASCII (filtered out later)
            c => o.push(c),
        }
    }
    o
}

// ---------------------------------------------------------------------------------------
// path (Unix)

/// Go `path.Clean`.
pub fn clean(p: &str) -> String {
    if p.is_empty() {
        return String::from(".");
    }
    let rooted = p.starts_with('/');
    let b = p.as_bytes();
    let n = b.len();
    let mut out: Vec<u8> = Vec::with_capacity(n);
    let (mut r, mut dotdot) = (0usize, 0usize);
    if rooted {
        out.push(b'/');
        r = 1;
        dotdot = 1;
    }
    while r < n {
        if b[r] == b'/' {
            r += 1;
        } else if b[r] == b'.' && (r + 1 == n || b[r + 1] == b'/') {
            r += 1;
        } else if b[r] == b'.' && b[r + 1] == b'.' && (r + 2 == n || b[r + 2] == b'/') {
            r += 2;
            if out.len() > dotdot {
                let mut w = out.len() - 1;
                while w > dotdot && out[w] != b'/' {
                    w -= 1;
                }
                out.truncate(w);
            } else if !rooted {
                if !out.is_empty() {
                    out.push(b'/');
                }
                out.extend_from_slice(b"..");
                dotdot = out.len();
            }
        } else {
            if (rooted && out.len() != 1) || (!rooted && !out.is_empty()) {
                out.push(b'/');
            }
            while r < n && b[r] != b'/' {
                out.push(b[r]);
                r += 1;
            }
        }
    }
    if out.is_empty() {
        return String::from(".");
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Go `filepath.Join` (Unix): the non-empty elements joined with `/`, then cleaned.
pub fn join(parts: &[&str]) -> String {
    let mut s = String::new();
    for p in parts {
        if p.is_empty() {
            continue;
        }
        if !s.is_empty() {
            s.push('/');
        }
        s.push_str(p);
    }
    if s.is_empty() {
        return String::new();
    }
    clean(&s)
}

pub fn is_abs(p: &str) -> bool {
    p.starts_with('/')
}

/// Go `filepath.Dir`.
pub fn dir(p: &str) -> String {
    let i = p.rfind('/').map(|i| i + 1).unwrap_or(0);
    clean(&p[..i])
}

/// Go `filepath.Base`.
pub fn base(p: &str) -> String {
    if p.is_empty() {
        return String::from(".");
    }
    let t = p.trim_end_matches('/');
    if t.is_empty() {
        return String::from("/");
    }
    match t.rfind('/') {
        Some(i) => String::from(&t[i + 1..]),
        None => String::from(t),
    }
}

/// Go `filepath.Abs` with an explicit working directory.
pub fn abs(cwd: &str, p: &str) -> String {
    if is_abs(p) { clean(p) } else { join(&[cwd, p]) }
}

/// Go `filepath.Rel(basepath, targpath)` (Unix); `None` where Go returns an error.
pub fn rel(basepath: &str, targpath: &str) -> Option<String> {
    let base = clean(basepath);
    let targ = clean(targpath);
    if targ == base {
        return Some(String::from("."));
    }
    let base = if base == "." { String::new() } else { base };
    if is_abs(&base) != is_abs(&targ) {
        return None;
    }
    let bl = base.len();
    let tl = targ.len();
    let (bb, tb) = (base.as_bytes(), targ.as_bytes());
    let (mut b0, mut bi, mut t0, mut ti) = (0usize, 0usize, 0usize, 0usize);
    loop {
        while bi < bl && bb[bi] != b'/' {
            bi += 1;
        }
        while ti < tl && tb[ti] != b'/' {
            ti += 1;
        }
        if targ[t0..ti] != base[b0..bi] {
            break;
        }
        if bi < bl {
            bi += 1;
        }
        if ti < tl {
            ti += 1;
        }
        b0 = bi;
        t0 = ti;
    }
    if &base[b0..bi] == ".." {
        return None;
    }
    if b0 != bl {
        let seps = base[b0..].bytes().filter(|c| *c == b'/').count();
        let mut s = String::from("..");
        for _ in 0..seps {
            s.push_str("/..");
        }
        if t0 != tl {
            s.push('/');
            s.push_str(&targ[t0..]);
        }
        return Some(s);
    }
    Some(String::from(&targ[t0..]))
}

/// compose-go `paths.IsWindowsAbs`.
pub fn is_windows_abs(path: &str) -> bool {
    let b = path.as_bytes();
    let l = volume_name_len(b);
    if l == 0 {
        return false;
    }
    if is_sep(b[0]) && is_sep(b[1]) {
        return true;
    }
    let rest = &b[l..];
    !rest.is_empty() && is_sep(rest[0])
}

fn is_sep(c: u8) -> bool {
    c == b'\\' || c == b'/'
}

fn prefix_fold(s: &[u8], prefix: &[u8]) -> bool {
    if s.len() < prefix.len() {
        return false;
    }
    for i in 0..prefix.len() {
        if is_sep(prefix[i]) {
            if !is_sep(s[i]) {
                return false;
            }
        } else if prefix[i].to_ascii_uppercase() != s[i].to_ascii_uppercase() {
            return false;
        }
    }
    !(s.len() > prefix.len() && !is_sep(s[prefix.len()]))
}

fn unc_len(b: &[u8], prefix: usize) -> usize {
    let mut count = 0;
    for (i, c) in b.iter().enumerate().skip(prefix) {
        if is_sep(*c) {
            count += 1;
            if count == 2 {
                return i;
            }
        }
    }
    b.len()
}

fn volume_name_len(b: &[u8]) -> usize {
    if b.len() >= 2 && b[1] == b':' {
        return 2;
    }
    if b.is_empty() || !is_sep(b[0]) {
        return 0;
    }
    if prefix_fold(b, b"\\\\.\\UNC") {
        return unc_len(b, 8);
    }
    if prefix_fold(b, b"\\\\.") || prefix_fold(b, b"\\\\?") || prefix_fold(b, b"\\??") {
        if b.len() == 3 {
            return 3;
        }
        let rest = &b[4..];
        match rest.iter().position(|c| is_sep(*c)) {
            None => return b.len(),
            Some(i) => {
                let after = rest.len() - i - 1;
                return b.len() - after - 1;
            }
        }
    }
    if b.len() >= 2 && is_sep(b[1]) {
        return unc_len(b, 2);
    }
    0
}

// ---------------------------------------------------------------------------------------
// net

/// `net.SplitHostPort`; the error is `*net.AddrError`'s text.
pub fn split_host_port(hp: &str) -> Result<(String, String), String> {
    let err = |why: &str| Err(format!("address {hp}: {why}"));
    let Some(i) = hp.rfind(':') else { return err("missing port in address") };
    let (mut j, mut k) = (0usize, 0usize);
    let host;
    if hp.starts_with('[') {
        let Some(end) = hp.find(']') else { return err("missing ']' in address") };
        if end + 1 == hp.len() {
            return err("missing port in address");
        } else if end + 1 != i {
            if hp.as_bytes()[end + 1] == b':' {
                return err("too many colons in address");
            }
            return err("missing port in address");
        }
        host = &hp[1..end];
        j = 1;
        k = end + 1;
    } else {
        host = &hp[..i];
        if host.contains(':') {
            return err("too many colons in address");
        }
    }
    if hp[j..].contains('[') {
        return err("unexpected '[' in address");
    }
    if hp[k..].contains(']') {
        return err("unexpected ']' in address");
    }
    Ok((String::from(host), String::from(&hp[i + 1..])))
}

/// `net.ParseIP(s) != nil`.
pub fn is_ip(s: &str) -> bool {
    parse_ipv4(s).is_some() || parse_ipv6(s)
}

fn parse_ipv4(s: &str) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let mut parts = s.split('.');
    for o in out.iter_mut() {
        let p = parts.next()?;
        if p.is_empty() || p.len() > 3 || !p.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        if p.len() > 1 && p.starts_with('0') {
            return None;
        }
        let v: u32 = p.parse().ok()?;
        if v > 255 {
            return None;
        }
        *o = v as u8;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(out)
}

/// Go `netip`-style IPv6 parse as used by `net.ParseIP` (no zone).
fn parse_ipv6(s: &str) -> bool {
    if s.contains('%') {
        return false;
    }
    let b = s.as_bytes();
    let mut i = 0;
    let mut groups = 0;
    let mut ellipsis = false;
    if b.len() >= 2 && b[0] == b':' && b[1] == b':' {
        ellipsis = true;
        i = 2;
        if i == b.len() {
            return true;
        }
    }
    while i < b.len() {
        // hex group or trailing IPv4
        let st = i;
        while i < b.len() && b[i].is_ascii_hexdigit() {
            i += 1;
        }
        let n = i - st;
        if n == 0 || n > 4 {
            // maybe IPv4 tail
            if n == 0 {
                return false;
            }
        }
        if i < b.len() && b[i] == b'.' {
            // IPv4 tail
            if (ellipsis && groups > 4) || (!ellipsis && groups != 6) {
                return false;
            }
            if parse_ipv4(&s[st..]).is_none() {
                return false;
            }
            groups += 2;
            break;
        }
        if n > 4 {
            return false;
        }
        groups += 1;
        if i == b.len() {
            break;
        }
        if b[i] != b':' {
            return false;
        }
        i += 1;
        if i < b.len() && b[i] == b':' {
            if ellipsis {
                return false;
            }
            ellipsis = true;
            i += 1;
            if i == b.len() {
                break;
            }
        } else if i == b.len() {
            return false;
        }
        if groups > 8 {
            return false;
        }
    }
    if ellipsis { groups < 8 } else { groups == 8 }
}

/// `strconv.Itoa`-style decimal text of a value that compose-go formats with `%d`.
pub fn itoa(i: i64) -> String {
    i.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(atoi("12"), Ok(12));
        assert_eq!(atoi("1_0").unwrap_err().to_string(), "strconv.Atoi: parsing \"1_0\": invalid syntax");
        assert!(atoi("99999999999999999999").unwrap_err().range);
        assert_eq!(parse_uint("0x1_0", 0, 32), Ok(16));
        assert_eq!(parse_uint("077", 0, 32), Ok(63));
        assert_eq!(parse_float("1_000.5", 64), Ok(1000.5));
        assert_eq!(parse_float("0x1p-2", 64), Ok(0.25));
        assert!(parse_float("1e400", 64).unwrap_err().range);
        assert!(parse_float("3.4e39", 32).unwrap_err().range);
        assert_eq!(parse_int("-9223372036854775808", 10, 64), Ok(i64::MIN));
    }

    #[test]
    fn paths() {
        assert_eq!(clean("a/../../b/./c/"), "../b/c");
        assert_eq!(clean("/../a"), "/a");
        assert_eq!(join(&["/p", "./x/../y"]), "/p/y");
        assert_eq!(rel("/a/b", "/a/c/d").as_deref(), Some("../c/d"));
        assert_eq!(rel("/a", "/a/b").as_deref(), Some("b"));
        assert_eq!(dir("/a/b"), "/a");
        assert_eq!(base("/a/b/"), "b");
        assert!(is_windows_abs("C:\\x"));
        assert!(!is_windows_abs("C:x"));
    }

    #[test]
    fn net() {
        assert!(is_ip("127.0.0.1"));
        assert!(!is_ip("127.0.0.01"));
        assert!(is_ip("::1"));
        assert!(is_ip("::ffff:1.2.3.4"));
        assert!(!is_ip("1::2::3"));
        assert_eq!(split_host_port("[::1]:").unwrap().0, "::1");
        assert_eq!(split_host_port("::1:").unwrap_err(), "address ::1:: too many colons in address");
    }

    #[test]
    fn verbs() {
        assert_eq!(fmt_verb(&Value::Int(1), 's'), "%!s(int=1)");
        assert_eq!(fmt_verb(&Value::Null, 's'), "%!s(<nil>)");
        assert_eq!(fmt_verb(&Value::str("a"), 'd'), "%!d(string=a)");
    }
}
