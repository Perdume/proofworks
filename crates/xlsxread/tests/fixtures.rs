//! Fixtures read through the command line tool, against reviewed output.
//!
//! - `tests/data/*.xlsx` (hand-written packages from research/xlsxread/handmade.py, and the
//!   sheetform thread's hand-made workbook): `xlsxread --json` equals `<name>.json`.
//! - `tests/data/oracle/{a,b}/*.xlsx` (openpyxl workbooks and LibreOffice's re-saves of
//!   them): the output hashes to `oracle/digests.tsv`, recorded when research/xlsxread/
//!   oracle.py found every value equal to openpyxl's or a known difference.
//!
//! `XLSXREAD_BLESS=1 cargo test -p xlsxread --test fixtures` rewrites the expected files
//! (review the diff before committing).

use std::path::{Path, PathBuf};
use std::process::Command;

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn json(path: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_xlsxread")).arg(path).arg("--json").output().unwrap();
    assert!(out.status.success(), "{}: {}", path.display(), String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn fnv64(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

fn xlsx_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "xlsx"))
        .collect();
    v.sort();
    v
}

#[test]
fn golden() {
    let bless = std::env::var_os("XLSXREAD_BLESS").is_some();
    let files = xlsx_in(&data());
    assert!(files.len() >= 6);
    for f in &files {
        let got = json(f);
        let want_path = f.with_extension("json");
        if bless {
            std::fs::write(&want_path, &got).unwrap();
            continue;
        }
        let want = std::fs::read_to_string(&want_path).unwrap_or_default();
        if got != want {
            let line = got.lines().zip(want.lines()).position(|(a, b)| a != b).unwrap_or(0);
            panic!(
                "{}: output differs from {} at line {}:\n  got:  {}\n  want: {}",
                f.display(),
                want_path.display(),
                line + 1,
                got.lines().nth(line).unwrap_or(""),
                want.lines().nth(line).unwrap_or("")
            );
        }
    }
    println!("fixtures: {} workbooks equal to their reviewed JSON", files.len());
}

#[test]
fn oracle_digests() {
    let bless = std::env::var_os("XLSXREAD_BLESS").is_some();
    let dir = data().join("oracle");
    let mut lines = Vec::new();
    for sub in ["a", "b"] {
        for f in xlsx_in(&dir.join(sub)) {
            let name = format!("{sub}/{}", f.file_name().unwrap().to_string_lossy());
            lines.push(format!("{name}\t{:016x}", fnv64(&json(&f))));
        }
    }
    let got = lines.join("\n") + "\n";
    let path = dir.join("digests.tsv");
    if bless {
        std::fs::write(&path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).unwrap();
    for (g, w) in got.lines().zip(want.lines()) {
        assert_eq!(g, w, "xlsxread's output for this workbook changed since the oracle run (FNV-1a 64 of --json)");
    }
    assert_eq!(got.lines().count(), want.lines().count());
    println!("fixtures: {} oracle workbooks hash to the recorded output", lines.len());
}
