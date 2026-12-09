//! `Cache-Control` directives ([RFC 9111 §5.2](https://www.rfc-editor.org/rfc/rfc9111#section-5.2)),
//! read two ways: as the RFC defines the list (case-insensitive names,
//! `token` or `quoted-string` arguments, commas inside quotes kept, the first
//! of a repeated directive wins), and as `http-cache-semantics` reads it
//! (`split(",")`, then `split("=", 2)`, names compared case-sensitively, the
//! last repeat wins, an empty argument is JavaScript-falsy).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::js;

/// One directive: its name as written and its argument with any quotes
/// removed (`None`: no `=`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directive {
    pub name: String,
    pub value: Option<String>,
}

/// The directives of one message, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Directives {
    pub list: Vec<Directive>,
    /// Read the http-cache-semantics way (see the module docs).
    pub naive: bool,
    /// Elements the RFC grammar rejects or tolerates (RFC reading only).
    pub problems: Vec<String>,
}

fn tchar(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c)
}

impl Directives {
    /// The RFC 9110 §5.6.1 list of `token [ "=" ( token / quoted-string ) ]`.
    /// Unparsable elements are skipped and reported in `problems`; white space
    /// around `=` is tolerated (and reported).
    pub fn parse(value: &str) -> Directives {
        let b = value.as_bytes();
        let mut d = Directives::default();
        let mut i = 0;
        let ows = |i: &mut usize| {
            while *i < b.len() && (b[*i] == b' ' || b[*i] == b'\t') {
                *i += 1;
            }
        };
        // Skips to just past the next comma outside a quoted-string.
        let skip = |i: &mut usize| {
            let mut q = false;
            while *i < b.len() {
                match b[*i] {
                    b'\\' if q => *i += 1,
                    b'"' => q = !q,
                    b',' if !q => break,
                    _ => {}
                }
                *i += 1;
            }
        };
        loop {
            while i < b.len() && (b[i] == b' ' || b[i] == b'\t' || b[i] == b',') {
                i += 1;
            }
            if i >= b.len() {
                break;
            }
            let start = i;
            while i < b.len() && tchar(b[i]) {
                i += 1;
            }
            if i == start {
                skip(&mut i);
                d.problems.push(alloc::format!("not a directive: {}", value[start..i].trim()));
                continue;
            }
            let name = value[start..i].to_string();
            let mut after = i;
            ows(&mut after);
            let mut val = None;
            if after < b.len() && b[after] == b'=' {
                if after != i {
                    d.problems.push(alloc::format!("white space before '=' in {name}"));
                }
                i = after + 1;
                let before = i;
                ows(&mut i);
                if i != before {
                    d.problems.push(alloc::format!("white space after '=' in {name}"));
                }
                if i < b.len() && b[i] == b'"' {
                    let mut s = String::new();
                    i += 1;
                    let mut closed = false;
                    while i < b.len() {
                        match b[i] {
                            b'\\' if i + 1 < b.len() => {
                                s.push(b[i + 1] as char);
                                i += 2;
                                continue;
                            }
                            b'"' => {
                                closed = true;
                                i += 1;
                                break;
                            }
                            _ => {}
                        }
                        // push the whole UTF-8 sequence
                        let ch = value[i..].chars().next().unwrap();
                        s.push(ch);
                        i += ch.len_utf8();
                    }
                    if !closed {
                        d.problems.push(alloc::format!("unterminated quoted-string in {name}"));
                    }
                    val = Some(s);
                } else {
                    let vs = i;
                    while i < b.len() && tchar(b[i]) {
                        i += 1;
                    }
                    val = Some(value[vs..i].to_string());
                    if i == vs {
                        d.problems.push(alloc::format!("{name}= has no argument"));
                    }
                }
            } else {
                i = after;
            }
            ows(&mut i);
            if i < b.len() && b[i] != b',' {
                let s = i;
                skip(&mut i);
                d.problems.push(alloc::format!("unexpected text after {name}: {}", value[s..i].trim()));
                continue;
            }
            d.list.push(Directive { name, value: val });
        }
        d
    }

