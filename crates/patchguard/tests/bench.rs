//! Drift benchmark gate (candidates/CANDIDATES-2.md §2.4, gates 2-4).
//!
//! Regenerates the 2,300 benchmark cases, applies all three patch kinds
//! with patchguard and with the in-crate model of `git apply`, and checks
//! them against `bench/oracle-record.tsv`, the recorded results of git
//! apply 2.43, GNU patch 2.7.6 (fuzz 2 and -F0), jsdiff 8.0.4 (fuzz 0 and 2),
//! diffy 0.4.2 and patch-ng 1.19.1 on the same inputs.
//!
//! Gates:
//! * the record belongs to these exact cases (fingerprints match);
//! * the git model reproduces every recorded `git apply` result, byte for
//!   byte (so the candidate sets patchguard uses are git's own);
//! * refinement: whenever patchguard applies a patch, `git apply` applied it
//!   too, with the identical result;
//! * zero silent misapplies by patchguard on its own patches (both -U3 and
//!   -U1) over the 2,000 probe + mixed cases;
//! * on the probe family (the CANDIDATES-2 benchmark design) patchguard's
//!   pipeline applies at least as many cases correctly as git diff + git apply;
//! * `bench/BENCH.md` is up to date (set PG_BLESS=1 to rewrite it).

mod common;

use common::drift;
use patchguard::{ApplyOptions, Selection, apply_hunks, parse};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const TOOLS: [&str; 7] = ["git", "gnu", "gnuF0", "jsdiff0", "jsdiff2", "diffy", "patchng"];
const KINDS: [&str; 3] = ["plain", "unique", "unique1"];
const SETS: [&str; 3] = ["probe", "mixed", "hostile"];

fn run(patch: &[u8], target: &str, sel: Selection) -> Option<Vec<u8>> {
    let p = parse(patch).expect("bench patches parse");
    apply_hunks(target.as_bytes(), &p.files[0].hunks, &ApplyOptions { selection: sel, unidiff_zero: false }).ok().map(|a| a.content)
}

fn class(out: &Option<Vec<u8>>, c: &drift::Case) -> String {
    match (out, &c.expected) {
        (None, _) => String::from("r"),
        (Some(o), Some(e)) if o == e.as_bytes() => String::from("c"),
        (Some(o), _) => format!("w:{}", drift::fnv(o)),
    }
}

#[derive(Default, Clone, Copy)]
struct Count {
    c: usize,
    r: usize,
    w: usize,
}

impl Count {
    fn add(&mut self, cl: &str) {
        match cl.as_bytes()[0] {
            b'c' => self.c += 1,
            b'r' => self.r += 1,
            _ => self.w += 1,
        }
    }
    fn plus(self, o: Count) -> Count {
        Count { c: self.c + o.c, r: self.r + o.r, w: self.w + o.w }
    }
}

