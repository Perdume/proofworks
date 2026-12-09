//! LENIENCY.md is the output of `b64strict matrix`, and every probe in it is part of the
//! recorded oracle corpus, so the table states what the real runtimes do.
#[test]
fn leniency_md_is_current() {
    let want = b64strict::lint::leniency_markdown();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/LENIENCY.md");
    if std::env::var("B64STRICT_BLESS").is_ok_and(|v| v == "1") {
        std::fs::write(path, &want).unwrap();
    }
    let got = std::fs::read_to_string(path).unwrap_or_default();
    assert!(got == want, "LENIENCY.md is stale: run B64STRICT_BLESS=1 cargo test -p b64strict --test doc");
    println!(
        "doc: LENIENCY.md matches the models ({} decoders x {} probes)",
        b64strict::model::Model::ALL.len(),
        b64strict::lint::PROBES.len()
    );
}
