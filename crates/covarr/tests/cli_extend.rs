//! `covarr extend` end to end: a plain table in, a verified certificate out.

use covarr::array::Array;
use covarr::verify::verify_uniform;
use std::process::Command;

fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_covarr")).args(args).output().expect("run covarr");
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// OA(9; 2, 4, 3) as a plain table, plus a redundant row of don't-care
/// cells written `NA` and `-`.
const OA9: &str = "0 0 0 0\n0 1 1 2\n0 2 2 1\n1 0 1 1\n1 1 2 0\n1 2 0 2\n2 0 2 2\n2 1 0 1\n2 2 1 0\nNA 1 - NA\n";

fn temp(name: &str, text: &str) -> String {
    let dir = std::env::temp_dir().join(format!("covarr-cli-extend-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p.to_string_lossy().into_owned()
}

#[test]
fn extend_a_plain_table_gives_a_verified_certificate() {
    let path = temp("oa9.txt", OA9);
    let (ok, out, err) = run(&["extend", &path, "-t", "2", "--add", "2", "--seed", "7", "--quiet"]);
    assert!(ok, "{err}");
    let (a, t) = Array::parse_certificate(&out).expect("certificate");
    assert_eq!((t, a.cols()), (2, 6));
    assert!(verify_uniform(&a, t).ok());
    // Six ternary columns need at least 9 rows; the extension may add a few.
    assert!((9..=16).contains(&a.rows()), "{} rows", a.rows());
    // Same seed, same array.
    let (_, again, _) = run(&["extend", &path, "-t", "2", "--add", "2", "--seed", "7", "--quiet"]);
    assert_eq!(out, again);
}

#[test]
fn keep_only_appends_rows() {
    let path = temp("oa9_keep.txt", OA9);
    let (ok, out, err) = run(&["extend", &path, "-t", "2", "--keep", "--quiet"]);
    assert!(ok, "{err}");
    let (a, _) = Array::parse_certificate(&out).expect("certificate");
    assert_eq!(a.cols(), 5);
    let body: Vec<&str> = out.lines().filter(|l| !l.starts_with('#') && !l.starts_with("ca ")).collect();
    // Rows of up to 10 symbols are written without spaces.
    for (row, given) in body.iter().zip(OA9.lines().take(9)) {
        let given = given.replace(' ', "");
        assert!(row.starts_with(&given), "{row} does not start with {given}");
    }
}

#[test]
fn a_plain_table_needs_the_strength_and_a_bad_array_is_refused() {
    let path = temp("oa9_t.txt", OA9);
    let (ok, _, err) = run(&["extend", &path]);
    assert!(!ok && err.contains("-t"), "{err}");
    let bad = temp("bad.txt", "0 0\n1 1\n");
    let (ok, _, err) = run(&["extend", &bad, "-t", "2"]);
    assert!(!ok && err.contains("not a covering array"), "{err}");
}