#[test]
fn drift_bench() {
    let cases = drift::cases();
    let record = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/bench/oracle-record.tsv")).unwrap();
    let versions = record.lines().next().unwrap().trim_start_matches("# patchguard drift bench oracle record: ").to_string();
    // (set, id, kind) -> (fingerprint, tool classes)
    let mut rec: BTreeMap<(String, usize, String), (String, Vec<String>)> = BTreeMap::new();
    for line in record.lines().skip(2) {
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 4 + TOOLS.len(), "bad record line {line}");
        rec.insert((f[0].into(), f[1].parse().unwrap(), f[3].into()), (f[2].into(), f[4..].iter().map(|s| s.to_string()).collect()));
    }
    assert_eq!(rec.len(), cases.len() * KINDS.len(), "record covers every case and kind");

    // counts[(set, kind, applier)]
    let mut counts: BTreeMap<(&str, &str, String), Count> = BTreeMap::new();
    let (mut model_checked, mut refinement_checked) = (0, 0);
    let mut pg_wrong: Vec<String> = Vec::new();
    for c in &cases {
        let fp = drift::fingerprint(c);
        for (kind, patch) in drift::patches(c) {
            let (rfp, tools) = rec.get(&(c.set.to_string(), c.id, kind.to_string())).expect("case in record");
            assert_eq!(&fp, rfp, "{} {} {kind}: record is for different inputs; re-run research/patchguard/oracles.py", c.set, c.id);
            let pg = class(&run(&patch, &c.drifted, Selection::Unique), c);
            let model = class(&run(&patch, &c.drifted, Selection::GitNearest), c);
            let git = &tools[0];
            assert_eq!(&model, git, "{} {} {kind}: git model differs from git apply", c.set, c.id);
            model_checked += 1;
            if pg != "r" {
                assert_eq!(&pg, git, "{} {} {kind}: patchguard applied but git apply's result differs", c.set, c.id);
                refinement_checked += 1;
            }
            if pg.starts_with('w') && kind != "plain" && c.set != "hostile" {
                pg_wrong.push(format!("{} {} {kind} ops={:?}", c.set, c.id, c.ops));
            }
            let set = c.set;
            counts.entry((set, kind, String::from("patchguard"))).or_default().add(&pg);
            for (t, cl) in TOOLS.iter().zip(tools) {
                counts.entry((set, kind, t.to_string())).or_default().add(cl);
            }
        }
    }
    println!("drift bench: git model matches git apply on {model_checked} runs; refinement holds on {refinement_checked} patchguard applications");
    assert!(pg_wrong.is_empty(), "patchguard misapplied its own patches:\n{}", pg_wrong.join("\n"));

    let get = |s: &str, k: &str, a: &str| counts.get(&(s, k, a.to_string())).copied().unwrap_or_default();
    let gate = |k: &str, a: &str| get("probe", k, a).plus(get("mixed", k, a));
    for k in ["unique", "unique1"] {
        assert_eq!(gate(k, "patchguard").w, 0);
    }
    let probe_pg = get("probe", "unique", "patchguard").c;
    let probe_git = get("probe", "plain", "git").c;
    assert!(probe_pg >= probe_git, "probe family: patchguard pipeline {probe_pg} correct < git diff + git apply {probe_git}");
    println!(
        "drift bench gate (2,000 cases): silent misapplies patchguard -U3 {} / -U1 {}, git apply on plain diffs {}; probe family correct: patchguard {probe_pg} >= git {probe_git}",
        gate("unique", "patchguard").w,
        gate("unique1", "patchguard").w,
        gate("plain", "git").w
    );

    // BENCH.md
    let appliers: Vec<String> = std::iter::once(String::from("patchguard")).chain(TOOLS.iter().map(|t| t.to_string())).collect();
    let label = |a: &str| match a {
        "patchguard" => "patchguard",
        "git" => "git apply 2.43",
        "gnu" => "GNU patch 2.7.6",
        "gnuF0" => "GNU patch 2.7.6 -F0",
        "jsdiff0" => "jsdiff 8.0.4 fuzz 0",
        "jsdiff2" => "jsdiff 8.0.4 fuzz 2",
        "diffy" => "diffy 0.4.2",
        "patchng" => "patch-ng 1.19.1",
        _ => unreachable!(),
    };
    let mut md = String::new();
    md.push_str("# patchguard drift benchmark\n\n");
    md.push_str("Generated by `cargo test -p patchguard --test bench` (`PG_BLESS=1` rewrites it); do not edit.\n\n");
    let _ = writeln!(md, "Oracles: {versions}. Recorded by `research/patchguard/oracles.py` into `bench/oracle-record.tsv`.\n");
    md.push_str("Each case: a file with repeated blocks, an edit to one copy (the patch is made from that), and a drifted\n");
    md.push_str("copy of the file the patch is then applied to. The correct result follows line provenance; when the\n");
    md.push_str("edited lines did not survive the drift, the only correct answer is to refuse. A *silent misapply* is an\n");
    md.push_str("applier reporting success with any other result. See `tests/common/drift.rs` for the generator.\n\n");
    md.push_str("Patch kinds: **plain** is an ordinary `diff -u` (3 lines of context), **unique** is `patchguard diff`\n");
    md.push_str("(two-sided unique anchors, -U3), **unique1** is `patchguard diff -U1`.\n\n");
    for set in SETS {
        let n = cases.iter().filter(|c| c.set == set).count();
        let title = match set {
            "probe" => "Probe family (the CANDIDATES-2 design: identical Python blocks, inserted lines, half the time another copy deleted)",
            "mixed" => "Mixed families (Python, Rust tests, YAML, C switch, Go handlers, JSON; insert, delete, move, duplicate, edit, reindent)",
            _ => "Hostile (reported, not gated): the edited copy is duplicated verbatim and the original's context is then broken",
        };
        let _ = writeln!(md, "## {set}: {n} cases\n\n{title}.\n");
        md.push_str("| applier | plain: correct | refused | **silent wrong** | unique: correct | refused | **silent wrong** | unique1: correct | refused | **silent wrong** |\n");
        md.push_str("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n");
        for a in &appliers {
            let _ = write!(md, "| {} ", label(a));
            for k in KINDS {
                let x = get(set, k, a);
                let pct = 100.0 * x.w as f64 / n as f64;
                let _ = write!(md, "| {} | {} | **{} ({:.1}%)** ", x.c, x.r, x.w, pct);
            }
            md.push_str("|\n");
        }
        md.push('\n');
    }
    md.push_str("Notes\n\n");
    md.push_str("- patchguard applies a hunk only if it matches exactly one place under git's own matching rules, so\n");
    md.push_str("  whenever it applies, git apply applies too and writes the same bytes (checked on every run above).\n");
    md.push_str("  Its refusals on plain patches are the cases where git apply had to guess between identical copies.\n");
    md.push_str("- The hostile set is the one drift no applier can resolve: after the edited block is copied verbatim and\n");
    md.push_str("  the original is altered, the file is byte-for-byte what you would get if the block had been moved.\n");
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/BENCH.md");
    if std::env::var("PG_BLESS").is_ok() {
        std::fs::write(path, &md).unwrap();
    } else {
        let have = std::fs::read_to_string(path).unwrap_or_default();
        assert!(have == md, "bench/BENCH.md is out of date; run `PG_BLESS=1 cargo test --release -p patchguard --test bench`");
    }
}
