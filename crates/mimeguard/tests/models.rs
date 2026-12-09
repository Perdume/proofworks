//! The Go and Python models, and the WHATWG parser, against the real
//! runtimes' output recorded in tests/data/oracle-record.tsv (Go 1.24
//! mime.ParseMediaType, CPython 3.13 email.message, Node util.MIMEType).
//! `make verify-full` re-runs the runtimes and diffs the record.

mod common;
use common::reference::{self, Quirk};
use common::*;
use mimeguard::{go, python};

#[test]
fn models_reproduce_the_recorded_runtimes() {
    let rec = read_record();
    let (mut go_bad, mut py_bad, mut node_bad, mut unmodeled) = (Vec::new(), Vec::new(), Vec::new(), 0);
    let mut node_differs = Vec::new();
    for r in &rec {
        let g = go_line(&go::parse_media_type(&r.input));
        if g != r.go {
            go_bad.push(format!("{}\n    model {g}\n    real  {}", esc(&r.input), r.go));
        }
        match py_line(&python::content_type(&r.input)) {
            Some(p) if p != r.py => py_bad.push(format!("{}\n    model {p}\n    real  {}", esc(&r.input), r.py)),
            Some(_) => {}
            None => unmodeled += 1,
        }
        // Node v22 util.MIMEType is WHATWG except for one step; the
        // record must match the reference parser with that quirk exactly.
        let node22 = match reference::parse_bytes(&r.input, Quirk::Node22) {
            Some(m) => format!("ok {}", esc(&reference::serialize(&m).chars().map(|c| c as u32 as u8).collect::<Vec<u8>>())),
            None => String::from("fail"),
        };
        if node22 != r.node {
            node_bad.push(format!("{}\n    reference+node22 {node22}\n    node             {}", esc(&r.input), r.node));
        }
        if whatwg_line(&r.input) != r.node {
            node_differs.push(esc(&r.input));
        }
    }
    for (name, bad) in [("Go", &go_bad), ("Python", &py_bad), ("Node", &node_bad)] {
        for b in bad.iter().take(15) {
            println!("{name} mismatch: {b}");
        }
    }
    for d in node_differs.iter().take(5) {
        println!("Node v22 util.MIMEType differs from WHATWG: {d}");
    }
    println!(
        "oracle record: {} values; Go model {}/{} exact, Python model {}/{} exact ({} unmodeled), Node util.MIMEType = WHATWG with the v22 quirk {}/{} exact, differs from WHATWG on {}",
        rec.len(),
        rec.len() - go_bad.len(),
        rec.len(),
        rec.len() - unmodeled - py_bad.len(),
        rec.len() - unmodeled,
        unmodeled,
        rec.len() - node_bad.len(),
        rec.len(),
        node_differs.len()
    );
    assert!(go_bad.is_empty() && py_bad.is_empty() && node_bad.is_empty());
    // Unmodeled only for RFC 2231 charsets in opaque codecs (corpus section F).
    assert!(unmodeled * 50 < rec.len(), "too many unmodeled values: {unmodeled}");
}
