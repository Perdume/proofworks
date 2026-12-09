//! JSON for reports (the WASM API and `pdfmerge --json`) and a small reader
//! for the options object the app sends. No dependencies, so by hand.

use crate::{Error, FileInfo, Part, Pick, SplitBy, engine};
use std::fmt::Write;

/// A JSON string literal (control characters, U+2028/2029 escaped).
pub fn string(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// A number as JS would print it (at most 3 decimals: page sizes in points).
fn num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    let mut s = format!("{r:.3}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

fn rect(r: &[f64; 4]) -> String {
    format!("[{},{},{},{}]", num(r[0]), num(r[1]), num(r[2]), num(r[3]))
}

/// `{"pages":[{"w":..,"h":..,"rotate":..,"media":[..],"crop":[..]}],"version":"1.7","recovered":false}`.
/// `w` and `h` are the crop box (what a viewer shows) before the turn.
pub fn info(i: &FileInfo) -> String {
    let pages: Vec<String> = i
        .pages
        .iter()
        .map(|p| {
            format!(
                "{{\"w\":{},\"h\":{},\"rotate\":{},\"media\":{},\"crop\":{}}}",
                num(p.crop_box[2] - p.crop_box[0]),
                num(p.crop_box[3] - p.crop_box[1]),
                p.rotate,
                rect(&p.media_box),
                rect(&p.crop_box)
            )
        })
        .collect();
    format!(
        "{{\"pages\":[{}],\"version\":{},\"recovered\":{}}}",
        pages.join(","),
        string(&i.version),
        i.recovered
    )
}

/// `{"error": message, "code": id, "file": index or null, ...}` (range errors add `page`, `count`, `text`).
pub fn error(e: &Error) -> String {
    let mut extra = String::new();
    let file = match e {
        Error::Pdf { file, .. } => file.to_string(),
        _ => "null".into(),
    };
    if let Error::Range(r) = e {
        match r {
            crate::RangeError::Past(p, n) => {
                let _ = write!(extra, ",\"page\":{p},\"count\":{n}");
            }
            crate::RangeError::Syntax(t) => {
                let _ = write!(extra, ",\"text\":{}", string(t));
            }
            _ => {}
        }
    }
    format!(
        "{{\"error\":{},\"code\":{},\"file\":{file}{extra}}}",
        string(&e.to_string()),
        string(&e.code())
    )
}

/// The engine's error for one file, in the same shape.
pub fn pdf_error(e: &engine::Error, file: usize) -> String {
    error(&Error::Pdf {
        file,
        err: e.clone(),
    })
}

/// `{"pages": n, "bytes": len, "name": file name}` after a merge.
pub fn merged(pages: usize, bytes: usize, name: &str) -> String {
    format!(
        "{{\"pages\":{pages},\"bytes\":{bytes},\"name\":{}}}",
        string(name)
    )
}

/// `{"parts":[{"name":..,"positions":[..]}]}`: what a split would make, before making it.
pub fn plan(names: &[String], parts: &[Vec<usize>]) -> String {
    let items: Vec<String> = names
        .iter()
        .zip(parts)
        .map(|(n, p)| {
            let pos: Vec<String> = p.iter().map(|x| (x + 1).to_string()).collect();
            format!(
                "{{\"name\":{},\"positions\":[{}]}}",
                string(n),
                pos.join(",")
            )
        })
        .collect();
    format!("{{\"parts\":[{}]}}", items.join(","))
}

/// `{"positions":[..]}`: 1-based card positions a page list selects.
pub fn positions(p: &[usize]) -> String {
    let v: Vec<String> = p.iter().map(|x| (x + 1).to_string()).collect();
    format!("{{\"positions\":[{}]}}", v.join(","))
}

/// `{"parts":[{"name":..,"positions":[..],"bytes":..}],"bytes": zip length}` after a split.
pub fn parts(p: &[Part], zip_len: usize) -> String {
    let items: Vec<String> = p
        .iter()
        .map(|x| {
            let pos: Vec<String> = x.positions.iter().map(usize::to_string).collect();
            format!(
                "{{\"name\":{},\"positions\":[{}],\"bytes\":{}}}",
                string(&x.name),
                pos.join(","),
                x.pdf.len()
            )
        })
        .collect();
    format!("{{\"parts\":[{}],\"bytes\":{zip_len}}}", items.join(","))
}

// ------------------------------------------------------------------ reading

/// A parsed JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `null`
    Null,
    /// `true` / `false`
    Bool(bool),
    /// Any number.
    Num(f64),
    /// A string.
    Str(String),
    /// An array.
    Arr(Vec<Value>),
    /// An object (keys in order).
    Obj(Vec<(String, Value)>),
}

impl Value {
    /// Member `k` of an object.
    pub fn get(&self, k: &str) -> Option<&Value> {
        match self {
            Value::Obj(m) => m.iter().rev().find(|(x, _)| x == k).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_f64(&self) -> Option<f64> {
        if let Value::Num(n) = self {
            Some(*n)
        } else {
            None
        }
    }
    fn as_str(&self) -> Option<&str> {
        if let Value::Str(s) = self {
            Some(s)
        } else {
            None
        }
    }
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn lit(&mut self, w: &[u8]) -> bool {
        if self.s[self.i..].starts_with(w) {
            self.i += w.len();
            true
        } else {
            false
        }
    }
    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > 32 {
            return None;
        }
        self.ws();
        match *self.s.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut m = Vec::new();
                self.ws();
                if self.lit(b"}") {
                    return Some(Value::Obj(m));
                }
                loop {
                    self.ws();
                    let Value::Str(k) = self.value(depth + 1)? else {
                        return None;
                    };
                    self.ws();
                    if !self.lit(b":") {
                        return None;
                    }
                    let v = self.value(depth + 1)?;
                    m.push((k, v));
                    self.ws();
                    if self.lit(b",") {
                        continue;
                    }
                    if self.lit(b"}") {
                        return Some(Value::Obj(m));
                    }
                    return None;
                }
            }
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                self.ws();
                if self.lit(b"]") {
                    return Some(Value::Arr(a));
                }
                loop {
                    a.push(self.value(depth + 1)?);
                    self.ws();
                    if self.lit(b",") {
                        continue;
                    }
                    if self.lit(b"]") {
                        return Some(Value::Arr(a));
                    }
                    return None;
                }
            }
            b'"' => {
                self.i += 1;
                let mut out: Vec<u16> = Vec::new();
                let mut bytes = Vec::new();
                let flush = |bytes: &mut Vec<u8>, out: &mut Vec<u16>| {
                    out.extend(String::from_utf8_lossy(bytes).encode_utf16());
                    bytes.clear();
                };
                loop {
                    let c = *self.s.get(self.i)?;
                    self.i += 1;
                    match c {
                        b'"' => {
                            flush(&mut bytes, &mut out);
                            return Some(Value::Str(String::from_utf16_lossy(&out)));
                        }
                        b'\\' => {
                            flush(&mut bytes, &mut out);
                            let e = *self.s.get(self.i)?;
                            self.i += 1;
                            match e {
                                b'n' => out.push(10),
                                b't' => out.push(9),
                                b'r' => out.push(13),
                                b'b' => out.push(8),
                                b'f' => out.push(12),
                                b'u' => {
                                    let h = std::str::from_utf8(self.s.get(self.i..self.i + 4)?)
                                        .ok()?;
                                    out.push(u16::from_str_radix(h, 16).ok()?);
                                    self.i += 4;
                                }
                                other => out.push(other as u16),
                            }
                        }
                        _ => bytes.push(c),
                    }
                }
            }
            b't' if self.lit(b"true") => Some(Value::Bool(true)),
            b'f' if self.lit(b"false") => Some(Value::Bool(false)),
            b'n' if self.lit(b"null") => Some(Value::Null),
            _ => {
                let st = self.i;
                while self.i < self.s.len()
                    && matches!(
                        self.s[self.i],
                        b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                    )
                {
                    self.i += 1;
                }
                std::str::from_utf8(&self.s[st..self.i])
                    .ok()?
                    .parse()
                    .ok()
                    .map(Value::Num)
            }
        }
    }
}

