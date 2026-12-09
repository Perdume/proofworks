//! `covarr shrink` end to end: fewer tests with the same t-way coverage.

use covarr::array::Array;
use covarr::verify::verify_uniform;
use std::process::Command;

fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_covarr")).args(args).output().expect("run covarr");
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn temp(name: &str, text: &str) -> String {
    let dir = std::env::temp_dir().join(format!("covarr-cli-shrink-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p.to_string_lossy().into_owned()
}

const MODEL: &str = "OS: Windows, macOS, Linux\nBrowser: Chrome, Firefox, Safari, Edge\nLang: en, ko, ja\nPlan: free, pro\n\nIF [OS] = \"Linux\" THEN [Browser] <> \"Safari\";\n";

/// Every valid combination, with an id and an expected-result column.
fn full_table(extra: bool) -> String {
    let mut s = String::from(if extra { "id\tOS\tBrowser\tLang\tPlan\texpected\n" } else { "OS\tBrowser\tLang\tPlan\n" });
    let mut i = 0;
    for os in ["Windows", "macOS", "Linux"] {
        for b in ["Chrome", "Firefox", "Safari", "Edge"] {
            if os == "Linux" && b == "Safari" {
                continue;
            }
            for l in ["en", "ko", "ja"] {
                for p in ["free", "pro"] {
                    i += 1;
                    if extra {
                        s.push_str(&format!("T{i}\t{os}\t{b}\t{l}\t{p}\t{}\n", if p == "free" { "upsell" } else { "ok" }));
                    } else {
                        s.push_str(&format!("{os}\t{b}\t{l}\t{p}\n"));
                    }
                }
            }
        }
    }
    s
}

#[test]
fn subset_keeps_given_lines_and_pairwise_coverage() {
    let model = temp("model.txt", MODEL);
    let tests = temp("full.tsv", &full_table(true));
    let (ok, out, err) = run(&["shrink", &model, &tests, "--subset"]);
    assert!(ok, "{err}");
    let full = full_table(true);
    let given: Vec<&str> = full.lines().collect();
    let kept: Vec<&str> = out.lines().collect();
    assert_eq!(kept[0], given[0], "header kept");
    assert!(kept.len() - 1 < 20, "{} tests kept of {}", kept.len() - 1, given.len() - 1);
    assert!(kept.iter().all(|l| given.contains(l)), "every kept line is a given line");
    // The kept rows (parameter columns only) still cover every valid pair.
    let plain: String = kept.iter().map(|l| l.split('\t').skip(1).take(4).collect::<Vec<_>>().join("\t") + "\n").collect();
    let plain = temp("kept.tsv", &plain);
    let (ok, out, _) = run(&["check", &model, &plain]);
    assert!(ok, "{out}");
}

#[test]
fn row_deletion_reaches_a_small_valid_suite() {
    let model = temp("model2.txt", MODEL);
    let tests = temp("full2.tsv", &full_table(false));
    let (ok, out, err) = run(&["shrink", &model, &tests, "--seed", "3"]);
    assert!(ok, "{err}");
    let rows = out.lines().count() - 1;
    // 3 x 4 is the floor for pairwise coverage of OS and Browser.
    assert!((12..=14).contains(&rows), "{rows} tests");
    let shrunk = temp("shrunk.tsv", &out);
    let (ok, report, _) = run(&["check", &model, &shrunk]);
    assert!(ok, "{report}");
    let (_, again, _) = run(&["shrink", &model, &tests, "--seed", "3"]);
    assert_eq!(out, again, "deterministic for a fixed seed");
}

#[test]
fn a_certificate_shrinks_and_stays_a_covering_array() {
    // OA(9; 2, 4, 3) plus three redundant rows.
    let ca = "ca 12 2 4 3\n0000\n0112\n0221\n1011\n1120\n1202\n2022\n2101\n2210\n0000\n1111\n2222\n";
    let path = temp("padded.ca", ca);
    for extra in [&[][..], &["--subset"][..]] {
        let mut args = vec!["shrink", path.as_str(), "--quiet"];
        args.extend_from_slice(extra);
        let (ok, out, err) = run(&args);
        assert!(ok, "{err}");
        let (a, t) = Array::parse_certificate(&out).expect("certificate");
        assert!(verify_uniform(&a, t).ok());
        assert_eq!(a.rows(), 9, "{extra:?}");
    }
}

#[test]
fn incomplete_tables_are_refused_with_a_way_forward() {
    let model = temp("model3.txt", MODEL);
    let partial = temp("partial.tsv", "OS\tBrowser\nWindows\tChrome\n");
    let (ok, _, err) = run(&["shrink", &model, &partial]);
    assert!(!ok && err.contains("leaves `Lang` empty"), "{err}");
    let few = temp("few.tsv", "OS\tBrowser\tLang\tPlan\nWindows\tChrome\ten\tfree\nmacOS\tSafari\tko\tpro\n");
    let (ok, _, err) = run(&["shrink", &model, &few]);
    assert!(!ok && err.contains("--subset"), "{err}");
    let (ok, out, err) = run(&["shrink", &model, &few, "--subset"]);
    assert!(ok, "{err}");
    assert_eq!(out.lines().count(), 3, "both rows cover something only they cover");
}
