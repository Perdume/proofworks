//! Hand-made files read through the command line tool, against reviewed output.
//!
//! `tests/data/hand/` holds the files research/xlslegacy/handmade.py writes (BIFF8 with
//! strings cut by CONTINUE records in every way, a bare BIFF stream, wrong BOUNDSHEET
//! offsets, XOR obfuscation, BIFF5 in CP949, a bank's euc-kr HTML export, Excel's own HTML
//! with classes and `<x:Name>`, UTF-16 HTML, Excel 2003 XML in UTF-8 and in euc-kr with the
//! 1904 date system) and two files LibreOffice protected with a password. handmade.py
//! `--check` compares the tool's output with values written by hand (`expect.json`); this
//! test keeps the whole output (`<file>.json`, or `exit N` and the message) from changing
//! unseen.
//!
//! `XLSLEGACY_BLESS=1 cargo test -p xlslegacy --test fixtures` rewrites the expected files
//! (run handmade.py --check and review the diff before committing).

use std::path::{Path, PathBuf};
use std::process::Command;

fn hand() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hand")
}

fn run(path: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_xlslegacy")).arg(path).arg("--json").output().unwrap();
    if out.status.success() {
        return String::from_utf8(out.stdout).unwrap();
    }
    let err = String::from_utf8(out.stderr).unwrap();
    let name = path.file_name().unwrap().to_str().unwrap();
    format!("exit {}\n{}", out.status.code().unwrap_or(-1), err.replace(path.to_str().unwrap(), name))
}

#[test]
fn golden() {
    let bless = std::env::var_os("XLSLEGACY_BLESS").is_some();
    let mut files: Vec<PathBuf> = std::fs::read_dir(hand())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_str().unwrap();
            !n.ends_with(".json")
        })
        .collect();
    files.sort();
    assert!(files.len() >= 12, "{} hand-made files", files.len());
    let mut failed = Vec::new();
    for f in &files {
        let got = run(f);
        let want_path = PathBuf::from(format!("{}.json", f.display()));
        if bless {
            std::fs::write(&want_path, &got).unwrap();
            continue;
        }
        let want = std::fs::read_to_string(&want_path).unwrap_or_default();
        if got != want {
            let line = got.lines().zip(want.lines()).position(|(a, b)| a != b).unwrap_or(0);
            failed.push(format!(
                "{}: output differs from {} at line {}:\n  got:  {}\n  want: {}",
                f.display(),
                want_path.display(),
                line + 1,
                got.lines().nth(line).unwrap_or(""),
                want.lines().nth(line).unwrap_or("")
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    println!("fixtures: {} hand-made files give their reviewed output", files.len());
}

/// The kinds the files are, as `--kind` prints them.
#[test]
fn kinds() {
    let want = [
        ("b5-korean.xls", "cfb"),
        ("bare-biff.xls", "biff"),
        ("bank-euckr.xls", "html"),
        ("excel-web.xls", "html"),
        ("utf16.xls", "html"),
        ("ss2003.xml", "xml2003"),
        ("lo-encrypted.xlsx", "cfb"),
    ];
    for (name, kind) in want {
        let out = Command::new(env!("CARGO_BIN_EXE_xlslegacy")).arg(hand().join(name)).arg("--kind").output().unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), kind, "{name}");
    }
}
