//! vcardkit against Python's vobject 0.9.12 (research/vcardkit/oracle.py).
//!
//! The quick test compares vcardkit's reading of the committed corpus (the
//! exporter fixtures, 24 files Python wrote — vobject's vCard 3.0 and a vCard
//! 2.1 writer whose quoted-printable soft breaks cut characters — and 24
//! vcardkit wrote in 2.1, 3.0 and 4.0) with the lines vobject printed for the
//! same files (tests/data/oracle/python.tsv). research/vcardkit/compare.sh
//! re-runs vobject on that corpus and on fresh random files from both
//! writers, through the two env hooks below.
mod common;

use common::*;

fn corpus() -> Vec<std::path::PathBuf> {
    let mut v = files_in(&data("export"), "vcf");
    v.extend(files_in(&data("oracle"), "vcf"));
    v.sort_by_key(|p| p.file_name().map(|n| n.to_os_string()));
    v
}

fn lines_for(paths: &[std::path::PathBuf]) -> Vec<String> {
    let mut out = Vec::new();
    for p in paths {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let r = vcardkit::read(&std::fs::read(p).unwrap());
        out.extend(report_lines(&name, &r));
    }
    out
}

#[test]
fn committed_corpus_reads_as_python_vobject_reads_it() {
    let files = corpus();
    assert!(files.len() >= 50, "corpus has {} files", files.len());
    let ours = lines_for(&files);
    let want = std::fs::read_to_string(data("oracle/python.tsv")).unwrap();
    let want: Vec<&str> = want.lines().collect();
    let mut diffs = 0;
    for (i, (a, b)) in ours.iter().zip(want.iter()).enumerate() {
        if a != b {
            diffs += 1;
            if diffs <= 5 {
                eprintln!("line {}:\n  vcardkit: {a}\n  python:   {b}", i + 1);
            }
        }
    }
    assert_eq!(ours.len(), want.len(), "contact count differs");
    assert_eq!(diffs, 0, "{diffs} contacts read differently");
    let versions = |v: &str| ours.iter().filter(|l| l.split('\t').nth(1) == Some(v)).count();
    println!(
        "oracle: {} contacts in {} files (vCard 2.1: {}, 3.0: {}, 4.0: {}) read as Python vobject 0.9.12 reads them",
        ours.len(),
        files.len(),
        versions("2.1"),
        versions("3.0"),
        versions("4.0")
    );
}

/// `VCARDKIT_ORACLE_READ=DIR VCARDKIT_ORACLE_OUT=FILE`: vcardkit's lines for
/// every .vcf in DIR (sorted by name), for compare.sh. Without them, nothing.
#[test]
fn env_read_dir() {
    let (Ok(dir), Ok(out)) = (std::env::var("VCARDKIT_ORACLE_READ"), std::env::var("VCARDKIT_ORACLE_OUT")) else {
        return;
    };
    let files = files_in(std::path::Path::new(&dir), "vcf");
    let lines = lines_for(&files);
    std::fs::write(&out, lines.join("\n") + if lines.is_empty() { "" } else { "\n" }).unwrap();
    println!("oracle: wrote {} contact lines for {} files to {out}", lines.len(), files.len());
}

/// `VCARDKIT_GEN_DIR=DIR VCARDKIT_GEN_N=N VCARDKIT_SEED=S`: N random files
/// written by vcardkit as DIR/vk-S-NNN.vcf.
#[test]
fn env_write_dir() {
    let Ok(dir) = std::env::var("VCARDKIT_GEN_DIR") else { return };
    let n: usize = std::env::var("VCARDKIT_GEN_N").ok().and_then(|v| v.parse().ok()).unwrap_or(100);
    let seed: u64 = std::env::var("VCARDKIT_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    std::fs::create_dir_all(&dir).unwrap();
    let mut rng = Rng(seed);
    for i in 0..n {
        let cards = cards(&mut rng, i);
        let vcf = vcardkit::write(&cards).unwrap();
        std::fs::write(std::path::Path::new(&dir).join(format!("vk-{seed}-{i:03}.vcf")), vcf).unwrap();
    }
    println!("oracle: wrote {n} vcardkit files (seed {seed}) to {dir}");
}
