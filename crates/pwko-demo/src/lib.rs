//! The WebAssembly module of the pwko demo page (`apps/pwko`, 비밀번호 강도
//! 검사): [`pwko`]'s password check, its 2-beolsik decoder and its rule list,
//! behind the byte ABI the workspace's offline web apps share.
//!
//! [`run`] takes an operation, input bytes and a JSON options object, and
//! returns a JSON metadata object and bytes; across the WebAssembly boundary
//! the result is one buffer, `[u32 LE: JSON length][JSON][bytes]` ([`frame`],
//! see `wasm`). Operations:
//!
//! - `check`: a password (UTF-8) with options `{"min_score": 0..4 (3),
//!   "profile": "korean" | "zxcvbn"}` → `{"ok", "min_score", "profile",
//!   "findings": [...], "report": {...}, "decoded", "encoded"}`: `findings`
//!   and `report` exactly as `pwko check --json` writes them, `decoded` what
//!   the password shows when typed with Hangul on, `encoded` the keys behind
//!   its Hangul;
//! - `decode`, `encode`: text → `{"text"}` (`dkssud` ↔ `안녕`);
//! - `rules`: `{"rules": [{"rule", "severity", "about"}]}`;
//! - `about`: `{"version", "limit", "lists": [{"name", "words"}]}`.
//!
//! An input or options object that cannot be read gives `{"error": ...}`.
#![deny(unsafe_code)]

#[cfg(target_arch = "wasm32")]
pub mod wasm;

use std::sync::OnceLock;

use pwko::json::{finding, json_str};
use pwko::{LIMIT, Profile, Pwko, RULES, beolsik};

/// The estimator for a profile, built on first use (the word table takes a
/// few milliseconds to build).
fn engine(p: Profile) -> &'static Pwko {
    static KOREAN: OnceLock<Pwko> = OnceLock::new();
    static ZXCVBN: OnceLock<Pwko> = OnceLock::new();
    match p {
        Profile::Korean => KOREAN.get_or_init(Pwko::new),
        Profile::Zxcvbn => ZXCVBN.get_or_init(Pwko::zxcvbn),
    }
}

/// A flat JSON object of strings and numbers (the page's options), as
/// (key, raw value) pairs; strings come without their quotes.
fn options(s: &str) -> Result<Vec<(String, String)>, String> {
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    let ws = |i: &mut usize| {
        while *i < b.len() && b[*i].is_whitespace() {
            *i += 1;
        }
    };
    let string = |i: &mut usize| -> Result<String, String> {
        let mut out = String::new();
        *i += 1;
        while *i < b.len() {
            match b[*i] {
                '"' => {
                    *i += 1;
                    return Ok(out);
                }
                '\\' => {
                    *i += 1;
                    match b.get(*i) {
                        Some('"') => out.push('"'),
                        Some('\\') => out.push('\\'),
                        Some('/') => out.push('/'),
                        Some('n') => out.push('\n'),
                        Some('t') => out.push('\t'),
                        _ => return Err("an escape the options do not use".into()),
                    }
                    *i += 1;
                }
                c => {
                    out.push(c);
                    *i += 1;
                }
            }
        }
        Err("an unterminated string".into())
    };
    let mut out = Vec::new();
    ws(&mut i);
    if s.trim().is_empty() {
        return Ok(out);
    }
    if b.get(i) != Some(&'{') {
        return Err("options must be a JSON object".into());
    }
    i += 1;
    ws(&mut i);
    if b.get(i) == Some(&'}') {
        return Ok(out);
    }
    loop {
        ws(&mut i);
        if b.get(i) != Some(&'"') {
            return Err("a key must be a string".into());
        }
        let key = string(&mut i)?;
        ws(&mut i);
        if b.get(i) != Some(&':') {
            return Err(format!("no ':' after \"{key}\""));
        }
        i += 1;
        ws(&mut i);
        let value = if b.get(i) == Some(&'"') {
            string(&mut i)?
        } else {
            let start = i;
            while i < b.len() && !matches!(b[i], ',' | '}') && !b[i].is_whitespace() {
                i += 1;
            }
            b[start..i].iter().collect()
        };
        out.push((key, value));
        ws(&mut i);
        match b.get(i) {
            Some(',') => i += 1,
            Some('}') => {
                i += 1;
                ws(&mut i);
                return if i == b.len() { Ok(out) } else { Err("text after the options object".into()) };
            }
            _ => return Err("expected ',' or '}' in the options".into()),
        }
    }
}

