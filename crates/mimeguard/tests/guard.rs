//! The guard against the real runtimes (tests/data/oracle-record.tsv):
//!
//! G1  completeness: for every recorded value, the disagreements computed
//!     from the REAL Go and Python output equal what `analyze` reports from
//!     the models (Python values in opaque codecs: `analyze` flags Python).
//! G2  strict soundness: every recorded value `strict` accepts is read by
//!     real Go (essence and every parameter), real Python (essence and
//!     charset) and Node exactly as the browser reads it.
//! G3  canonical forms are recorded (so checked by G2), strict, and fixpoints.
//! G4  repair output is recorded, strict, and is the browser's MIME type
//!     minus the parameters it reports as dropped.
//! G5  strict grammar theorem over an exhaustive structured enumeration,
//!     with the models (checked by G1 against the runtimes).

mod common;
use common::*;
use mimeguard::guard::{self, Finding, Kind, Parser};
use mimeguard::{fetch, go, python};
use std::collections::{BTreeMap, BTreeSet, HashSet};

struct Real {
    go_ok: bool,
    go_mt: Vec<u8>,
    go_params: BTreeMap<Vec<u8>, Vec<u8>>,
    py_ct: Vec<u8>,
    py_cs: Option<Vec<u8>>,
    py_raises: bool,
}

fn real(r: &Record) -> Real {
    let mut go_params = BTreeMap::new();
    let (go_ok, go_mt) = if let Some(rest) = r.go.strip_prefix("ok ") {
        let mut it = rest.split(' ');
        let mt = unesc(it.next().unwrap());
        for kv in it {
            let (k, v) = kv.split_once('=').unwrap();
            go_params.insert(unesc(k), unesc(v));
        }
        (true, mt)
    } else {
        (false, r.go.split_once(' ').map(|(_, m)| unesc(m)).unwrap_or_default())
    };
    let (ct, rest) = r.py.split_once(' ').unwrap();
    let (py_cs, py_raises) = match rest {
        "nocs" => (None, false),
        "exc:ValueError" => (None, true),
        cs => (Some(unesc(cs.strip_prefix("cs:").unwrap())), false),
    };
    Real { go_ok, go_mt, go_params, py_ct: unesc(ct), py_cs, py_raises }
}

fn charset_kind(b: Option<&[u8]>, other: Option<&[u8]>) -> Option<Kind> {
    match (b, other) {
        (None, None) => None,
        (Some(_), None) => Some(Kind::CharsetHidden),
        (None, Some(_)) => Some(Kind::CharsetPhantom),
        (Some(a), Some(c)) => (!a.eq_ignore_ascii_case(c)).then_some(Kind::CharsetDiffers),
    }
}

/// Disagreements between the browser and the REAL runtimes, by the same
/// definitions as `guard::analyze` (written out again here).
fn real_findings(input: &[u8], rl: &Real) -> BTreeSet<Finding> {
    let browser = fetch::extract_from_combined(input);
    let ess = browser.as_ref().map(|m| m.essence().into_bytes());
    let cs: Option<Vec<u8>> = browser.as_ref().and_then(|m| m.charset()).map(|c| c.chars().map(|ch| ch as u32 as u8).collect());
    let mut f = BTreeSet::new();
    let mut add = |parser, kind| {
        f.insert(Finding { parser, kind });
    };
    if fetch::split(input).len() > 1 {
        add(Parser::Browser, Kind::BrowserList);
    }
    match (&ess, rl.go_ok) {
        (None, true) => add(Parser::Go, Kind::AcceptsWhatBrowserRejects),
        (Some(_), false) => add(Parser::Go, Kind::RejectsWhatBrowserAccepts),
        (Some(e), true) if *e != rl.go_mt => add(Parser::Go, Kind::EssenceDiffers),
        _ => {}
    }
    let go_cs = if rl.go_ok { rl.go_params.get(&b"charset"[..]).map(|v| v.as_slice()) } else { None };
    if let Some(k) = charset_kind(cs.as_deref(), go_cs) {
        add(Parser::Go, k);
    }
    match &ess {
        None => add(Parser::Python, Kind::AcceptsWhatBrowserRejects),
        Some(e) if *e != rl.py_ct => add(Parser::Python, Kind::EssenceDiffers),
        _ => {}
    }
    if rl.py_raises {
        add(Parser::Python, Kind::Raises);
    } else if let Some(k) = charset_kind(cs.as_deref(), rl.py_cs.as_deref()) {
        add(Parser::Python, k);
    }
    f
}

