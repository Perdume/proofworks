//! The tokenizer agrees with expat (XML 1.0 + Namespaces, namespace processing on)
//! on 50,000 generated documents, a third of them corrupted: same verdict, and for
//! well-formed ones the same elements, namespace URIs, attributes and text.
//! The record comes from research/ooxmlscan/expat_oracle.py (verify-full re-runs it).
#[path = "support/xmlgen.rs"]
mod xmlgen;

const DOCS: u64 = 50_000;
const CHUNK: u64 = 500;

#[test]
fn matches_expat_record() {
    let record = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/expat-record.tsv")).unwrap();
    let want: Vec<&str> = record.lines().filter(|l| !l.starts_with('#')).collect();
    let mut got = Vec::new();
    let mut ok_total = 0;
    for c in 0..DOCS / CHUNK {
        let canon: Vec<String> = (c * CHUNK..(c + 1) * CHUNK).map(|i| xmlgen::canonical(&xmlgen::doc(i))).collect();
        let ok = canon.iter().filter(|s| *s != "ERR").count();
        ok_total += ok;
        let h = xmlgen::fnv(canon.join("\0").as_bytes());
        got.push(format!("{c}\t{ok}\t{h:016x}"));
    }
    let bad: Vec<usize> =
        (0..want.len().max(got.len())).filter(|&i| want.get(i).map(|s| s.to_string()) != got.get(i).cloned()).collect();
    println!(
        "expat differential: {DOCS} documents ({ok_total} well-formed), {} of {} chunks differ from expat",
        bad.len(),
        got.len()
    );
    assert!(
        bad.is_empty(),
        "chunks {:?} differ; run make verify-full for per-document diffs",
        &bad[..bad.len().min(10)]
    );
}