fn error(msg: &str) -> String {
    format!("{{\"error\":{}}}", json_str(msg))
}

fn check(input: &[u8], opts: &[(String, String)]) -> String {
    let Ok(password) = std::str::from_utf8(input) else { return error("the password is not UTF-8") };
    let mut min_score = 3u8;
    let mut profile = Profile::Korean;
    for (k, v) in opts {
        match k.as_str() {
            "min_score" => match v.parse::<u8>() {
                Ok(n) if n <= 4 => min_score = n,
                _ => return error(&format!("min_score takes 0 to 4, not '{v}'")),
            },
            "profile" => match v.as_str() {
                "korean" => profile = Profile::Korean,
                "zxcvbn" => profile = Profile::Zxcvbn,
                _ => return error(&format!("profile is korean or zxcvbn, not '{v}'")),
            },
            _ => {}
        }
    }
    let r = engine(profile).check(password);
    let findings: Vec<String> = r.findings(min_score).iter().map(finding).collect();
    let head: String = password.chars().take(LIMIT).collect();
    format!(
        "{{\"ok\":{},\"min_score\":{min_score},\"profile\":{},\"findings\":[{}],\"report\":{},\"decoded\":{},\"encoded\":{}}}",
        r.score >= min_score,
        json_str(if profile == Profile::Korean { "korean" } else { "zxcvbn" }),
        findings.join(","),
        r.json(),
        json_str(&beolsik::decode(&head)),
        json_str(&beolsik::encode(&head))
    )
}

/// Runs operation `op` on `input` with the JSON options `opts`: the JSON
/// metadata and the result bytes (empty for every operation today).
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> (String, Vec<u8>) {
    let opts = match std::str::from_utf8(opts).map_err(|_| "options are not UTF-8".to_string()).and_then(options) {
        Ok(o) => o,
        Err(e) => return (error(&e), Vec::new()),
    };
    let text = || std::str::from_utf8(input).map_err(|_| error("the text is not UTF-8"));
    let meta = match op {
        "check" => check(input, &opts),
        "decode" => text().map_or_else(|e| e, |t| format!("{{\"text\":{}}}", json_str(&beolsik::decode(t)))),
        "encode" => text().map_or_else(|e| e, |t| format!("{{\"text\":{}}}", json_str(&beolsik::encode(t)))),
        "rules" => {
            let rules: Vec<String> = RULES
                .iter()
                .map(|(rule, sev, about)| {
                    format!(
                        "{{\"rule\":{},\"severity\":{},\"about\":{}}}",
                        json_str(rule),
                        json_str(sev),
                        json_str(about)
                    )
                })
                .collect();
            format!("{{\"rules\":[{}]}}", rules.join(","))
        }
        "about" => {
            let lists: Vec<String> = engine(Profile::Korean)
                .lists()
                .iter()
                .map(|(d, n)| format!("{{\"name\":{},\"words\":{n}}}", json_str(d.name())))
                .collect();
            format!(
                "{{\"version\":{},\"limit\":{LIMIT},\"lists\":[{}]}}",
                json_str(env!("CARGO_PKG_VERSION")),
                lists.join(",")
            )
        }
        _ => error(&format!("unknown operation '{op}'")),
    };
    (meta, Vec::new())
}

/// `[u32 LE: JSON length][JSON][bytes]`: one result across the boundary.
pub fn frame((meta, data): &(String, Vec<u8>)) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + meta.len() + data.len());
    out.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    out.extend_from_slice(meta.as_bytes());
    out.extend_from_slice(data);
    out
}
