//! The TOML reader agrees with Python's tomllib (research/neiscount/toml_oracle.py): on every
//! rules file and dictionary, and on 400 random documents of the accepted subset, some broken.

use neiscount::toml;

#[test]
fn rules_files_read_as_tomllib_reads_them() {
    let dump = include_str!("data/toml-rules.txt");
    let files = [
        ("2024.toml", include_str!("../rules/2024.toml")),
        ("2025.toml", include_str!("../rules/2025.toml")),
        ("2026.toml", include_str!("../rules/2026.toml")),
        ("universities.toml", include_str!("../rules/universities.toml")),
    ];
    let mut expected = std::collections::BTreeMap::new();
    let mut lines = dump.lines();
    while let Some(head) = lines.next() {
        let name = head.strip_prefix("== ").expect("dump header");
        expected.insert(name, lines.next().expect("dump body"));
    }
    assert_eq!(expected.len(), files.len(), "toml-rules.txt is stale: rerun research/neiscount/toml_oracle.py rules");
    for (name, src) in files {
        let v = toml::parse(src).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(v.to_json(), expected[name], "{name} reads differently from tomllib");
    }
    println!("oracle: {} rules files read exactly as tomllib reads them", files.len());
}

#[test]
fn random_documents_agree_with_tomllib() {
    let corpus = include_str!("data/toml-oracle.txt");
    let mut cases = 0;
    let mut errors = 0;
    for chunk in corpus.split("=== case ").skip(1) {
        let (_, rest) = chunk.split_once('\n').unwrap();
        let (src, expect) = rest.split_once("\n=== expect\n").unwrap();
        let expect = expect.trim_end_matches('\n');
        let got = match toml::parse(src) {
            Ok(v) => v.to_json(),
            Err(_) => "error".to_string(),
        };
        assert_eq!(got, expect, "case {cases}:\n{src}");
        cases += 1;
        if expect == "error" {
            errors += 1;
        }
    }
    assert_eq!(cases, 400);
    println!("oracle: {cases} random TOML documents agree with tomllib ({errors} rejected by both)");
}
