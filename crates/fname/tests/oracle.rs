//! Live oracles, driven by the Makefile through environment variables (each test is a no-op
//! without its variable, so a plain `cargo test` passes offline):
//!
//! - `FNAME_WIN_DUMP=path`: write fname's Windows verdict for 60,000 random names and every
//!   one- and two-character ASCII name, for `research/fname/oracle_win.py` (Python ntpath).
//! - `FNAME_NODE_NORM=path`: compare NFC and NFD with Node's ICU (`oracle_norm.mjs`) for every
//!   scalar value and random strings.
//! - `FNAME_NORMTEST=path`: every line of NormalizationTest-17.0.0.txt, and the code points
//!   it does not list.

mod common;

use std::fmt::Write as _;

use common::Rng;
use fname::{Code, Level, Os, check, nfc, nfd};

fn win_reserved(name: &str) -> bool {
    check(name, Os::Windows)
        .iter()
        .any(|i| i.level == Level::Error && !matches!(i.code, Code::TooLong | Code::Empty | Code::DotName))
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[test]
fn windows_dump() {
    let Ok(path) = std::env::var("FNAME_WIN_DUMP") else {
        println!("oracle: FNAME_WIN_DUMP not set, Windows dump skipped");
        return;
    };
    let mut names: Vec<String> = Vec::new();
    for a in 0u8..0x80 {
        names.push((a as char).to_string());
        for b in 0u8..0x80 {
            names.push(format!("{}{}", a as char, b as char));
        }
    }
    for dev in ["CON", "PRN", "AUX", "NUL", "COM", "LPT", "CONIN$", "CONOUT$", "CONIN", "COM¹", "LPT²", "COM0"] {
        for tail in
            ["", "1", "9", "0", "¹", "³", "⁴", ".txt", " .txt", "  ", " ", ".", "..x", ".tar.gz", "x", "1.txt", "¹.a"]
        {
            for v in [dev.to_string(), dev.to_lowercase()] {
                names.push(format!("{v}{tail}"));
            }
        }
    }
    let mut r = Rng(0xD0D0_CAFE);
    for _ in 0..60_000 {
        names.push(common::name(&mut r));
    }
    let mut out = String::new();
    for n in &names {
        let _ = writeln!(out, "{{\"name\":{},\"reserved\":{}}}", json_str(n), win_reserved(n));
    }
    std::fs::write(&path, out).unwrap();
    println!("oracle: {} Windows verdicts written to {path}", names.len());
}

fn from_hex(field: &str) -> String {
    field
        .split(' ')
        .filter(|x| !x.is_empty())
        .map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap())
        .collect()
}

#[test]
fn node_norm() {
    let Ok(path) = std::env::var("FNAME_NODE_NORM") else {
        println!("oracle: FNAME_NODE_NORM not set, Node ICU comparison skipped");
        return;
    };
    let text = std::fs::read_to_string(&path).unwrap();
    let mut n = 0;
    let mut changed = 0;
    for line in text.lines() {
        let mut f = line.split('\t');
        let (s, c, d) = (from_hex(f.next().unwrap()), from_hex(f.next().unwrap()), from_hex(f.next().unwrap()));
        assert_eq!(nfc(&s), c, "NFC of {s:?}");
        assert_eq!(nfd(&s), d, "NFD of {s:?}");
        assert_eq!(fname::is_nfc(&s), s == c, "is_nfc of {s:?}");
        changed += usize::from(s != c || s != d);
        n += 1;
    }
    assert!(n > 1_100_000, "the oracle file is short ({n} lines)");
    println!("oracle: NFC and NFD equal to Node's ICU for {n} strings ({changed} change under normalization)");
}

#[test]
fn normalization_test() {
    let Ok(path) = std::env::var("FNAME_NORMTEST") else {
        println!("oracle: FNAME_NORMTEST not set, NormalizationTest.txt skipped");
        return;
    };
    let text = std::fs::read_to_string(&path).unwrap();
    let mut part1 = std::collections::BTreeSet::new();
    let mut part = "";
    let mut n = 0;
    for line in text.lines() {
        if let Some(p) = line.strip_prefix("@Part") {
            part = if p.starts_with('1') { "1" } else { "x" };
            continue;
        }
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let cols: Vec<String> = line.split(';').take(5).map(|c| from_hex(c.trim())).collect();
        let (c1, c2, c3, c4, c5) = (&cols[0], &cols[1], &cols[2], &cols[3], &cols[4]);
        for x in [c1, c2, c3] {
            assert_eq!(&nfc(x), c2, "NFC {x:?}");
            assert_eq!(&nfd(x), c3, "NFD {x:?}");
        }
        for x in [c4, c5] {
            assert_eq!(&nfc(x), c4, "NFC {x:?}");
            assert_eq!(&nfd(x), c5, "NFD {x:?}");
        }
        if part == "1" {
            part1.insert(c1.chars().next().unwrap());
        }
        n += 1;
    }
    let mut rest = 0;
    for cp in 0..=0x10FFFFu32 {
        let Some(c) = char::from_u32(cp) else { continue };
        if part1.contains(&c) {
            continue;
        }
        let s = c.to_string();
        assert_eq!(nfc(&s), s);
        assert_eq!(nfd(&s), s);
        rest += 1;
    }
    println!("oracle: NormalizationTest-17.0.0: {n} lines and {rest} unlisted code points pass");
}
