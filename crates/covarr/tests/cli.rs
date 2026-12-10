//! `covarr check` and `covarr gen --seeds` messages: missing tuples, rows
//! that break a constraint or leave a cell empty, and seed rows, all named by
//! their line in the file.
use std::path::PathBuf;
use std::process::Command;

const MODEL: &str = "# pages\nBrowser: Chrome, Firefox, Safari\nOS: Windows, macOS, iOS\nLocale: en, ko\n\nIF [Browser] = \"Safari\" THEN [OS] <> \"Windows\";\nIF [OS] = \"iOS\" THEN [Browser] = \"Safari\";\n";

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("covarr-cli-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("m.model"), MODEL).unwrap();
    d
}

fn run(d: &PathBuf, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_covarr")).args(args).current_dir(d).output().unwrap();
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

#[test]
fn check_lists_bad_rows_and_missing_tuples() {
    let d = dir("check");
    std::fs::write(d.join("t.tsv"), "Browser\tOS\tLocale\nChrome\tWindows\ten\n\nSafari\tWindows\tko\nFirefox\tmacOS\t\n").unwrap();
    let (code, out, _) = run(&d, &["check", "m.model", "t.tsv", "--missing", "3"]);
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "3 rows: 1 violate constraints, 1 incomplete; 15 of 18 required 2-way tuples missing (lower bound 6 rows)");
    assert_eq!(lines[1], "t.tsv: line 4: not counted: breaks m.model line 6: IF [Browser] = \"Safari\" THEN [OS] <> \"Windows\";");
    assert_eq!(lines[2], "t.tsv: line 5: not counted: no value for Locale");
    // Only line 2 counts (line 4 breaks a constraint, line 5 is incomplete). By hand:
    // Browser x OS 9 - 3 excluded - Chrome/Windows; Browser x Locale 6 - 1; OS x Locale 6 - 1.
    assert_eq!(lines[3], "missing: Browser=Chrome, OS=macOS");
    assert_eq!(lines[4], "missing: Browser=Firefox, OS=Windows");
    assert_eq!(lines[6], "... 12 more (--missing all lists every one)");
    let (_, all, _) = run(&d, &["check", "m.model", "t.tsv", "--missing", "all"]);
    assert_eq!(all.lines().filter(|l| l.starts_with("missing: ")).count(), 15);
    // Without --missing: one example, as before.
    let (_, one, _) = run(&d, &["check", "m.model", "t.tsv"]);
    assert_eq!(one.lines().last().unwrap(), "e.g. missing: Browser=Chrome, OS=macOS");
}

#[test]
fn seed_errors_name_the_line() {
    let d = dir("seeds");
    std::fs::write(d.join("full.tsv"), "Browser\tOS\tLocale\nChrome\tWindows\ten\nSafari\tWindows\tko\n").unwrap();
    let (code, _, err) = run(&d, &["gen", "m.model", "--seeds", "full.tsv", "--quiet"]);
    assert_eq!(code, 2);
    assert_eq!(err, "covarr: full.tsv: line 3: seed row breaks m.model line 6: IF [Browser] = \"Safari\" THEN [OS] <> \"Windows\";\n");
    std::fs::write(d.join("partial.tsv"), "Browser\tOS\nChrome\t\n\nFirefox\tiOS\n").unwrap();
    let (code, _, err) = run(&d, &["gen", "m.model", "--seeds", "partial.tsv", "--quiet"]);
    assert_eq!(code, 2);
    assert_eq!(err, "covarr: partial.tsv: line 4: seed row cannot be completed under the constraints\n");
    // Valid seeds stay first and the result covers everything.
    std::fs::write(d.join("ok.tsv"), "Browser\tOS\tLocale\nChrome\tWindows\ten\nSafari\tiOS\t\n").unwrap();
    let (code, out, _) = run(&d, &["gen", "m.model", "--seeds", "ok.tsv", "--quiet", "--moves", "20000"]);
    assert_eq!(code, 0);
    let rows: Vec<&str> = out.lines().collect();
    assert_eq!(rows[1], "Chrome\tWindows\ten");
    assert!(rows[2].starts_with("Safari\tiOS\t"));
    std::fs::write(d.join("gen.tsv"), &out).unwrap();
    let (code, out, _) = run(&d, &["check", "m.model", "gen.tsv"]);
    assert_eq!(code, 0, "{out}");
}

#[test]
fn warns_about_values_that_are_never_tested() {
    let d = dir("warn");
    // "Linux" is a typo for a value OS does not have, and it locks Firefox out.
    let model = format!("{MODEL}IF [Browser] = \"Firefox\" THEN [OS] = \"Linux\";\n");
    std::fs::write(d.join("w.model"), model).unwrap();
    let (code, out, err) = run(&d, &["gen", "w.model", "--quiet", "--moves", "20000"]);
    assert_eq!(code, 0);
    assert_eq!(
        err,
        "covarr: warning: w.model line 8: \"Linux\" is not a value of [OS]\n\
         covarr: warning: w.model: no row that satisfies the constraints can have Browser=Firefox, so it is never tested\n"
    );
    assert!(!out.contains("Firefox"));
    std::fs::write(d.join("gen.tsv"), &out).unwrap();
    let (code, out, _) = run(&d, &["check", "w.model", "gen.tsv"]);
    assert_eq!(code, 0);
    assert!(out.lines().nth(1).unwrap().starts_with("warning: w.model line 8: "), "{out}");
    // A clean model warns about nothing.
    let (_, _, err) = run(&d, &["gen", "m.model", "--quiet", "--moves", "20000"]);
    assert_eq!(err, "");
}
