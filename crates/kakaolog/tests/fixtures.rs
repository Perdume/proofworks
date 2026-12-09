//! Synthetic fixtures, one per format plus pasted-chat and UTF-16 copies:
//! the reader's table must equal the reviewed table next to each file
//! (`<name>.expected.tsv`). KAKAOLOG_FIXTURES_WRITE=1 rewrites the tables.

mod common;

use kakaolog::{Format, parse};
use std::path::Path;

#[test]
fn fixtures_match_expected_tables() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let write = std::env::var("KAKAOLOG_FIXTURES_WRITE").is_ok();
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.file_name().into_string().unwrap()))
        .filter(|n| n.ends_with(".txt") || n.ends_with(".csv"))
        .collect();
    names.sort();
    let mut formats = std::collections::BTreeSet::new();
    let (mut msgs, mut marked) = (0, 0);
    for n in &names {
        let bytes = std::fs::read(dir.join(n)).unwrap();
        let chat = parse(&bytes);
        let stem = n.rsplit_once('.').unwrap().0;
        let fmt_id = stem
            .split("-pasted")
            .next()
            .unwrap()
            .split("-utf16")
            .next()
            .unwrap();
        assert_eq!(
            chat.format.id(),
            fmt_id,
            "{n}: detected {}",
            chat.format.id()
        );
        formats.insert(chat.format);
        let tsv = chat.to_tsv();
        let exp_path = dir.join(format!("{stem}.expected.tsv"));
        if write {
            std::fs::write(&exp_path, &tsv).unwrap();
        }
        let want = std::fs::read_to_string(&exp_path).unwrap_or_default();
        assert_eq!(tsv, want, "{n}: table differs from {stem}.expected.tsv");
        assert!(common::json_ok(&chat.to_json()), "{n}: invalid JSON");
        // Clean fixtures carry at most the name mark on a first message;
        // the pasted ones mark every pasted line.
        if !stem.contains("pasted") {
            for m in &chat.messages {
                assert!(
                    m.doubt.is_none_or(|d| d == kakaolog::Reason::NAME),
                    "{n} line {}: {:?}",
                    m.line_no,
                    m.doubt
                );
            }
        }
        msgs += chat.messages.len();
        marked += chat.doubtful();
    }
    assert_eq!(formats.len(), Format::ALL.len(), "a format has no fixture");
    println!(
        "fixtures: {} files in {} formats, {msgs} messages match the reviewed tables ({marked} marked as possibly pasted)",
        names.len(),
        formats.len()
    );
}