fn wpt_inputs() -> HashSet<Vec<u8>> {
    wpt_parse_cases().iter().filter_map(|(i, _, _)| latin1(i)).collect()
}

#[test]
fn g1_analyze_reports_exactly_the_real_disagreements() {
    let rec = read_record();
    let wpt = wpt_inputs();
    let mut counts: BTreeMap<(String, bool), usize> = BTreeMap::new();
    let (mut flagged_go, mut flagged_py, mut wpt_flagged_go, mut wpt_flagged_py, mut unmodeled) = (0, 0, 0, 0, 0);
    for r in &rec {
        let rl = real(r);
        let want = real_findings(&r.input, &rl);
        let report = guard::analyze(&r.input);
        let got: BTreeSet<Finding> = report.findings.iter().copied().collect();
        let in_wpt = wpt.contains(&r.input);
        if matches!(report.python, python::PyOutcome::Unmodeled) {
            unmodeled += 1;
            // Go must still be exact; Python is flagged as a whole.
            let go_want: BTreeSet<_> = want.iter().filter(|f| f.parser != Parser::Python).collect();
            let go_got: BTreeSet<_> = got.iter().filter(|f| f.parser != Parser::Python).collect();
            assert_eq!(go_got, go_want, "{}", esc(&r.input));
            assert!(report.flags(Parser::Python));
        } else {
            assert_eq!(got, want, "findings for {}\n  go {}\n  py {}", esc(&r.input), r.go, r.py);
        }
        for f in &want {
            *counts.entry((f.to_string(), in_wpt)).or_default() += 1;
        }
        let go_dis = want.iter().any(|f| f.parser == Parser::Go);
        let py_dis = want.iter().any(|f| f.parser == Parser::Python);
        flagged_go += go_dis as usize;
        flagged_py += py_dis as usize;
        if in_wpt {
            wpt_flagged_go += go_dis as usize;
            wpt_flagged_py += py_dis as usize;
        }
    }
    println!(
        "G1 completeness: {} recorded values, findings from real Go/Python == analyze() on all ({unmodeled} Python-unmodeled values flagged as a whole)",
        rec.len()
    );
    println!(
        "G1 real disagreements with the browser: Go {flagged_go}, Python {flagged_py} of {} values (WPT inputs: Go {wpt_flagged_go}, Python {wpt_flagged_py} of {})",
        rec.len(),
        wpt.len()
    );
    for ((name, in_wpt), n) in &counts {
        if *in_wpt {
            println!("G1   WPT     {name:<40} {n}");
        }
    }
    for ((name, in_wpt), n) in &counts {
        if !*in_wpt {
            println!("G1   corpus  {name:<40} {n}");
        }
    }
}

