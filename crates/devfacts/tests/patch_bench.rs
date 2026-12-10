//! patch_apply on patchguard's drift benchmark, through the MCP tool.
//!
//! 2,300 drifted files with repeated blocks x 3 patch kinds (plain git-style
//! 3-line context, patchguard -U3, patchguard -U1) = 6,900 tool calls that
//! really write to disk. For every call:
//!
//! * the verdict equals the engine's (`patchguard apply --json` is a thin
//!   wrapper over the same `check_hunks`): applied with the same bytes and
//!   hunk lines, or refused with the same hunks, candidates, git pick and
//!   closest match;
//! * a refusal leaves the file byte-identical;
//! * an applied patch is one `git apply` 2.43 also applied, with the same
//!   bytes, according to patchguard's recorded oracle run
//!   (`crates/patchguard/bench/oracle-record.tsv`);
//! * on its own patches (-U3, -U1) the tool never applies to the wrong copy;
//! * every 10th case also runs with dry_run and must report the same verdict
//!   while writing nothing.

#[rustfmt::skip] // formatted by patchguard (rustfmt.toml there)
#[path = "../../patchguard/tests/common/drift.rs"]
mod drift;
mod patch_support;

use mcpserve::json;
use patch_support::*;
use patchguard::{ApplyOptions, HunkError, Selection, check_hunks, parse};
use std::collections::BTreeMap;

const RECORD: &str = include_str!("../../patchguard/bench/oracle-record.tsv");
const BENCH_MD: &str = include_str!("../../patchguard/bench/BENCH.md");

/// patchguard's published row for each set: kind -> [correct, refused, silent wrong].
fn published() -> BTreeMap<(String, String), [usize; 3]> {
    let mut out = BTreeMap::new();
    let mut set = String::new();
    for line in BENCH_MD.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            set = rest.split(':').next().unwrap().to_string();
        }
        if let Some(row) = line.strip_prefix("| patchguard |") {
            let nums: Vec<usize> = row
                .split('|')
                .filter_map(|c| {
                    c.trim()
                        .trim_start_matches("**")
                        .split(' ')
                        .next()
                        .and_then(|x| x.parse().ok())
                })
                .collect();
            assert_eq!(nums.len(), 9, "{line}");
            for (k, kind) in ["plain", "unique", "unique1"].iter().enumerate() {
                out.insert(
                    (set.clone(), kind.to_string()),
                    [nums[3 * k], nums[3 * k + 1], nums[3 * k + 2]],
                );
            }
        }
    }
    out
}

