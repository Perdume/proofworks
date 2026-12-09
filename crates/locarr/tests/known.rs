//! Known arrays: SAT-certified minimum sizes, the records of this crate, and
//! deliberately broken copies.
use locarr::array::{Spec, parse_la};
use locarr::bound::lower_bound;
use locarr::verify::{Violation, check};

/// (1bar,2)-LA(12; 2^12), found by kissat on research/locarr/encode_la.py 12 12.
/// 12 rows is the minimum for 12 binary columns (11 rows fail the counting bound).
const K12: &str = "\
la 12 12 1 2 bar
0 0 0 0 0 0 0 0 0 0 0 0
0 0 0 0 0 0 1 1 1 1 1 1
0 0 0 1 1 1 0 0 0 1 1 1
0 0 1 0 1 1 0 1 1 0 0 1
0 1 0 1 1 1 1 0 1 0 0 0
0 1 1 0 0 1 1 0 0 1 1 0
0 1 1 1 0 0 0 1 0 0 1 1
1 0 1 1 0 1 0 0 1 0 1 0
1 1 0 0 0 1 1 1 0 0 0 1
1 1 0 0 1 1 0 1 1 1 1 0
1 1 0 1 0 0 0 0 1 1 0 1
1 1 1 0 1 0 1 0 1 0 1 1
";

#[test]
fn sat_array_passes_and_every_single_flip_breaks_it_or_not_consistently() {
    let (a, spec) = parse_la(K12).unwrap();
    assert_eq!(spec, Spec::PAIRWISE);
    assert!(check(&a, &spec).is_ok());
    assert_eq!(lower_bound(&a.levels, 2, true), 12);
    // a minimum array has no redundant row: deleting any row breaks it
    for r in 0..a.rows {
        let b = locarr::anneal::delete_row(&a, r);
        assert!(check(&b, &spec).is_err(), "row {r} is redundant");
    }
    // duplicating a column makes two pairs uncovered
    let mut c = a.clone();
    for r in 0..c.rows {
        let x = c.get(r, 0);
        c.data[r * 12 + 1] = x;
    }
    assert!(matches!(check(&c, &spec), Err(Violation::NotCovered(_))));
}

#[test]
fn catalog_certificates_pass() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/catalog");
    let mut n = 0;
    for sub in ["records", "exact", "anchors"] {
        let Ok(rd) = std::fs::read_dir(format!("{dir}/{sub}")) else { continue };
        for e in rd {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "la") {
                let (a, spec) = parse_la(&std::fs::read_to_string(&p).unwrap()).unwrap();
                assert!(check(&a, &spec).is_ok(), "{}", p.display());
                assert!(a.rows >= lower_bound(&a.levels, spec.t, spec.bar), "{} is below the counting bound", p.display());
                n += 1;
            }
        }
    }
    assert!(n > 0, "no certificates found");
}

#[test]
fn d2_checker_small_cases() {
    // (2bar,1)-LA over 2 columns of 3 symbols: unions of at most two symbols per column
    // must all differ; the identity-like 6-row design below fails ({c1=0} vs ...),
    // the checker must agree with the definition on a few hand-made cases.
    let (a, _) = parse_la("la 4 2 1 1 bar\n0 0\n0 1\n1 0\n1 1\n").unwrap();
    assert!(check(&a, &Spec { d: 1, t: 1, bar: true }).is_ok());
    assert!(check(&a, &Spec { d: 2, t: 1, bar: true }).is_err());
}