#[test]
fn g2_strict_values_read_the_same_by_every_real_runtime() {
    let rec = read_record();
    let wpt = wpt_inputs();
    let mut strict_n = 0;
    let mut wpt_ok_n = 0;
    let mut wpt_strict = 0;
    let mut rejected_with_disagreement = 0;
    for r in &rec {
        let rl = real(r);
        let browser = fetch::extract_from_combined(&r.input);
        if wpt.contains(&r.input) && mimeguard::parse_bytes(&r.input).is_some() {
            wpt_ok_n += 1;
        }
        match guard::strict(&r.input) {
            Ok(m) => {
                strict_n += 1;
                if wpt.contains(&r.input) {
                    wpt_strict += 1;
                }
                let ctx = format!("{}\n  go {}\n  py {}\n  node {}", esc(&r.input), r.go, r.py, r.node);
                assert_eq!(browser.as_ref(), Some(&m), "browser {ctx}");
                assert!(rl.go_ok, "go {ctx}");
                assert_eq!(rl.go_mt, m.essence().into_bytes(), "go essence {ctx}");
                let params: BTreeMap<Vec<u8>, Vec<u8>> =
                    m.params().map(|(k, v)| (k.as_bytes().to_vec(), v.chars().map(|c| c as u32 as u8).collect())).collect();
                assert_eq!(rl.go_params, params, "go params {ctx}");
                assert_eq!(rl.py_ct, m.essence().into_bytes(), "python essence {ctx}");
                assert!(!rl.py_raises, "python raises {ctx}");
                assert_eq!(rl.py_cs, m.charset().map(|c| c.to_ascii_lowercase().into_bytes()), "python charset {ctx}");
                assert_eq!(r.node, whatwg_line(&r.input), "node {ctx}");
                assert!(real_findings(&r.input, &rl).is_empty(), "{ctx}");
            }
            Err(_) => {
                if !real_findings(&r.input, &rl).is_empty() {
                    rejected_with_disagreement += 1;
                }
            }
        }
    }
    let disagreeing = rec.iter().filter(|r| !real_findings(&r.input, &real(r)).is_empty()).count();
    assert_eq!(rejected_with_disagreement, disagreeing);
    println!(
        "G2 strict: {strict_n} recorded values accepted, all read identically by real Go, Python and Node; all {disagreeing} values with a real disagreement refused; {wpt_strict} of {wpt_ok_n} WPT parse successes are strict"
    );
}

#[test]
fn g3_canonical_forms_are_recorded_strict_fixpoints() {
    let rec = read_record();
    let inputs: HashSet<&[u8]> = rec.iter().map(|r| r.input.as_slice()).collect();
    let mut n = 0;
    for r in &rec {
        if let Ok(c) = guard::canonicalize(&r.input) {
            assert!(inputs.contains(c.as_slice()), "canonical form of {} not in the record (rebuild it)", esc(&r.input));
            assert_eq!(guard::canonicalize(&c).as_ref(), Ok(&c), "fixpoint {}", esc(&c));
            assert_eq!(mimeguard::parse_bytes(&c), mimeguard::parse_bytes(&r.input));
            n += 1;
        }
    }
    println!("G3 canonical: {n} canonical forms are recorded (so checked by G2), strict, fixpoints, and parse as the original");
}

#[test]
fn g4_repair_is_strict_and_keeps_the_browser_reading() {
    let rec = read_record();
    let inputs: HashSet<&[u8]> = rec.iter().map(|r| r.input.as_slice()).collect();
    let (mut n, mut dropped, mut none) = (0, 0, 0);
    for r in &rec {
        let browser = fetch::extract_from_combined(&r.input);
        match guard::repair(&[&r.input]) {
            None => {
                assert!(browser.is_none(), "{}", esc(&r.input));
                none += 1;
            }
            Some(rep) => {
                let b = browser.expect("repair without a browser MIME type");
                assert!(inputs.contains(rep.value.as_slice()), "repair of {} not in the record", esc(&r.input));
                let m = guard::strict(&rep.value).unwrap_or_else(|e| panic!("repair {} not strict: {e}", esc(&rep.value)));
                let mut expect = b.clone();
                for (k, _) in &rep.dropped {
                    expect.remove_param(k);
                }
                assert_eq!(m, expect, "{}", esc(&r.input));
                if !rep.dropped.is_empty() {
                    dropped += 1;
                }
                n += 1;
            }
        }
    }
    println!(
        "G4 repair: {n} values repaired into strict values that keep the browser's MIME type ({dropped} dropped a parameter); {none} have no browser MIME type"
    );
}

