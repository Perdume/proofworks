//! icskit against Python's icalendar 7.3.3 (research/icskit/oracle.py).
//!
//! The quick test compares icskit's reading of the committed corpus (the
//! exporter fixtures, 24 calendars icalendar wrote and 24 icskit wrote) with
//! the lines icalendar printed for the same files (tests/data/oracle/python.tsv).
//! research/icskit/compare.sh re-runs icalendar on that corpus and on fresh
//! random calendars from both writers, through the two env hooks below.
mod common;

use common::*;

fn corpus() -> Vec<std::path::PathBuf> {
    let mut v = files_in(&data("export"), "ics");
    v.extend(files_in(&data("oracle"), "ics"));
    v.sort_by_key(|p| p.file_name().map(|n| n.to_os_string()));
    v
}

fn lines_for(paths: &[std::path::PathBuf]) -> Vec<String> {
    let mut out = Vec::new();
    for p in paths {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let r = icskit::read(&std::fs::read(p).unwrap());
        out.extend(report_lines(&name, &r));
    }
    out
}

#[test]
fn committed_corpus_reads_as_python_icalendar_reads_it() {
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
                eprintln!("line {}:\n  icskit: {a}\n  python: {b}", i + 1);
            }
        }
    }
    assert_eq!(ours.len(), want.len(), "event count differs");
    assert_eq!(diffs, 0, "{diffs} events read differently");
    println!("oracle: {} events in {} files read as Python icalendar 7.3.3 reads them", ours.len(), files.len());
}

/// `ICSKIT_ORACLE_READ=DIR ICSKIT_ORACLE_OUT=FILE`: icskit's lines for every
/// .ics in DIR (sorted by name), for compare.sh. Without them, nothing.
#[test]
fn env_read_dir() {
    let (Ok(dir), Ok(out)) = (std::env::var("ICSKIT_ORACLE_READ"), std::env::var("ICSKIT_ORACLE_OUT")) else { return };
    let files = files_in(std::path::Path::new(&dir), "ics");
    let lines = lines_for(&files);
    std::fs::write(&out, lines.join("\n") + if lines.is_empty() { "" } else { "\n" }).unwrap();
    println!("oracle: wrote {} event lines for {} files to {out}", lines.len(), files.len());
}

/// `ICSKIT_GEN_DIR=DIR ICSKIT_GEN_N=N ICSKIT_SEED=S`: N random calendars
/// written by icskit as DIR/ik-S-NNN.ics.
#[test]
fn env_write_dir() {
    let Ok(dir) = std::env::var("ICSKIT_GEN_DIR") else { return };
    let n: usize = std::env::var("ICSKIT_GEN_N").ok().and_then(|v| v.parse().ok()).unwrap_or(100);
    let seed: u64 = std::env::var("ICSKIT_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    std::fs::create_dir_all(&dir).unwrap();
    let mut rng = Rng(seed);
    for i in 0..n {
        let cal = calendar(&mut rng, i);
        let ics = icskit::write(&cal).unwrap();
        std::fs::write(std::path::Path::new(&dir).join(format!("ik-{seed}-{i:03}.ics")), ics).unwrap();
    }
    println!("oracle: wrote {n} icskit calendars (seed {seed}) to {dir}");
}
