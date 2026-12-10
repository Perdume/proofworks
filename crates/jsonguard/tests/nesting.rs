//! Deep nesting: the detector's line is where Go, Python and Node stop reading
//! the same documents.
//!
//! `tests/data/nesting-record.tsv` is what the three parsers did with documents
//! of five shapes at ten depths, and the first depth each of them refused
//! (research/round17/json: `nesting_py.py`, `nesting_go.go`, `nesting_node.js`,
//! put side by side by `compare.py`; `make verify-full` re-derives it). The
//! documents are built again here, and the record carries their length and
//! FNV-1a so that this builder and the probes' cannot drift apart unnoticed.

use jsonguard::{hazards, is_divergent, nesting, parse, Hazard, MAX_DEPTH, NESTING_ALL_READ};

const RECORD: &str = include_str!("data/nesting-record.tsv");

/// `depth` arrays and objects inside one another, around `1` (or around
/// nothing, in `arrays-empty`).
fn document(shape: &str, depth: usize) -> Vec<u8> {
    let is_array = |level: usize| match shape {
        "arrays" | "arrays-empty" => true,
        "objects" => false,
        "array-first" => level % 2 == 0,
        "object-first" => level % 2 == 1,
        other => panic!("unknown shape {other}"),
    };
    let mut doc = Vec::new();
    for level in 0..depth {
        doc.extend_from_slice(if is_array(level) { b"[" } else { b"{\"a\":" });
    }
    if shape != "arrays-empty" {
        doc.push(b'1');
    }
    for level in (0..depth).rev() {
        doc.push(if is_array(level) { b']' } else { b'}' });
    }
    doc
}

fn fnv1a(data: &[u8]) -> u32 {
    data.iter().fold(0x811C_9DC5u32, |h, &b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

fn rows(kind: &str) -> Vec<Vec<&'static str>> {
    RECORD.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').collect::<Vec<_>>()).filter(|f| f[0] == kind).collect()
}

#[test]
fn deep_nesting_is_a_hazard_exactly_where_the_three_parsers_part() {
    let points = rows("point");
    assert_eq!(points.len(), 50, "five shapes at ten depths");
    let (mut parted, mut deepest_all_read, mut shallowest_parted) = (0, 0, usize::MAX);
    for f in &points {
        let [_, shape, depth, len, fnv, go, python, node] = f[..] else { panic!("a point has 8 fields: {f:?}") };
        let depth: usize = depth.parse().unwrap();
        let doc = document(shape, depth);
        assert_eq!((doc.len(), format!("{:08x}", fnv1a(&doc))), (len.parse().unwrap(), fnv.to_string()), "{shape} {depth}: not the probes' document");
        for answer in [go, python, node] {
            assert!(answer == "read" || answer == "refused", "{f:?}");
        }
        // A refusal is one answer, as in tests/oracle.rs: the parsers part when
        // some read the document and some do not.
        let part = !(go == python && python == node);
        assert_eq!(hazards(&doc), if part { vec![Hazard::DeepNesting] } else { vec![] }, "{shape} {depth}: Go {go}, Python {python}, Node {node}");
        assert_eq!(is_divergent(&doc), part);
        assert_eq!(nesting(&doc), depth, "{shape}");
        assert_eq!(parse(&doc).is_ok(), depth <= MAX_DEPTH, "{shape} {depth}: the strict parser's own cap");
        if part {
            parted += 1;
            shallowest_parted = shallowest_parted.min(depth);
        } else {
            assert!(go == "read", "{shape} {depth}: refused by all three is not in the record");
            deepest_all_read = deepest_all_read.max(depth);
        }
    }
    assert_eq!((deepest_all_read, shallowest_parted), (NESTING_ALL_READ, NESTING_ALL_READ + 1));
    println!(
        "nesting: {} recorded documents: DeepNesting on exactly the {parted} that Go, Python and Node do not all read (deeper than {NESTING_ALL_READ} levels)",
        points.len()
    );
}

/// The numbers the documentation gives are the recorded ones: Python refuses
/// from 9,999 levels, Go from 10,001, Node none of the documents tried.
#[test]
fn the_documented_limits_are_the_recorded_ones() {
    let limits = rows("limit");
    assert_eq!(limits.len(), 5, "one for each shape");
    for f in &limits {
        let [_, shape, go, python, node] = f[..] else { panic!("a limit has 5 fields: {f:?}") };
        assert_eq!((go, python, node), ("10001", "9999", "none"), "{shape}");
        assert_eq!(python.parse::<usize>().unwrap(), NESTING_ALL_READ + 1);
    }
    assert!(RECORD.contains("none up to 1048576"));
    println!("nesting: Python refuses from 9999 levels, Go from 10001, Node read 1048576; the same for 5 shapes");
}

/// The line is about depth alone: what else is in the document is found on
/// either side of it, and a document is no deeper for being long.
#[test]
fn the_line_is_the_depth_and_nothing_else() {
    let around = |depth: usize, inside: &str| ["[".repeat(depth), inside.to_string(), "]".repeat(depth)].concat().into_bytes();
    assert_eq!(hazards(&around(NESTING_ALL_READ, "1e999")), [Hazard::Overflow]);
    assert_eq!(hazards(&around(NESTING_ALL_READ + 1, "1e999")), [Hazard::Overflow, Hazard::DeepNesting]);
    assert_eq!(hazards(&around(NESTING_ALL_READ + 1, "-0, NaN")), [Hazard::NanInfinityLiteral, Hazard::NegativeZero, Hazard::DeepNesting]);
    // many arrays one after another, each at the line: no deeper than one of them
    let one = String::from_utf8(around(NESTING_ALL_READ - 1, "")).unwrap();
    let many = format!("[{one},{one},{one}]");
    assert_eq!(nesting(many.as_bytes()), NESTING_ALL_READ);
    assert!(hazards(many.as_bytes()).is_empty());
    // brackets inside a string are text
    let text = format!("[\"{}\"]", "[".repeat(3 * NESTING_ALL_READ));
    assert_eq!(nesting(text.as_bytes()), 1);
    assert!(hazards(text.as_bytes()).is_empty());
    for (doc, depth) in [("1", 0), ("\"x\"", 0), ("", 0), ("[]", 1), ("{}", 1), ("[{}]", 2), ("[[],[[]],[]]", 3), ("{\"a\":{\"b\":[1,{\"c\":[]}]}}", 5)] {
        assert_eq!(nesting(doc.as_bytes()), depth, "{doc}");
    }
}