/// Parse a JSON text (`None` if it is not JSON).
pub fn parse(s: &str) -> Option<Value> {
    let mut p = P {
        s: s.as_bytes(),
        i: 0,
    };
    let v = p.value(0)?;
    p.ws();
    (p.i == p.s.len()).then_some(v)
}

/// What the app asks for, from its options object:
/// `{"picks":[[file,page,rotate],...], "split":"every"|"ranges"|"single", "n":2,
///   "ranges":"1-3, 4-", "base":"계약서", "names":["a.pdf",...], "mtime":1765000000}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    /// The cards (`None`: every page of every file).
    pub picks: Option<Vec<Pick>>,
    /// How to split.
    pub split: Option<SplitBy>,
    /// Name stem for split parts.
    pub base: Option<String>,
    /// Original file names (for the merged file's name).
    pub names: Vec<String>,
    /// Time stamp for ZIP members, Unix seconds.
    pub mtime: Option<u64>,
    /// Number of cards (for `plan` and `select`, which need no files).
    pub count: Option<usize>,
    /// A page list (for `select`).
    pub ranges: Option<String>,
}

/// Read the options object; anything malformed is an error naming the key.
pub fn options(s: &str) -> Result<Options, Error> {
    let bad = |k: &str| Error::Usage(format!("bad option {k}"));
    let s = s.trim();
    if s.is_empty() {
        return Ok(Options::default());
    }
    let v = parse(s).ok_or_else(|| bad("object"))?;
    let mut o = Options::default();
    if let Some(p) = v.get("picks") {
        let Value::Arr(a) = p else {
            return Err(bad("picks"));
        };
        let mut picks = Vec::with_capacity(a.len());
        for x in a {
            let Value::Arr(t) = x else {
                return Err(bad("picks"));
            };
            let n: Vec<f64> = t.iter().filter_map(Value::as_f64).collect();
            if n.len() != 3
                || t.len() != 3
                || n.iter().any(|v| v.fract() != 0.0)
                || n[0] < 0.0
                || n[1] < 0.0
                || n[0] > 1e6
                || n[1] > 1e7
                || n[2].abs() > 1e6
            {
                return Err(bad("picks"));
            }
            picks.push(Pick {
                file: n[0] as usize,
                page: n[1] as usize,
                rotate: n[2] as i32,
            });
        }
        o.picks = Some(picks);
    }
    match v.get("split").map(|x| x.as_str()) {
        None => {}
        Some(Some("every")) => {
            let n = v
                .get("n")
                .and_then(Value::as_f64)
                .filter(|n| *n >= 1.0 && n.fract() == 0.0 && *n < 1e7)
                .ok_or_else(|| bad("n"))?;
            o.split = Some(SplitBy::Every(n as usize));
        }
        Some(Some("ranges")) => {
            o.split = Some(SplitBy::Ranges(
                v.get("ranges")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            ))
        }
        Some(Some("single")) => o.split = Some(SplitBy::Single),
        Some(_) => return Err(bad("split")),
    }
    o.base = v.get("base").and_then(Value::as_str).map(str::to_string);
    if let Some(Value::Arr(a)) = v.get("names") {
        o.names = a
            .iter()
            .map(|x| x.as_str().unwrap_or("").to_string())
            .collect();
    }
    o.mtime = v
        .get("mtime")
        .and_then(Value::as_f64)
        .filter(|t| *t >= 0.0 && t.is_finite())
        .map(|t| t as u64);
    o.count = v
        .get("count")
        .and_then(Value::as_f64)
        .filter(|n| *n >= 0.0 && n.fract() == 0.0 && *n < 1e7)
        .map(|n| n as usize);
    o.ranges = v.get("ranges").and_then(Value::as_str).map(str::to_string);
    Ok(o)
}
