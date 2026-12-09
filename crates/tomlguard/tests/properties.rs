//! Properties that tie the version modes, the detector, the downgrader and
//! the lint together, checked on every corpus document and on mutants of
//! them (deterministic; `TOMLGUARD_MUTANTS` sets the count, default 150000).
//!
//! For every input d:
//!   P1  parse(d, 1.0) succeeds  <=>  parse(d, 1.1) succeeds and the detector
//!       finds no 1.1 construct; when both succeed the tables are identical.
//!   P2  parse(d, 1.1) succeeds  =>  downgrade(d) succeeds, parses as 1.0 to
//!       an identical table, and needs no 1.1 construct; if d was already
//!       1.0, downgrade(d) == d byte for byte.
//!   P3  lint(d) succeeds <=> parse(d, 1.1) succeeds.
//!   P4  errors point inside the input; nothing panics.

mod common;

use std::path::Path;

use common::crate_dir;
use tomlguard::{Version, downgrade, lint, parse, parse_bytes, parse_detect};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn corpus() -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    fn walk(p: &Path, out: &mut Vec<Vec<u8>>) {
        let mut entries: Vec<_> = std::fs::read_dir(p).unwrap().map(|e| e.unwrap().path()).collect();
        entries.sort();
        for e in entries {
            if e.is_dir() {
                walk(&e, out);
            } else if e.extension().is_some_and(|x| x == "toml") {
                out.push(std::fs::read(&e).unwrap());
            }
        }
    }
    walk(&crate_dir().join("suite/toml-test"), &mut out);
    walk(&crate_dir().join("tests/data"), &mut out);
    out
}

#[derive(Default)]
struct Stats {
    docs: usize,
    utf8: usize,
    v10: usize,
    v11_only: usize,
    downgraded: usize,
}

fn check(d: &[u8], st: &mut Stats) -> Result<(), String> {
    st.docs += 1;
    let r10 = parse_bytes(d, Version::V1_0);
    let r11 = parse_bytes(d, Version::V1_1);
    for e in [r10.as_ref().err(), r11.as_ref().err()].into_iter().flatten() {
        if e.offset > d.len() {
            return Err(format!("P4: error offset {} past end {}", e.offset, d.len()));
        }
    }
    let Ok(s) = std::str::from_utf8(d) else {
        if r10.is_ok() || r11.is_ok() {
            return Err("accepted invalid UTF-8".into());
        }
        return Ok(());
    };
    st.utf8 += 1;
    let det = parse_detect(s);
    if det.is_ok() != r11.is_ok() {
        return Err("detect and 1.1 parse disagree".into());
    }
    let lint_ok = lint(s).is_ok();
    if lint_ok != r11.is_ok() {
        return Err("P3: lint and 1.1 parse disagree".into());
    }
    let (Ok(t11), Ok(det)) = (&r11, &det) else {
        if r10.is_ok() {
            return Err("P1: 1.0 accepts what 1.1 rejects".into());
        }
        return Ok(());
    };
    if !t11.same(&det.table) {
        return Err("detect table differs".into());
    }
    match (&r10, det.features.is_empty()) {
        (Ok(t10), true) => {
            st.v10 += 1;
            if !t10.same(t11) {
                return Err("P1: 1.0 and 1.1 tables differ".into());
            }
        }
        (Err(_), false) => st.v11_only += 1,
        (Ok(_), false) => return Err(format!("P1: 1.0 accepts a document using {:?}", det.features)),
        (Err(e), true) => return Err(format!("P1: 1.0 rejects ({e}) with no 1.1 construct")),
    }
    let dg = downgrade(s).map_err(|e| format!("P2: downgrade failed: {e}"))?;
    let back = parse(&dg.text, Version::V1_0).map_err(|e| format!("P2: downgraded text is not 1.0: {e}"))?;
    if !back.same(t11) {
        return Err("P2: downgraded table differs".into());
    }
    if det.features.is_empty() {
        if dg.text != s {
            return Err("P2: 1.0 input was changed".into());
        }
    } else {
        st.downgraded += 1;
        if !parse_detect(&dg.text).unwrap().features.is_empty() {
            return Err("P2: downgraded text still uses 1.1".into());
        }
    }
    Ok(())
}

