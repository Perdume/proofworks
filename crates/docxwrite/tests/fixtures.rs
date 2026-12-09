//! Recorded expected XML: the demo document written in each preset equals the
//! parts committed under tests/data/expected/<preset>/ byte for byte (review
//! a change to the output as a diff of those files). DOCXWRITE_RECORD=1
//! rewrites them.

use docxwrite::*;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

#[test]
fn demo_model_json_is_the_demo() {
    let path = dir().join("demo.json");
    if std::env::var_os("DOCXWRITE_RECORD").is_some() {
        std::fs::write(&path, json::to_json(&demo::demo())).unwrap();
    }
    let d = json::doc_from_json(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(d, demo::demo());
}

#[test]
fn demo_parts_equal_recorded_xml() {
    let record = std::env::var_os("DOCXWRITE_RECORD").is_some();
    let mut n = 0;
    for preset in ["basic", "report", "gongmun"] {
        let parts = write(&demo::demo(), &Options::preset(preset).unwrap());
        for p in &parts {
            let path = dir().join("expected").join(preset).join(&p.name);
            if record {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, &p.data).unwrap();
            }
            let want = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            if want != p.data {
                let (a, b) = (String::from_utf8_lossy(&p.data), String::from_utf8_lossy(&want));
                let i = a.bytes().zip(b.bytes()).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
                let lo = i.saturating_sub(80);
                panic!(
                    "{preset}/{} differs at byte {i}:\n got  …{}\n want …{}",
                    p.name,
                    a.get(lo..(i + 80).min(a.len())).unwrap_or(""),
                    b.get(lo..(i + 80).min(b.len())).unwrap_or("")
                );
            }
            n += 1;
        }
    }
    println!("fixtures: demo document in 3 presets, {n} parts equal the recorded XML byte for byte");
}
