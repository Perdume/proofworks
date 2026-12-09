//! Node.js v22.23.5 built-in parser: `node --env-file=FILE`, `process.loadEnvFile(FILE)`,
//! `util.parseEnv` (`src/node_dotenv.cc`, `Dotenv::ParseContent`), loading into a clean
//! environment.
//!
//! A byte-level, line-oriented parser. Every `\r` in the file is deleted first. Keys are
//! whatever precedes the first `=` on a line, trimmed of spaces, tabs and newlines; values are
//! taken up to the first `#` unless they start with a quote; only `\n` is unescaped, and only
//! in double quotes; there is no variable expansion. Never an error. Several behaviours are
//! fixed on Node's main branch but present in this and the 24.x line (FINDINGS.md).

use alloc::collections::BTreeMap;
use alloc::string::String;

use super::Loaded;

fn trim_spaces(s: &[u8]) -> &[u8] {
    let is = |c: &u8| matches!(*c, b' ' | b'\t' | b'\n');
    match s.iter().position(|c| !is(c)) {
        None => &[],
        Some(a) => {
            let b = s.iter().rposition(|c| !is(c)).unwrap();
            &s[a..=b]
        }
    }
}

fn find(s: &[u8], c: u8, from: usize) -> Option<usize> {
    s.get(from..)?.iter().position(|&x| x == c).map(|p| p + from)
}

fn utf8(b: &[u8]) -> String {
    // The input is valid UTF-8 and every cut is next to an ASCII byte, so this never loses data.
    String::from_utf8_lossy(b).into_owned()
}

pub(super) fn load(text: &str) -> Loaded {
    let lines: alloc::vec::Vec<u8> = text.bytes().filter(|&b| b != b'\r').collect();
    let mut store: BTreeMap<String, String> = BTreeMap::new();
    let mut content: &[u8] = trim_spaces(&lines);
    while !content.is_empty() {
        if content[0] == b'\n' || content[0] == b'#' {
            match find(content, b'\n', 0) {
                Some(nl) => content = &content[nl + 1..],
                None => content = &[],
            }
            continue;
        }
        let eq_or_nl = content.iter().position(|&c| c == b'=' || c == b'\n');
        match eq_or_nl {
            None => break,
            Some(p) if content[p] == b'\n' => {
                content = trim_spaces(&content[p + 1..]);
                continue;
            }
            Some(_) => {}
        }
        let p = eq_or_nl.unwrap();
        let mut key = trim_spaces(&content[..p]);
        content = &content[p + 1..];
        if content.is_empty() || content[0] == b'\n' {
            store.insert(utf8(key), String::new());
            continue;
        }
        content = trim_spaces(content);
        if key.is_empty() {
            continue;
        }
        if key.starts_with(b"export ") {
            key = trim_spaces(&key[7..]);
        }
        if content.is_empty() {
            store.insert(utf8(key), String::new());
            break;
        }
        if content[0] == b'"' {
            if let Some(close) = find(content, b'"', 1) {
                let v = &content[1..close];
                let mut out = alloc::vec::Vec::with_capacity(v.len());
                let mut i = 0;
                while i < v.len() {
                    if v[i] == b'\\' && v.get(i + 1) == Some(&b'n') {
                        out.push(b'\n');
                        i += 2;
                    } else {
                        out.push(v[i]);
                        i += 1;
                    }
                }
                store.insert(utf8(key), utf8(&out));
                match find(content, b'\n', close + 1) {
                    Some(nl) => content = &content[nl + 1..],
                    None => content = &[],
                }
                continue;
            }
        }
        if matches!(content[0], b'\'' | b'"' | b'`') {
            match find(content, content[0], 1) {
                None => match find(content, b'\n', 0) {
                    Some(nl) => {
                        store.insert(utf8(key), utf8(&content[..nl]));
                        content = &content[nl + 1..];
                    }
                    None => {
                        store.insert(utf8(key), utf8(content));
                        break;
                    }
                },
                Some(close) => {
                    store.insert(utf8(key), utf8(&content[1..close]));
                    match find(content, b'\n', close + 1) {
                        Some(nl) => content = &content[nl + 1..],
                        None => content = &[],
                    }
                    continue;
                }
            }
        } else {
            match find(content, b'\n', 0) {
                Some(nl) => {
                    let mut v = &content[..nl];
                    if let Some(h) = find(v, b'#', 0) {
                        v = &v[..h];
                    }
                    store.insert(utf8(key), utf8(trim_spaces(v)));
                    content = &content[nl + 1..];
                }
                None => {
                    let mut v = content;
                    if let Some(h) = find(v, b'#', 0) {
                        v = &content[..h];
                    }
                    store.insert(utf8(key), utf8(trim_spaces(v)));
                    content = &[];
                }
            }
        }
        content = trim_spaces(content);
    }
    // SetEnvironment: an empty name cannot be set (setenv fails and Node ignores it).
    store.remove("");
    Loaded { vars: store, error: None }
}
