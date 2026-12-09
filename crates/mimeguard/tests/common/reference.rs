//! An independent, literal transliteration of WHATWG "parse a MIME type"
//! and "serialize a MIME type" over a `Vec<char>`, written step by step
//! from the spec text with no shared code. The fuzz tests check the
//! library's byte-level parser against it.
//!
//! `Quirk::Node22` reproduces Node.js v22 `util.MIMEType`, which after a
//! quoted parameter value skips exactly one code point instead of
//! "collect a sequence of code points that are not U+003B (;)" (step 11.8.2).
#![allow(dead_code)]

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Quirk {
    None,
    Node22,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefMime {
    pub ty: String,
    pub subtype: String,
    pub params: Vec<(String, String)>,
}

fn http_ws(c: char) -> bool {
    matches!(c, '\u{A}' | '\u{D}' | '\u{9}' | '\u{20}')
}

fn token_cp(c: char) -> bool {
    "!#$%&'*+-.^_`|~".contains(c) || c.is_ascii_alphanumeric()
}

fn quoted_token_cp(c: char) -> bool {
    c == '\u{9}' || ('\u{20}'..='\u{7E}').contains(&c) || ('\u{80}'..='\u{FF}').contains(&c)
}

fn collect<F: Fn(char) -> bool>(input: &[char], pos: &mut usize, cond: F) -> String {
    let mut out = String::new();
    while *pos < input.len() && cond(input[*pos]) {
        out.push(input[*pos]);
        *pos += 1;
    }
    out
}

/// Fetch "collect an HTTP quoted string" with extract-value = true.
fn collect_http_quoted_string(input: &[char], pos: &mut usize) -> String {
    let mut value = String::new();
    assert_eq!(input[*pos], '"');
    *pos += 1;
    loop {
        value.push_str(&collect(input, pos, |c| c != '"' && c != '\\'));
        if *pos >= input.len() {
            break;
        }
        let quote_or_backslash = input[*pos];
        *pos += 1;
        if quote_or_backslash == '\\' {
            if *pos >= input.len() {
                value.push('\\');
                break;
            }
            value.push(input[*pos]);
            *pos += 1;
        } else {
            assert_eq!(quote_or_backslash, '"');
            break;
        }
    }
    value
}

pub fn parse(input: &str, quirk: Quirk) -> Option<RefMime> {
    // 1.
    let trimmed = input.trim_matches(http_ws);
    let input: Vec<char> = trimmed.chars().collect();
    // 2.
    let mut pos = 0;
    // 3.
    let ty = collect(&input, &mut pos, |c| c != '/');
    // 4.
    if ty.is_empty() || !ty.chars().all(token_cp) {
        return None;
    }
    // 5.
    if pos >= input.len() {
        return None;
    }
    // 6.
    pos += 1;
    // 7.
    let subtype = collect(&input, &mut pos, |c| c != ';');
    // 8.
    let subtype = subtype.trim_end_matches(http_ws).to_string();
    // 9.
    if subtype.is_empty() || !subtype.chars().all(token_cp) {
        return None;
    }
    // 10.
    let mut m = RefMime { ty: ty.to_ascii_lowercase(), subtype: subtype.to_ascii_lowercase(), params: Vec::new() };
    // 11.
    while pos < input.len() {
        // 11.1
        pos += 1;
        // 11.2
        collect(&input, &mut pos, http_ws);
        // 11.3
        let name = collect(&input, &mut pos, |c| c != ';' && c != '=');
        // 11.4
        let name = name.to_ascii_lowercase();
        // 11.5
        if pos < input.len() {
            if input[pos] == ';' {
                continue;
            }
            pos += 1;
        }
        // 11.6
        if pos >= input.len() {
            break;
        }
        // 11.7
        let value;
        // 11.8
        if input[pos] == '"' {
            value = collect_http_quoted_string(&input, &mut pos);
            match quirk {
                Quirk::None => {
                    collect(&input, &mut pos, |c| c != ';');
                }
                Quirk::Node22 => {
                    // Node 22 adds the parameter here, then `position++`
                    // skips one code point (meant to be the ';'), then reads
                    // the next name. 11.1 at the top of the loop is that skip.
                    if !name.is_empty() && name.chars().all(token_cp) && value.chars().all(quoted_token_cp) && !m.params.iter().any(|(n, _)| *n == name) {
                        m.params.push((name, value));
                    }
                    continue;
                }
            }
        } else {
            // 11.9
            let v = collect(&input, &mut pos, |c| c != ';');
            let v = v.trim_end_matches(http_ws).to_string();
            if v.is_empty() {
                continue;
            }
            value = v;
        }
        // 11.10
        if !name.is_empty() && name.chars().all(token_cp) && value.chars().all(quoted_token_cp) && !m.params.iter().any(|(n, _)| *n == name) {
            m.params.push((name, value));
        }
    }
    Some(m)
}

pub fn serialize(m: &RefMime) -> String {
    let mut s = format!("{}/{}", m.ty, m.subtype);
    for (name, value) in &m.params {
        s.push(';');
        s.push_str(name);
        s.push('=');
        if value.is_empty() || !value.chars().all(token_cp) {
            s.push('"');
            for c in value.chars() {
                if c == '"' || c == '\\' {
                    s.push('\\');
                }
                s.push(c);
            }
            s.push('"');
        } else {
            s.push_str(value);
        }
    }
    s
}

/// Parse a header value given as bytes (isomorphic decode first).
pub fn parse_bytes(b: &[u8], quirk: Quirk) -> Option<RefMime> {
    let s: String = b.iter().map(|&c| c as char).collect();
    parse(&s, quirk)
}

/// Fetch "collect an HTTP quoted string" with extract-value = false: the
/// code points from the opening quote to the position after the loop.
fn collect_http_quoted_string_raw(input: &[char], pos: &mut usize) -> String {
    let start = *pos;
    collect_http_quoted_string(input, pos);
    input[start..*pos].iter().collect()
}

/// Fetch "get, decode, and split" a header value (already decoded).
pub fn get_decode_split(value: &str) -> Vec<String> {
    let input: Vec<char> = value.chars().collect();
    let mut pos = 0;
    let mut values = Vec::new();
    let mut temporary = String::new();
    loop {
        temporary.push_str(&collect(&input, &mut pos, |c| c != '"' && c != ','));
        if pos < input.len() && input[pos] == '"' {
            temporary.push_str(&collect_http_quoted_string_raw(&input, &mut pos));
            if pos < input.len() {
                continue;
            }
        }
        let t = temporary.trim_matches(|c| c == '\t' || c == ' ').to_string();
        values.push(t);
        temporary.clear();
        if pos >= input.len() {
            return values;
        }
        assert_eq!(input[pos], ',');
        pos += 1;
    }
}

/// Fetch "extract a MIME type" from header values (bytes, isomorphic decoded).
pub fn extract(values: &[&[u8]]) -> Option<RefMime> {
    if values.is_empty() {
        return None;
    }
    let combined: String = values.iter().map(|v| v.iter().map(|&c| c as char).collect::<String>()).collect::<Vec<_>>().join(", ");
    let mut charset: Option<String> = None;
    let mut essence: Option<String> = None;
    let mut mime: Option<RefMime> = None;
    for value in get_decode_split(&combined) {
        let Some(mut t) = parse(&value, Quirk::None) else { continue };
        let ess = format!("{}/{}", t.ty, t.subtype);
        if ess == "*/*" {
            continue;
        }
        let cs = t.params.iter().find(|(n, _)| n == "charset").map(|(_, v)| v.clone());
        if Some(&ess) != essence.as_ref() {
            charset = cs;
            essence = Some(ess);
        } else if cs.is_none() {
            if let Some(c) = &charset {
                t.params.push(("charset".to_string(), c.clone()));
            }
        }
        mime = Some(t);
    }
    mime
}