/// Every combination of the pieces below is in the strict grammar.
#[test]
fn g5_strict_grammar_theorem_exhaustive() {
    let ows: &[&[u8]] = &[b"", b" ", b"\t", b" \t "];
    let types: &[&[u8]] = &[b"a", b"TEXT", b"x.y+z", b"*", b"1-~!#$%&'^_`|"];
    let subs: &[&[u8]] = &[b"html", b"A", b"*", b"svg+xml"];
    let seps: &[&[u8]] = &[b";", b"; ", b" ;", b"\t;\t"];
    let names: &[&[u8]] = &[b"charset", b"CHARSET", b"x", b"a-b.c", b"boundary"];
    let values: &[&[u8]] = &[
        b"gbk",
        b"UTF-8",
        b"\"gbk\"",
        b"\"\"",
        b"\"a b\"",
        b"\"a,b\"",
        b"\"a=b\"",
        b"\"<x>\"",
        b"\"(\"",
        b"\"'\"",
        b"\"\t\"",
        b"'",
        b"\"a/b\"",
        b"\" gbk \"",
        b"\"g{b}k\"",
        b"\"%E9\"",
    ];
    let small_values = &values[..8];
    let mut n = 0u64;
    let mut check = |v: &[u8], params: usize| {
        let m = guard::strict(v).unwrap_or_else(|e| panic!("{} not strict: {e}", esc(v)));
        assert_eq!(m.param_count(), params, "{}", esc(v));
        let report = guard::analyze(v);
        assert!(report.is_consistent(), "{} {:?}", esc(v), report.findings);
        // Go: every parameter, exactly.
        let g = go::parse_media_type(v);
        let params_go: BTreeMap<Vec<u8>, Vec<u8>> = m.params().map(|(k, v)| (k.as_bytes().to_vec(), v.as_bytes().to_vec())).collect();
        assert_eq!(g.params.as_ref(), Some(&params_go), "{}", esc(v));
        let c = guard::canonicalize(v).unwrap();
        assert_eq!(guard::canonicalize(&c).unwrap(), c);
        assert!(guard::analyze(&c).is_consistent());
        n += 1;
    };
    let mut buf = Vec::new();
    for lead in ows {
        for t in types {
            for s in subs {
                if *t == b"*" && *s == b"*" {
                    assert_eq!(guard::strict(b"*/*").unwrap_err().reason, guard::Reason::Wildcard);
                    continue;
                }
                for trail in ows {
                    buf.clear();
                    for part in [*lead, *t, b"/", *s] {
                        buf.extend_from_slice(part);
                    }
                    let base = buf.len();
                    buf.extend_from_slice(trail);
                    check(&buf, 0);
                    // One parameter, every separator/name/value.
                    for sep in seps {
                        for name in names {
                            for val in values {
                                buf.truncate(base);
                                for part in [*sep, *name, b"=", *val, *trail] {
                                    buf.extend_from_slice(part);
                                }
                                check(&buf, 1);
                            }
                        }
                    }
                    if lead.len() > 1 || trail.len() > 1 {
                        continue;
                    }
                    // Two parameters with different names.
                    for n1 in names {
                        for v1 in small_values {
                            for sep in seps {
                                for n2 in names {
                                    if n1.eq_ignore_ascii_case(n2) {
                                        buf.truncate(base);
                                        for part in [b";".as_slice(), n1, b"=", v1, sep, n2, b"=x"] {
                                            buf.extend_from_slice(part);
                                        }
                                        assert_eq!(guard::strict(&buf).unwrap_err().reason, guard::Reason::Duplicate);
                                        continue;
                                    }
                                    for v2 in small_values {
                                        buf.truncate(base);
                                        for part in [b";".as_slice(), n1, b"=", v1, sep, n2, b"=", v2, *trail] {
                                            buf.extend_from_slice(part);
                                        }
                                        check(&buf, 2);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    println!("G5 strict theorem: {n} enumerated strict values; browser, Go (every parameter) and Python agree on all, canonical forms are fixpoints");
}
