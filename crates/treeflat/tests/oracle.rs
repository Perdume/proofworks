//! treeflat against two other readers: research/treeflat/oracle.py (Python's
//! `json` and `xml.etree`, the spec read independently; its output on the
//! committed corpus is tests/data/oracle/python.txt) and jsonguard (every
//! number and string of every JSON document both read).
mod common;

use common::{Rng, answer, answers_in, data, dump_dir};
use jsonguard::Value;
use treeflat::Node;

#[test]
fn committed_corpus_reads_as_python_read_it() {
    let want =
        std::fs::read_to_string(data("oracle/python.txt")).expect("tests/data/oracle/python.txt (make fixtures)");
    let got = dump_dir(&data("answers")) + &dump_dir(&data("oracle"));
    let (w, g): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    let mut file = "";
    for (i, (a, b)) in w.iter().zip(&g).enumerate() {
        if let Some(f) = a.strip_prefix("=== ") {
            file = f;
        }
        assert_eq!(b, a, "{file}: line {} differs from Python's reading (python.txt, then treeflat)", i + 1);
    }
    assert_eq!(g.len(), w.len(), "treeflat printed {} lines, Python {}", g.len(), w.len());
    let files = w.iter().filter(|l| l.starts_with("=== ")).count();
    let read = files - w.iter().filter(|l| **l == "!error").count();
    let rows = w.iter().filter(|l| l.starts_with("row\t")).count();
    let cells: usize = w.iter().filter(|l| l.starts_with("row\t")).map(|l| l.matches('\t').count()).sum();
    println!(
        "oracle: {files} committed answers ({read} read, {} refused by both) give the same tables as Python json + ElementTree: {rows} rows, {cells} cells in three array modes",
        files - read
    );
}

/// TREEFLAT_ORACLE_READ=DIR TREEFLAT_ORACLE_OUT=FILE: the dump of every file
/// in DIR (research/treeflat/compare.sh).
#[test]
fn env_read_dir() {
    let (Ok(dir), Ok(out)) = (std::env::var("TREEFLAT_ORACLE_READ"), std::env::var("TREEFLAT_ORACLE_OUT")) else {
        return;
    };
    std::fs::write(out, dump_dir(std::path::Path::new(&dir))).unwrap();
}

/// TREEFLAT_GEN_DIR=DIR TREEFLAT_GEN_N=N TREEFLAT_SEED=S: N answers from this
/// crate's generator (compare.sh reads them with both readers).
#[test]
fn env_write_dir() {
    let Ok(dir) = std::env::var("TREEFLAT_GEN_DIR") else { return };
    let n: usize = std::env::var("TREEFLAT_GEN_N").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
    let seed: u64 = std::env::var("TREEFLAT_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let mut rng = Rng(seed ^ 0x7472_6565);
    for i in 0..n {
        let (json, text) = answer(&mut rng);
        let name = format!("rs-{i:04}.{}", if json { "json" } else { "xml" });
        let mut bytes = text.into_bytes();
        if rng.chance(50) {
            bytes.splice(0..0, [0xEF, 0xBB, 0xBF]);
        }
        std::fs::write(std::path::Path::new(&dir).join(name), bytes).unwrap();
    }
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Walks both trees; counts numbers and strings.
fn same(a: &Value, b: &Node, counts: &mut (usize, usize)) -> Result<(), String> {
    match (a, b) {
        (Value::Null, Node::Null) => Ok(()),
        (Value::Bool(x), Node::Bool(y)) if x == y => Ok(()),
        (Value::Number(n), Node::Num(t)) => {
            counts.0 += 1;
            if n.raw == *t { Ok(()) } else { Err(format!("number {} read as {t}", n.raw)) }
        }
        (Value::String(u), Node::Str(s)) => {
            counts.1 += 1;
            if *u == units(s) { Ok(()) } else { Err(format!("string {s:?} differs")) }
        }
        (Value::Array(xs), Node::Arr(ys)) if xs.len() == ys.len() => {
            xs.iter().zip(ys).try_for_each(|(x, y)| same(x, y, counts))
        }
        (Value::Object(xs), Node::Obj(ys)) if xs.len() == ys.len() => {
            xs.iter().zip(ys).try_for_each(|((k, x), (l, y))| {
                counts.1 += 1;
                if *k != units(l) {
                    return Err(format!("key {l:?} differs"));
                }
                same(x, y, counts)
            })
        }
        _ => Err(format!("{a:?} read as {b:?}")),
    }
}

#[test]
fn every_number_and_string_matches_jsonguard() {
    let mut docs: Vec<(String, Vec<u8>)> = Vec::new();
    for dir in ["answers", "edge", "oracle", "pages"] {
        for p in answers_in(dir) {
            docs.push((p.display().to_string(), std::fs::read(&p).unwrap()));
        }
    }
    let mut rng = Rng(77);
    for i in 0..3000 {
        let (json, text) = answer(&mut rng);
        if json {
            docs.push((format!("generated #{i}"), text.into_bytes()));
        }
    }
    let (mut read, mut counts) = (0, (0, 0));
    for (name, b) in &docs {
        // jsonguard reads UTF-8 without BOM: give it what treeflat decoded.
        let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(b);
        let Ok(v) = jsonguard::parse(b) else { continue };
        let doc = treeflat::parse(b);
        if doc.findings.iter().any(|f| f.check == treeflat::Check::LoneSurrogate) {
            // jsonguard keeps a lone surrogate; treeflat writes U+FFFD and says so.
            continue;
        }
        let root =
            doc.root.unwrap_or_else(|| panic!("{name}: jsonguard reads it, treeflat does not: {:?}", doc.findings));
        if let Err(e) = same(&v, &root, &mut counts) {
            panic!("{name}: {e}");
        }
        read += 1;
    }
    assert!(read > 1000 && counts.0 > 1000, "too few documents compared ({read})");
    println!(
        "oracle: jsonguard and treeflat read {read} JSON documents alike: {} numbers with the same text, {} strings and keys",
        counts.0, counts.1
    );
}
