//! The dynamic values compose-go works on (`map[string]any` trees), with Go's type
//! distinctions kept: they decide merge equality (`reflect.DeepEqual`), type switches
//! (`case int:`) and how a value prints (`fmt.Sprint`).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

/// A mapping with string keys (Go `map[string]any`). Go maps have no order; this one keeps
/// keys sorted, which is also the order go-yaml writes them in after its own sort.
pub type Map = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `nil`
    Null,
    Bool(bool),
    /// Go `int` (64-bit): what go-yaml gives a plain integer that fits.
    Int(i64),
    /// Go `int64` (interpolation casts `toInt64`).
    Int64(i64),
    /// Go `uint64`: a plain integer above `i64::MAX`, or a umask cast.
    Uint(u64),
    /// Go `float64`.
    Float(f64),
    /// Go `float32` (the `cpus` cast).
    Float32(f32),
    /// Go `uint32`: a port target or tmpfs mode written by compose-go's own transforms.
    U32(u32),
    /// compose-go `types.OptOut` (a `bool` that defaults to true), written by the volume
    /// short-syntax transform.
    OptOut(bool),
    Str(String),
    /// A `time.Time` that go-yaml builds from a plain timestamp (`2024-01-02`). Kept as the
    /// source text plus its formatting by Go's `time.Time.String()`.
    Time { text: String, go: String },
    Seq(Vec<Value>),
    Map(Map),
}

impl Value {
    pub fn str(s: &str) -> Value {
        Value::Str(String::from(s))
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_map(&self) -> Option<&Map> {
        match self {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_map_mut(&mut self) -> Option<&mut Map> {
        match self {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_seq(&self) -> Option<&Vec<Value>> {
        match self {
            Value::Seq(s) => Some(s),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// Go's `%T` name, for error messages.
    pub fn go_type(&self) -> &'static str {
        match self {
            Value::Null => "<nil>",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Int64(_) => "int64",
            Value::Uint(_) => "uint64",
            Value::Float(_) => "float64",
            Value::Float32(_) => "float32",
            Value::U32(_) => "uint32",
            Value::OptOut(_) => "types.OptOut",
            Value::Str(_) => "string",
            Value::Time { .. } => "time.Time",
            Value::Seq(_) => "[]interface {}",
            Value::Map(_) => "map[string]interface {}",
        }
    }

    /// Go `reflect.DeepEqual` on these values (types must match; NaN is never equal).
    pub fn deep_equal(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::Float32(a), Value::Float32(b)) => a == b,
            (Value::Seq(a), Value::Seq(b)) => a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.deep_equal(y)),
            (Value::Map(a), Value::Map(b)) => {
                a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| v.deep_equal(w)))
            }
            (Value::Time { text: a, .. }, Value::Time { text: b, .. }) => a == b,
            _ => self == other,
        }
    }

    /// Go `fmt.Sprint(v)` / `%v`.
    pub fn go_sprint(&self) -> String {
        let mut s = String::new();
        self.write_v(&mut s, true);
        s
    }

    fn write_v(&self, out: &mut String, top: bool) {
        match self {
            Value::Null => out.push_str("<nil>"),
            Value::Bool(b) | Value::OptOut(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::U32(u) => {
                let _ = write!(out, "{u}");
            }
            Value::Int(i) | Value::Int64(i) => {
                let _ = write!(out, "{i}");
            }
            Value::Uint(u) => {
                let _ = write!(out, "{u}");
            }
            Value::Float(f) => out.push_str(&go_format_float(*f, 64)),
            Value::Float32(f) => out.push_str(&go_format_float(*f as f64, 32)),
            Value::Str(s) => out.push_str(s),
            Value::Time { go, .. } => out.push_str(go),
            Value::Seq(items) => {
                out.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    v.write_v(out, false);
                }
                out.push(']');
            }
            Value::Map(m) => {
                out.push_str("map[");
                for (i, (k, v)) in m.iter().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    out.push_str(k);
                    out.push(':');
                    v.write_v(out, false);
                }
                out.push(']');
            }
        }
        let _ = top;
    }
}

/// Go `strconv.FormatFloat(f, 'g', -1, bits)` — which is also what `%v` prints for floats.
/// Shortest digits that round-trip at `bits` precision; exponent form when the decimal
/// exponent is below -4 or at least 6 (strconv uses precision 6 for that decision when the
/// precision is "shortest"): `1e+06`, `123456`, `1.5e-05`.
pub fn go_format_float(f: f64, bits: u32) -> String {
    if f.is_nan() {
        return String::from("NaN");
    }
    if f.is_infinite() {
        return String::from(if f > 0.0 { "+Inf" } else { "-Inf" });
    }
    // shortest digits and decimal exponent, from Rust's own shortest formatting
    let e = if bits == 32 { format!("{:e}", f as f32) } else { format!("{f:e}") };
    let (neg, body) = match e.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, e.as_str()),
    };
    let (mant, exp) = body.split_once('e').unwrap_or((body, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let digits = if digits.chars().all(|c| c == '0') { String::from("0") } else { digits };
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    // strconv %g, shortest: %e when exp < -4 || exp >= eprec, eprec = 6
    let eprec = 6;
    if exp < -4 || exp >= eprec {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if exp < 0 { '-' } else { '+' });
        let a = exp.unsigned_abs();
        if a < 10 {
            out.push('0');
        }
        out.push_str(&a.to_string());
        return out;
    }
    if exp < 0 {
        out.push_str("0.");
        for _ in 0..(-exp - 1) {
            out.push('0');
        }
        out.push_str(&digits);
    } else {
        let int_len = exp as usize + 1;
        if digits.len() <= int_len {
            out.push_str(&digits);
            for _ in digits.len()..int_len {
                out.push('0');
            }
        } else {
            out.push_str(&digits[..int_len]);
            out.push('.');
            out.push_str(&digits[int_len..]);
        }
    }
    out
}