const ALPHABET: &[&[u8]] = &[
    b"[",
    b"]",
    b"[[",
    b"]]",
    b"{",
    b"}",
    b"=",
    b",",
    b".",
    b"#",
    b"\"",
    b"'",
    b"\"\"\"",
    b"'''",
    b"\\",
    b"\n",
    b"\r\n",
    b"\r",
    b"\t",
    b" ",
    b"_",
    b"-",
    b"+",
    b":",
    b"0",
    b"1",
    b"9",
    b"a",
    b"e",
    b"E",
    b"x",
    b"o",
    b"b",
    b"T",
    b"t",
    b"Z",
    b"z",
    b"inf",
    b"nan",
    b"true",
    b"\\e",
    b"\\x41",
    b"\\u0000",
    b"\\U0010FFFF",
    b"07:32",
    b"1979-05-27",
    b"\xc3\xa9",
    b"\xc2\x85",
    b"\x00",
    b"\x7f",
    b"\xff",
    b"9223372036854775807",
    b"9223372036854775808",
    b"a.b",
    b"{ a = 1, }",
    b"{\n}",
    b"# c\n",
];

fn mutate(rng: &mut Rng, docs: &[Vec<u8>]) -> Vec<u8> {
    let mut d = docs[rng.below(docs.len())].clone();
    for _ in 0..1 + rng.below(4) {
        let at = if d.is_empty() { 0 } else { rng.below(d.len() + 1) };
        match rng.below(6) {
            0 | 1 => {
                let ins = ALPHABET[rng.below(ALPHABET.len())];
                d.splice(at..at, ins.iter().copied());
            }
            2 if !d.is_empty() && at < d.len() => {
                let n = 1 + rng.below(3.min(d.len() - at));
                d.drain(at..at + n);
            }
            3 if !d.is_empty() && at < d.len() => {
                d[at] = ALPHABET[rng.below(ALPHABET.len())][0];
            }
            4 => {
                // Splice a line from another document.
                let o = &docs[rng.below(docs.len())];
                if let Some(line) = o.split(|&c| c == b'\n').nth(rng.below(8)) {
                    let mut l = line.to_vec();
                    l.push(b'\n');
                    d.splice(at..at, l);
                }
            }
            _ => {
                if !d.is_empty() && at < d.len() {
                    let n = 1 + rng.below(16.min(d.len() - at));
                    let chunk: Vec<u8> = d[at..at + n].to_vec();
                    d.splice(at..at, chunk);
                }
            }
        }
    }
    d
}

