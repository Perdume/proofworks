//! Oracle tests for the `python` and `go` modules: every case of
//! `join_corpus.rs` (research/uriref/join), resolved by the real CPython 3.13
//! `urllib.parse.urljoin` and Go 1.24 `net/url` `ResolveReference`, must come
//! out of the models byte for byte, errors included (kind and which argument).
mod join_corpus;

use join_corpus::{CASES, R};

fn py_reading(base: &str, r: &str) -> Result<String, String> {
    uriref::python::urljoin(base, r).map_err(|e| format!("{}:{}", if e.in_base { "base" } else { "ref" }, e.kind.name()))
}

fn go_reading(base: &str, r: &str) -> Result<String, String> {
    uriref::go::resolve_reference(base, r).map_err(|e| format!("{}:{}", if e.in_base { "base" } else { "ref" }, e.kind.name()))
}

fn want(r: &R) -> Result<String, String> {
    match r {
        R::Ok(s) => Ok((*s).to_string()),
        R::Err(e) => Err((*e).to_string()),
    }
}

fn check(name: &str, model: fn(&str, &str) -> Result<String, String>, pick: fn(&'static (&'static str, &'static str, R, R)) -> &'static R) {
    let mut bad = Vec::new();
    let (mut ok, mut err) = (0, 0);
    for case in CASES {
        let (base, r) = (case.0, case.1);
        let expected = want(pick(case));
        let got = model(base, r);
        if got != expected {
            bad.push(format!("{base:?} + {r:?}: model {got:?}, real {expected:?}"));
        } else if got.is_ok() {
            ok += 1;
        } else {
            err += 1;
        }
    }
    for b in bad.iter().take(40) {
        println!("  {b}");
    }
    println!(
        "oracle: {name}: {}/{} recorded joins identical ({ok} results, {err} errors), {} mismatches",
        ok + err,
        CASES.len(),
        bad.len()
    );
    assert!(bad.is_empty());
}

#[test]
fn python_urljoin_matches_cpython() {
    check("python urljoin vs CPython 3.13", py_reading, |c| &c.2);
}

#[test]
fn go_resolve_reference_matches_go() {
    check("go ResolveReference vs go1.24.13", go_reading, |c| &c.3);
}

/// The strict RFC 3986 algorithm and Go agree wherever Go's decoding and
/// re-encoding changes nothing; count where they part, so a regression in
/// either shows up as a moved number in the log.
#[test]
fn where_rfc3986_and_the_libraries_part() {
    let (mut py_same, mut go_same, mut n) = (0, 0, 0);
    for c in CASES {
        let Some(rfc) = uriref::resolve(c.0, c.1) else { continue };
        n += 1;
        if matches!(&c.2, R::Ok(s) if *s == rfc) {
            py_same += 1;
        }
        if matches!(&c.3, R::Ok(s) if *s == rfc) {
            go_same += 1;
        }
    }
    println!("documented: RFC 3986 strict equals CPython urljoin on {py_same}/{n} and Go on {go_same}/{n} cases with an absolute base");
    assert!(n > 5000 && py_same < n && go_same < n);
}

// ---------------------------------------------------------------------------
// live: fresh random cases labelled by the real interpreters (verify-full)
// ---------------------------------------------------------------------------

/// The JSON strings of one line (`["a","b"]`, `{"ok":"..."}`), in order.
/// The oracle scripts write ASCII-only JSON, so `\uXXXX` (with surrogate
/// pairs) and the short escapes are all this needs.
fn json_strings(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        let mut units: Vec<u16> = Vec::new();
        loop {
            let c = it.next().expect("unterminated string");
            if c != '\\' && !units.is_empty() {
                s.push_str(&String::from_utf16(&units).expect("valid UTF-16"));
                units.clear();
            }
            match c {
                '"' => break,
                '\\' => match it.next().expect("escape") {
                    'u' => {
                        let hex: String = (0..4).map(|_| it.next().expect("hex")).collect();
                        units.push(u16::from_str_radix(&hex, 16).expect("hex"));
                    }
                    e => {
                        if !units.is_empty() {
                            s.push_str(&String::from_utf16(&units).expect("valid UTF-16"));
                            units.clear();
                        }
                        s.push(match e {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            'b' => '\u{8}',
                            'f' => '\u{c}',
                            other => other,
                        });
                    }
                },
                other => s.push(other),
            }
        }
        out.push(s);
    }
    out
}

fn recorded(line: &str) -> Result<String, String> {
    let v = json_strings(line);
    match v[0].as_str() {
        "ok" => Ok(v[1].clone()),
        "err" => Err(v[1].clone()),
        k => panic!("unexpected key {k}"),
    }
}

/// `URIREF_JOIN_LIVE=DIR`: DIR/cases.jsonl with DIR/py.jsonl and DIR/go.jsonl
/// written by research/uriref/join (see the crate Makefile's `live` target).
#[test]
#[ignore]
fn live() {
    let dir = std::env::var("URIREF_JOIN_LIVE").expect("URIREF_JOIN_LIVE=DIR");
    let read = |name: &str| std::fs::read_to_string(format!("{dir}/{name}")).expect(name);
    let (cases, py, go) = (read("cases.jsonl"), read("py.jsonl"), read("go.jsonl"));
    let mut bad = Vec::new();
    let mut n = 0;
    for ((c, p), g) in cases.lines().zip(py.lines()).zip(go.lines()) {
        let v = json_strings(c);
        let (base, r) = (&v[0], &v[1]);
        n += 1;
        let (pm, gm) = (py_reading(base, r), go_reading(base, r));
        if pm != recorded(p) {
            bad.push(format!("python {base:?} + {r:?}: model {pm:?}, real {:?}", recorded(p)));
        }
        if gm != recorded(g) {
            bad.push(format!("go {base:?} + {r:?}: model {gm:?}, real {:?}", recorded(g)));
        }
    }
    for b in bad.iter().take(40) {
        println!("  {b}");
    }
    println!("oracle: live: {n} fresh joins through CPython urljoin and Go ResolveReference, {} mismatches", bad.len());
    assert!(n > 0 && bad.is_empty());
}
