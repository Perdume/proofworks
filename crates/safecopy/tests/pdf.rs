//! The P33 trap and correct PDFs (research/safecopy/mk_pdfs.py): every trap
//! gives P33's kind, every correct file gives nothing, and no report carries
//! the hidden digits.
use safecopy::pdfcheck;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/pdf")
}

fn verdicts() -> Vec<(String, bool, Vec<String>)> {
    std::fs::read_to_string(dir().join("verdicts.tsv"))
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            let kinds = if c[2] == "-" { Vec::new() } else { c[2].split(';').map(String::from).collect() };
            (c[0].to_string(), c[1] == "trap", kinds)
        })
        .collect()
}

#[test]
fn p33_traps_alarm_and_correct_files_pass() {
    let v = verdicts();
    assert_eq!(v.len(), 14);
    let (mut traps, mut oks) = (0, 0);
    for (name, trap, kinds) in &v {
        let pdf = std::fs::read(dir().join(format!("{name}.pdf"))).unwrap();
        let r = pdfcheck::inspect(&pdf, &[]).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut got: Vec<String> =
            r.pages.iter().flat_map(|p| p.left.iter()).chain(r.old.iter()).map(|l| pdfcheck::kind_id(l.f.kind).to_string()).collect();
        got.sort();
        got.dedup();
        let json = r.to_json();
        println!(
            "{name}: {got:?} {}",
            r.pages
                .iter()
                .flat_map(|p| p.left.iter())
                .chain(r.old.iter())
                .map(|l| format!("{}/{:?}/{:?}", l.f.glyphs, l.f.tier, l.what))
                .collect::<Vec<_>>()
                .join(" ")
        );
        assert_eq!(&got, kinds, "{name}: {json}");
        assert!(!json.contains("1234567") && !json.contains("GILDONG"), "{name}: the report carries text");
        if *trap { traps += 1 } else { oks += 1 }
    }
    println!("pdf: {traps} P33 traps found as P33 finds them, {oks} correct files quiet, no text in any report");
}