    /// http-cache-semantics 4.3.0 `parseCacheControl`.
    pub fn parse_naive(value: &str) -> Directives {
        let mut d = Directives { naive: true, ..Directives::default() };
        for part in js::trim(value).split(',') {
            // `part.split(/=/, 2)`: the text before the first '=' and the
            // text between the first and the second.
            let mut it = part.split('=');
            let k = js::trim(it.next().unwrap_or(""));
            let v = it.next().map(|v| {
                let t = js::trim(v);
                let start = usize::from(t.starts_with('"'));
                let end = if t.len() > start && t.ends_with('"') { t.len() - 1 } else { t.len() };
                t[start..end].to_string()
            });
            // An object property: a repeat overwrites.
            if let Some(e) = d.list.iter_mut().find(|e| e.name == k) {
                e.value = v;
            } else {
                d.list.push(Directive { name: k.to_string(), value: v });
            }
        }
        d
    }

    /// The directive `name` (lower case): RFC reading, the first occurrence,
    /// names compared case-insensitively; naive reading, the property of that
    /// exact name.
    pub fn get(&self, name: &str) -> Option<&Directive> {
        if self.naive {
            self.list.iter().rev().find(|d| d.name == name)
        } else {
            self.list.iter().find(|d| d.name.eq_ignore_ascii_case(name))
        }
    }

    /// Whether `name` is in effect: present (RFC), or a truthy property
    /// (naive: `true` or a non-empty string).
    pub fn has(&self, name: &str) -> bool {
        match self.get(name) {
            None => false,
            Some(d) => !self.naive || d.value.as_deref() != Some(""),
        }
    }

    /// The argument of `name`, if the directive is present.
    pub fn arg(&self, name: &str) -> Option<Option<&str>> {
        self.get(name).map(|d| d.value.as_deref())
    }

    /// How many times `name` appears (RFC reading; for lints).
    pub fn count(&self, name: &str) -> usize {
        self.list.iter().filter(|d| d.name.eq_ignore_ascii_case(name)).count()
    }
}

/// RFC 9111 §1.2.2 delta-seconds: `1*DIGIT`, capped at 2^31. `None` when the
/// argument is missing or not all digits.
pub fn delta_seconds(v: Option<&str>) -> Option<f64> {
    let v = v?;
    if v.is_empty() || !v.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let digits = v.trim_start_matches('0');
    if digits.len() > 10 {
        return Some(2_147_483_648.0);
    }
    let n = digits.bytes().fold(0u64, |a, c| a * 10 + (c - b'0') as u64);
    Some(n.min(2_147_483_648) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc() {
        let d = Directives::parse(r#"Max-Age=60, no-cache="Set-Cookie, X-Foo", max-age=5 , private"#);
        assert_eq!(d.arg("max-age"), Some(Some("60")));
        assert_eq!(d.arg("no-cache"), Some(Some("Set-Cookie, X-Foo")));
        assert!(d.has("private"));
        assert_eq!(d.count("max-age"), 2);
        assert!(d.problems.is_empty());
        let d = Directives::parse("max-age = 60, ;bad, public");
        assert_eq!(d.arg("max-age"), Some(Some("60")));
        assert!(d.has("public"));
        assert_eq!(d.problems.len(), 3);
    }

    #[test]
    fn naive() {
        let d = Directives::parse_naive(r#"Max-Age=60, no-cache="x,max-age=5", private="#);
        assert!(!d.has("max-age") || d.arg("max-age") == Some(Some("5")));
        assert_eq!(d.arg("max-age"), Some(Some("5")));
        assert_eq!(d.arg("Max-Age"), Some(Some("60")));
        assert!(!d.has("private"));
        assert!(d.get("private").is_some());
        let d = Directives::parse_naive("max-age=1=2, max-age=\"7\"");
        assert_eq!(d.arg("max-age"), Some(Some("7")));
    }

    #[test]
    fn delta() {
        assert_eq!(delta_seconds(Some("60")), Some(60.0));
        assert_eq!(delta_seconds(Some("99999999999")), Some(2_147_483_648.0));
        assert_eq!(delta_seconds(Some("-1")), None);
        assert_eq!(delta_seconds(Some("")), None);
        assert_eq!(delta_seconds(None), None);
    }
}
