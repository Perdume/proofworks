//! Corpus oracle: the Go/Python/Node presets must reproduce the parameter sets
//! recorded in research/round16/querystring from the real reference parsers,
//! and the HPP detector must flag exactly the cases that diverge across them.

use qsguard::{diverges, hazards, parse, Hazard, Policy};

type Expect<'a> = &'a [(&'a [u8], &'a [u8])];

fn pairs(p: &qsguard::Parsed) -> Vec<(Vec<u8>, Vec<u8>)> {
    p.pairs.clone()
}

fn as_vecs(e: Expect) -> Vec<(Vec<u8>, Vec<u8>)> {
    e.iter().map(|(k, v)| (k.to_vec(), v.to_vec())).collect()
}

struct Case {
    name: &'static str,
    q: &'static [u8],
    go: Expect<'static>,
    go_rejected: bool,
    py: Expect<'static>,
    nd: Expect<'static>,
    divergent: bool,
}

const CASES: &[Case] = &[
    Case { name: "semicolon", q: b"a=1;b=2",
        go: &[], go_rejected: true,
        py: &[(b"a", b"1;b=2")], nd: &[(b"a", b"1;b=2")], divergent: true },
    Case { name: "semicolon_amp", q: b"a=1;b=2&c=3",
        go: &[(b"c", b"3")], go_rejected: true,
        py: &[(b"a", b"1;b=2"), (b"c", b"3")], nd: &[(b"a", b"1;b=2"), (b"c", b"3")], divergent: true },
    Case { name: "dup_key", q: b"a=1&a=2",
        go: &[(b"a", b"1"), (b"a", b"2")], go_rejected: false,
        py: &[(b"a", b"1"), (b"a", b"2")], nd: &[(b"a", b"1"), (b"a", b"2")], divergent: false },
    Case { name: "dup_mixed", q: b"a=1&b=2&a=3",
        go: &[(b"a", b"1"), (b"b", b"2"), (b"a", b"3")], go_rejected: false,
        py: &[(b"a", b"1"), (b"b", b"2"), (b"a", b"3")], nd: &[(b"a", b"1"), (b"b", b"2"), (b"a", b"3")], divergent: false },
    Case { name: "valueless", q: b"a&b=2",
        go: &[(b"a", b""), (b"b", b"2")], go_rejected: false,
        py: &[(b"b", b"2")], nd: &[(b"a", b""), (b"b", b"2")], divergent: true },
    Case { name: "no_eq_multi", q: b"a&a&b",
        go: &[(b"a", b""), (b"a", b""), (b"b", b"")], go_rejected: false,
        py: &[], nd: &[(b"a", b""), (b"a", b""), (b"b", b"")], divergent: true },
    Case { name: "empty_val", q: b"a=&b=2",
        go: &[(b"a", b""), (b"b", b"2")], go_rejected: false,
        py: &[(b"b", b"2")], nd: &[(b"a", b""), (b"b", b"2")], divergent: true },
    Case { name: "empty_pair", q: b"a=1&&b=2",
        go: &[(b"a", b"1"), (b"b", b"2")], go_rejected: false,
        py: &[(b"a", b"1"), (b"b", b"2")], nd: &[(b"a", b"1"), (b"b", b"2")], divergent: false },
    Case { name: "leading_amp", q: b"&a=1",
        go: &[(b"a", b"1")], go_rejected: false,
        py: &[(b"a", b"1")], nd: &[(b"a", b"1")], divergent: false },
    Case { name: "trailing_amp", q: b"a=1&",
        go: &[(b"a", b"1")], go_rejected: false,
        py: &[(b"a", b"1")], nd: &[(b"a", b"1")], divergent: false },
    Case { name: "empty_key", q: b"=v&a=1",
        go: &[(b"", b"v"), (b"a", b"1")], go_rejected: false,
        py: &[(b"", b"v"), (b"a", b"1")], nd: &[(b"", b"v"), (b"a", b"1")], divergent: false },
    Case { name: "plus_space", q: b"a=b+c",
        go: &[(b"a", b"b c")], go_rejected: false,
        py: &[(b"a", b"b c")], nd: &[(b"a", b"b c")], divergent: false },
    Case { name: "encoded_amp", q: b"a=1%26b=2",
        go: &[(b"a", b"1&b=2")], go_rejected: false,
        py: &[(b"a", b"1&b=2")], nd: &[(b"a", b"1&b=2")], divergent: false },
    Case { name: "encoded_semi", q: b"a=1%3Bb=2",
        go: &[(b"a", b"1;b=2")], go_rejected: false,
        py: &[(b"a", b"1;b=2")], nd: &[(b"a", b"1;b=2")], divergent: false },
    Case { name: "bracket_array", q: b"a[]=1&a[]=2",
        go: &[(b"a[]", b"1"), (b"a[]", b"2")], go_rejected: false,
        py: &[(b"a[]", b"1"), (b"a[]", b"2")], nd: &[(b"a[]", b"1"), (b"a[]", b"2")], divergent: false },
    Case { name: "semicolon_lead", q: b";a=1",
        go: &[], go_rejected: true,
        py: &[(b";a", b"1")], nd: &[(b";a", b"1")], divergent: true },
];

#[test]
fn presets_reproduce_reference_parsers() {
    for c in CASES {
        let g = parse(c.q, Policy::go());
        assert_eq!(pairs(&g), as_vecs(c.go), "go pairs for {}", c.name);
        assert_eq!(g.rejected_semicolon, c.go_rejected, "go rejected for {}", c.name);
        assert_eq!(pairs(&parse(c.q, Policy::python())), as_vecs(c.py), "python pairs for {}", c.name);
        assert_eq!(pairs(&parse(c.q, Policy::node())), as_vecs(c.nd), "node pairs for {}", c.name);
    }
    println!("presets: 16/16 cases reproduce Go/Python/Node reference parsers");
}

#[test]
fn detector_matches_divergence() {
    let mut flagged = 0;
    for c in CASES {
        // ground truth: running the three presets
        assert_eq!(diverges(c.q), c.divergent, "diverges() for {}", c.name);
        // fast heuristic agrees with ground truth on every case
        assert_eq!(!hazards(c.q).is_empty(), c.divergent, "hazards() vs diverges for {}", c.name);
        if c.divergent {
            flagged += 1;
        }
    }
    assert_eq!(flagged, 6, "expected 6 divergent cases");
    println!("detector: hazards() == diverges() on all 16 cases; 6 HPP-divergent flagged");
}

#[test]
fn hazard_classes() {
    // semicolon cases carry SemicolonSeparator; blank-drop cases carry BlankDrop
    assert_eq!(hazards(b"a=1;b=2"), vec![Hazard::SemicolonSeparator]);
    assert_eq!(hazards(b"a&b=2"), vec![Hazard::BlankDrop]);
    assert_eq!(hazards(b";a=1"), vec![Hazard::SemicolonSeparator]);
    // both axes at once
    assert_eq!(hazards(b"a;=&x"), vec![Hazard::SemicolonSeparator, Hazard::BlankDrop]);
    println!("hazard classes: SemicolonSeparator / BlankDrop classified correctly");
}