#[test]
fn corpus_properties() {
    let docs = corpus();
    let mut st = Stats::default();
    let mut bad = Vec::new();
    for d in &docs {
        if let Err(e) = check(d, &mut st) {
            bad.push(format!("{e}: {:?}", String::from_utf8_lossy(d)));
        }
    }
    println!("properties: corpus {} docs ({} TOML 1.0, {} 1.1-only, {} downgraded), {} violations", st.docs, st.v10, st.v11_only, st.downgraded, bad.len());
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn mutant_properties() {
    let n: usize = std::env::var("TOMLGUARD_MUTANTS").ok().and_then(|s| s.parse().ok()).unwrap_or(150_000);
    let docs = corpus();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut st = Stats::default();
    let mut bad = Vec::new();
    for _ in 0..n {
        let d = mutate(&mut rng, &docs);
        let r = std::panic::catch_unwind(|| {
            let mut s = Stats::default();
            check(&d, &mut s).map(|_| s)
        });
        match r {
            Ok(Ok(s)) => {
                st.docs += s.docs;
                st.utf8 += s.utf8;
                st.v10 += s.v10;
                st.v11_only += s.v11_only;
                st.downgraded += s.downgraded;
            }
            Ok(Err(e)) => bad.push(format!("{e}: {:?}", String::from_utf8_lossy(&d))),
            Err(_) => bad.push(format!("panic: {:?}", String::from_utf8_lossy(&d))),
        }
        if bad.len() > 20 {
            break;
        }
    }
    println!(
        "properties: {} mutants ({} UTF-8, {} valid TOML 1.0, {} valid only as 1.1, {} downgraded), {} violations",
        st.docs,
        st.utf8,
        st.v10,
        st.v11_only,
        st.downgraded,
        bad.len()
    );
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn deep_nesting_is_an_error_not_a_crash() {
    for open in ["[", "{a="] {
        let ok = format!("x = {}1{}", open.repeat(200), if open == "[" { "]" } else { "}" }.repeat(200));
        assert!(parse(&ok, Version::V1_1).is_ok());
        let deep = format!("x = {}", open.repeat(100_000));
        assert!(parse(&deep, Version::V1_1).is_err());
    }
}

/// Dotted keys, headers and inline tables nest tables too: 100,000 key parts
/// used to overflow the stack (found by proofkit's endurance run).
#[test]
fn deep_dotted_keys_are_an_error_not_a_crash() {
    use tomlguard::{ErrorKind, MAX_NESTING};
    let n = 100_000;
    let a = vec!["a"; n].join(".");
    let q = vec!["\"a\""; n].join(".");
    for doc in [format!("{a} = 1"), format!("{q} = 1"), format!("[{a}]"), format!("[[{a}]]"), format!("x = {{ {a} = 1 }}"), format!("x = [{{ {a} = 1 }}]")] {
        let e = parse(&doc, Version::V1_1).expect_err("too deep");
        assert_eq!(e.kind, ErrorKind::TooDeep, "{}", &doc[..40]);
        assert!(tomlguard::lint(&doc).is_err());
    }
    // The limit counts header parts, key parts and inline nesting together.
    let m = MAX_NESTING as usize;
    let at = |k: usize| vec!["k"; k].join(".");
    assert!(parse(&format!("{} = 1", at(m)), Version::V1_1).is_ok());
    assert_eq!(parse(&format!("{} = 1", at(m + 1)), Version::V1_1).unwrap_err().kind, ErrorKind::TooDeep);
    assert!(parse(&format!("[{}]\n{} = 1", at(m - 10), at(10)), Version::V1_1).is_ok());
    assert_eq!(parse(&format!("[{}]\n{} = 1", at(m - 10), at(11)), Version::V1_1).unwrap_err().kind, ErrorKind::TooDeep);
    assert_eq!(parse(&format!("x = {{ {} = 1 }}", at(m)), Version::V1_1).unwrap_err().kind, ErrorKind::TooDeep);
    println!("properties: 100000-part dotted keys in 6 positions rejected as TooDeep; limit {m} counts headers, keys and inline tables together");
}

/// The deepest documents the limit allows parse, lint, print as JSON and
/// drop on a 1 MiB stack (Windows' main thread, typical WebAssembly hosts).
#[test]
fn documents_at_the_limit_fit_a_one_mib_stack() {
    let m = tomlguard::MAX_NESTING as usize;
    let at = |k: usize| vec!["k"; k].join(".");
    let docs = vec![
        format!("{} = 1", at(m)),
        format!("[[{}]]\n[[{}]]\nx = 1", at(m - 1), at(m - 1)),
        format!("[{}]\nx = {}1{}", at(m / 2), "[".repeat(m / 2 - 1), "]".repeat(m / 2 - 1)),
        format!("x = {}1{}", "{a=".repeat(m - 1), "}".repeat(m - 1)),
        format!("x = {}1{}", "[{a.b=".repeat((m - 1) / 3), "}]".repeat((m - 1) / 3)),
    ];
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            for doc in &docs {
                let t = parse(doc, Version::V1_1).unwrap_or_else(|e| panic!("{e}: {}", &doc[..40]));
                let _ = tomlguard::json::tagged(&t);
                let _ = tomlguard::json::plain(&t);
                tomlguard::lint(doc).expect("lint");
                let _ = tomlguard::downgrade(doc);
                drop(t);
            }
        })
        .unwrap()
        .join()
        .expect("no stack overflow at the nesting limit");
    println!("properties: 5 documents at the nesting limit parse, lint, print and downgrade on a 1 MiB stack");
}
