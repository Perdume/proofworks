//! Whole documents: correct ones raise nothing; messy drafts become the
//! committed golden text, which then raises nothing fixable.
use gongmun::{Options, check, fix_all};
use std::path::Path;

#[test]
fn documents() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/docs");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let (mut clean, mut messy, mut fixes) = (0, 0, 0);
    for name in &names {
        if name.ends_with(".fixed.txt") {
            continue;
        }
        let text = std::fs::read_to_string(dir.join(name)).unwrap();
        let found = check(&text, &Options::default());
        if name.starts_with("clean-") {
            assert!(found.is_empty(), "{name}: false alarms {found:#?}");
            clean += 1;
        } else if name.starts_with("messy-") {
            let golden =
                std::fs::read_to_string(dir.join(name.replace(".txt", ".fixed.txt"))).unwrap();
            let fixed = fix_all(&text, &[]);
            assert_eq!(
                fixed, golden,
                "{name}: fixed text differs from the golden file"
            );
            let left: Vec<_> = check(&fixed, &Options::default())
                .into_iter()
                .filter(|f| f.fix.is_some())
                .collect();
            assert!(left.is_empty(), "{name}: {left:#?}");
            fixes += found.iter().filter(|f| f.fix.is_some()).count();
            messy += 1;
        }
    }
    assert!(clean >= 2 && messy >= 3);
    println!(
        "documents: {clean} correct documents with 0 findings; {messy} drafts ({fixes} fixes) match their golden text"
    );
}