#[test]
fn drift_bench_through_patch_apply() {
    // (set, id, kind) -> git apply's recorded class: c, r or w:<fnv>.
    let mut git: BTreeMap<(String, usize, String), String> = BTreeMap::new();
    for line in RECORD.lines().skip(2) {
        let f: Vec<&str> = line.split('\t').collect();
        git.insert(
            (f[0].into(), f[1].parse().unwrap(), f[3].into()),
            f[4].into(),
        );
    }
    let cases = drift::cases();
    assert_eq!(git.len(), cases.len() * 3);
    let d = Dir::new("bench");
    let opts = ApplyOptions {
        selection: Selection::Unique,
        unidiff_zero: false,
    };
    // (set, kind) -> [applied correct, refused, applied wrong]
    let mut tally: BTreeMap<(String, String), [usize; 3]> = BTreeMap::new();
    let mut dry = 0;
    for c in &cases {
        for (kind, patch) in drift::patches(c) {
            let text = String::from_utf8(patch.clone()).unwrap();
            d.write("f", &c.drifted);
            let r = call(
                "patch_apply",
                &args(&[("root", d.root()), ("patch", json::s(text.clone()))]),
            );
            let out = structured(&r);
            let p = parse(&patch).unwrap();
            let engine = check_hunks(c.drifted.as_bytes(), &p.files[0].hunks, &opts);
            let tag = format!("{}-{} {kind}", c.set, c.id);
            assert_eq!(str_at(out, "files.0.path"), "f", "{tag}");
            assert_eq!(u_at(out, "strip"), 1, "{tag}");
            match &engine {
                Ok(a) => {
                    assert!(
                        bool_at(out, "ok") && bool_at(out, "written"),
                        "{tag}: {}",
                        json::to_string(out)
                    );
                    assert_eq!(str_at(out, "files.0.status"), "ok", "{tag}");
                    let got = std::fs::read(d.path().join("f")).unwrap();
                    assert_eq!(got, a.content, "{tag}: written bytes");
                    for (i, &line) in a.positions.iter().enumerate() {
                        assert_eq!(
                            u_at(out, &format!("files.0.hunks.{i}.line")),
                            line as u64,
                            "{tag} hunk {i}"
                        );
                    }
                    // git apply 2.43 applied it too, with the same bytes.
                    let class = match &c.expected {
                        Some(e) if e.as_bytes() == got.as_slice() => String::from("c"),
                        _ => format!("w:{}", drift::fnv(&got)),
                    };
                    let rec = &git[&(c.set.to_string(), c.id, kind.to_string())];
                    assert_eq!(
                        rec, &class,
                        "{tag}: tool applied, recorded git apply result differs"
                    );
                    tally
                        .entry((c.set.to_string(), kind.to_string()))
                        .or_default()[if class == "c" { 0 } else { 2 }] += 1;
                }
                Err(errs) => {
                    assert!(!bool_at(out, "ok") && !bool_at(out, "written"), "{tag}");
                    assert_eq!(
                        d.read("f"),
                        c.drifted,
                        "{tag}: refused but the file changed"
                    );
                    assert_eq!(str_at(out, "files.0.status"), "refused", "{tag}");
                    assert_eq!(u_at(out, "hunks_refused"), errs.len() as u64, "{tag}");
                    for e in errs {
                        let h = format!("files.0.hunks.{}", e.hunk);
                        assert_eq!(u_at(out, &format!("{h}.index")), e.hunk as u64 + 1);
                        assert_eq!(u_at(out, &format!("{h}.patch_line")), e.patch_line as u64);
                        assert_eq!(str_at(out, &format!("{h}.header")), e.header);
                        match &e.kind {
                            HunkError::Ambiguous { lines, git_pick } => {
                                assert_eq!(
                                    str_at(out, &format!("{h}.status")),
                                    "ambiguous",
                                    "{tag}"
                                );
                                assert_eq!(
                                    ints(out, &format!("{h}.candidates")),
                                    lines.iter().map(|&l| l as u64).collect::<Vec<_>>(),
                                    "{tag}"
                                );
                                assert_eq!(
                                    u_at(out, &format!("{h}.git_would_pick")),
                                    *git_pick as u64,
                                    "{tag}"
                                );
                            }
                            HunkError::NotFound { closest } => {
                                assert_eq!(
                                    str_at(out, &format!("{h}.status")),
                                    "not_found",
                                    "{tag}"
                                );
                                match closest {
                                    Some((l, m, f)) => {
                                        assert_eq!(
                                            u_at(out, &format!("{h}.closest.line")),
                                            *l as u64,
                                            "{tag}"
                                        );
                                        assert_eq!(
                                            u_at(out, &format!("{h}.closest.matching")),
                                            *m as u64,
                                            "{tag}"
                                        );
                                        assert_eq!(
                                            u_at(out, &format!("{h}.closest.first_difference")),
                                            *f as u64 + 1,
                                            "{tag}"
                                        );
                                    }
                                    None => assert!(
                                        json::get(get(out, &h), "closest")
                                            .is_some_and(|v| *v == json::null()),
                                        "{tag}"
                                    ),
                                }
                            }
                            HunkError::Moved { .. } => {
                                unreachable!("Unique selection never reports Moved")
                            }
                        }
                        assert!(
                            has(out, &format!("{h}.hint")),
                            "{tag}: refused hunk without a hint"
                        );
                    }
                    assert!(!json::as_array(get(out, "next_steps")).unwrap().is_empty());
                    tally
                        .entry((c.set.to_string(), kind.to_string()))
                        .or_default()[1] += 1;
                }
            }
            if c.id % 10 == 0 {
                d.write("f", &c.drifted);
                let r2 = call(
                    "patch_apply",
                    &args(&[
                        ("root", d.root()),
                        ("patch", json::s(text)),
                        ("dry_run", json::b(true)),
                    ]),
                );
                let o2 = structured(&r2);
                assert_eq!(d.read("f"), c.drifted, "{tag}: dry run wrote");
                assert!(!bool_at(o2, "written") && bool_at(o2, "dry_run"));
                assert_eq!(
                    json::to_string(get(o2, "files")),
                    json::to_string(get(out, "files")),
                    "{tag}: dry run verdict differs"
                );
                dry += 1;
            }
        }
    }
    // The tool reproduces patchguard's published benchmark row exactly.
    assert_eq!(
        tally,
        published(),
        "patch_apply tallies differ from crates/patchguard/bench/BENCH.md"
    );
    let gate = |kind: &str| -> [usize; 3] {
        let mut s = [0; 3];
        for set in ["probe", "mixed"] {
            let t = tally[&(set.to_string(), kind.to_string())];
            (0..3).for_each(|i| s[i] += t[i]);
        }
        s
    };
    for kind in ["unique", "unique1"] {
        assert_eq!(
            gate(kind)[2],
            0,
            "{kind}: patch_apply applied a patchguard patch to the wrong place"
        );
    }
    let line: Vec<String> = ["plain", "unique", "unique1"]
        .iter()
        .map(|k| {
            let [c, r, w] = gate(k);
            format!("{k} {c}/{r}/{w}")
        })
        .collect();
    println!(
        "oracle: patch_apply on the drift bench: {} calls ({dry} more as dry runs) = engine verdicts, applied bytes = recorded git apply; probe+mixed correct/refused/silent-wrong: {}; = BENCH.md",
        cases.len() * 3,
        line.join(", ")
    );
}
