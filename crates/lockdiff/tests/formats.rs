//! lockdiff's Cargo, Python and Go parsers against the tools themselves
//! (research/lockdiff/gen_formats.py):
//!
//! * every committed fixture, edge case and tampered file is read exactly as
//!   cargo (`cargo metadata --locked`), uv (`uv export`, `uv tree`), Poetry
//!   (`Locker`), PDM (`get_locked_repository`), pip (`parse_requirements`)
//!   and Go (`go mod edit -json`, `readGoSum`) read it, and refused exactly
//!   when the tool refuses it;
//! * PEP 440 order, levels and Poetry carets equal packaging's and
//!   poetry-core's, Go module and toolchain order equals x/mod/semver's and
//!   go/version's;
//! * each tampered file raises exactly its signals, and the honest
//!   old-to-new upgrades raise only what they really introduce.

#[path = "common/inventory.rs"]
mod inventory;

use lockdiff::level;
use lockdiff::{Format, Versioning};
use std::cmp::Ordering;
use std::fs;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");

/// The format a committed file stands for, from its name (`uv-new.lock`).
fn format_of(file: &str) -> Format {
    let stem = file.rsplit('/').next().unwrap();
    let kind = stem.split('-').next().unwrap();
    match kind {
        "cargo" => Format::Cargo,
        "uv" => Format::Uv,
        "poetry" => Format::Poetry,
        "pdm" => Format::Pdm,
        "pip" => Format::Pip,
        "gomod" => Format::GoMod,
        "gosum" => Format::GoSum,
        _ => panic!("no format for {file}"),
    }
}

fn read(rel: &str) -> Vec<u8> {
    fs::read(format!("{DATA}/{rel}")).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn lock(rel: &str) -> lockdiff::Lockfile {
    lockdiff::parse(format_of(rel), &read(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn first_difference(want: &str, got: &str) -> String {
    let (w, g): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    for i in 0..w.len().max(g.len()) {
        if w.get(i) != g.get(i) {
            return format!(
                "line {}:\n  tool:     {:?}\n  lockdiff: {:?}",
                i + 1,
                w.get(i),
                g.get(i)
            );
        }
    }
    String::from("(identical)")
}

#[test]
fn inventories_match_the_tools() {
    let mut checked = 0;
    let mut refused = 0;
    let mut bad = Vec::new();
    for set in ["cargo", "python", "go", "edge", "tampered"] {
        let mut oracles: Vec<String> = fs::read_dir(format!("{DATA}/oracle/{set}"))
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter_map(|f| f.strip_suffix(".tsv").map(String::from))
            .collect();
        oracles.sort();
        for stem in oracles {
            let want = fs::read_to_string(format!("{DATA}/oracle/{set}/{stem}.tsv")).unwrap();
            let file = fs::read_dir(format!("{DATA}/{set}"))
                .unwrap()
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .find(|f| f.rsplit_once('.').map(|(s, _)| s) == Some(stem.as_str()))
                .unwrap_or_else(|| panic!("{set}/{stem}: no input file"));
            let rel = format!("{set}/{file}");
            match lockdiff::parse(format_of(&file), &read(&rel)) {
                Ok(_) if want == "!error\n" => {
                    bad.push(format!("{rel}: the tool refuses it, lockdiff reads it"));
                }
                Ok(l) => {
                    let got = inventory::pkg_tsv(&l);
                    if want != got {
                        bad.push(format!("{rel}: {}", first_difference(&want, &got)));
                    }
                }
                Err(e) => {
                    if want != "!error\n" {
                        bad.push(format!("{rel}: the tool reads it, lockdiff refuses: {e}"));
                    }
                    refused += 1;
                }
            }
            checked += 1;
        }
    }
    assert!(checked >= 70, "only {checked} files compared");
    assert!(
        bad.is_empty(),
        "{} of {checked} files read differently from the tool:\n{}",
        bad.len(),
        bad.join("\n")
    );
    assert!(refused >= 15, "only {refused} refusals compared");
    println!(
        "formats: {checked}/{checked} Cargo, Python and Go files read as cargo, uv, Poetry, PDM, pip and go read them ({refused} refused by both)"
    );
}

fn tsv_rows(rel: &str) -> Vec<Vec<String>> {
    fs::read_to_string(format!("{DATA}/{rel}"))
        .unwrap()
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| l.split('\t').map(String::from).collect())
        .collect()
}

fn cmp_name(o: Option<Ordering>) -> &'static str {
    match o {
        Some(Ordering::Less) => "-1",
        Some(Ordering::Equal) => "0",
        Some(Ordering::Greater) => "1",
        None => "invalid",
    }
}

#[test]
fn pep440_matches_packaging_and_poetry() {
    let mut n = 0;
    let mut bad = Vec::new();
    for r in tsv_rows("pep440.tsv") {
        let (a, b) = (r[0].as_str(), r[1].as_str());
        let s = Versioning::Pep440;
        let valid = level::is_version(s, a) && level::is_version(s, b);
        let cmp = if valid {
            cmp_name(level::compare_in(s, a, b))
        } else {
            "invalid"
        };
        if cmp != r[2] {
            bad.push(format!(
                "cmp {a:?} {b:?}: packaging {} lockdiff {cmp}",
                r[2]
            ));
            continue;
        }
        if !valid {
            continue;
        }
        let diff = level::diff_in(s, a, b).map(|l| l.name()).unwrap_or("null");
        if diff != r[3] {
            bad.push(format!("diff {a:?} {b:?}: {} vs {diff}", r[3]));
        }
        let caret = !level::leaves_caret_in(s, a, b);
        if caret.to_string() != r[4] {
            bad.push(format!(
                "^{a} allows {b}: poetry-core {} lockdiff {caret}",
                r[4]
            ));
        }
        n += 1;
    }
    assert!(n > 4000, "only {n} valid pairs");
    assert!(
        bad.is_empty(),
        "{} differences:\n{}",
        bad.len(),
        bad.join("\n")
    );
    println!("pep440: compare / level / Poetry caret == packaging, poetry-core on {n} valid pairs");
}

#[test]
fn go_versions_match_x_mod_and_go_version() {
    let mut n = 0;
    let mut bad = Vec::new();
    for r in tsv_rows("goversions.tsv") {
        let (a, b) = (r[0].as_str(), r[1].as_str());
        let s = Versioning::Go;
        let module = level::go_canonical(a).is_some() && level::go_canonical(b).is_some();
        let tool_module = r[2] != "invalid";
        if module != tool_module {
            bad.push(format!(
                "module versions {a:?} {b:?}: x/mod {tool_module}, lockdiff {module}"
            ));
            continue;
        }
        for (v, want) in [(a, &r[3]), (b, &r[4])] {
            let got = level::go_canonical(v).unwrap_or_else(|| String::from("-"));
            if &got != want {
                bad.push(format!("canonical {v:?}: x/mod {want} lockdiff {got}"));
            }
        }
        let toolchain = level::gover(a).is_some() && level::gover(b).is_some();
        let tool_toolchain = r[5] != "invalid";
        if !module && toolchain != tool_toolchain {
            bad.push(format!(
                "toolchain versions {a:?} {b:?}: go/version {tool_toolchain}, lockdiff {toolchain}"
            ));
            continue;
        }
        let want = if module { &r[2] } else { &r[5] };
        let got = cmp_name(level::compare_in(s, a, b));
        if got != want {
            bad.push(format!("cmp {a:?} {b:?}: go {want} lockdiff {got}"));
        }
        n += 1;
    }
    assert!(n > 2500, "only {n} pairs");
    assert!(
        bad.is_empty(),
        "{} differences:\n{}",
        bad.len(),
        bad.join("\n")
    );
    println!("go versions: order and canonical form == x/mod/semver, go/version on {n} pairs");
}

#[test]
fn every_tampered_file_raises_exactly_its_signals() {
    let cases = fs::read_to_string(format!("{DATA}/tampered/cases.tsv")).unwrap();
    let mut n = 0;
    for line in cases.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let (case, before) = (f[0], f[1]);
        let file = fs::read_dir(format!("{DATA}/tampered"))
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .find(|n| n.rsplit_once('.').map(|(s, _)| s) == Some(case))
            .unwrap();
        let r = lockdiff::diff(&lock(before), &lock(&format!("tampered/{file}")));
        let got: Vec<&str> = r.signals.iter().map(|s| s.kind.name()).collect();
        assert_eq!(got.join(","), f[2], "{case}: {:#?}", r.signals);
        n += 1;
    }
    assert!(n >= 21, "only {n} cases");
    println!(
        "tampered: {n} edits of cargo, uv, Poetry, PDM, pip and go files raise exactly their signals"
    );
}

fn signal_names(r: &lockdiff::Report) -> Vec<String> {
    r.signals
        .iter()
        .map(|s| format!("{} {}", s.kind.name(), s.name))
        .collect()
}

#[test]
fn honest_upgrades_raise_only_what_they_introduce() {
    // the new projects add one git dependency (smallvec, six) and, in
    // Python, docopt, which only ships an sdist; go.mod adds two replace
    // directives
    let cases: [(&str, &str, &[&str]); 7] = [
        (
            "cargo/cargo-old-v3.lock",
            "cargo/cargo-new-v4.lock",
            &["new-host smallvec", "non-registry-source smallvec"],
        ),
        (
            "python/uv-old.lock",
            "python/uv-new.lock",
            &[
                "new-host six",
                "install-script docopt",
                "install-script six",
                "non-registry-source six",
            ],
        ),
        (
            "python/poetry-old.lock",
            "python/poetry-new.lock",
            &[
                "new-host six",
                "install-script docopt",
                "install-script six",
                "non-registry-source six",
            ],
        ),
        (
            "python/pdm-old.lock",
            "python/pdm-new.lock",
            &[
                "new-host six",
                "install-script docopt",
                "install-script six",
                "non-registry-source six",
            ],
        ),
        (
            "python/pip-old.txt",
            "python/pip-new.txt",
            &["new-host six", "non-registry-source six"],
        ),
        (
            "go/gomod-old.mod",
            "go/gomod-new.mod",
            &[
                "non-registry-source example.com/local",
                "non-registry-source rsc.io/sampler",
            ],
        ),
        ("go/gosum-old.sum", "go/gosum-new.sum", &[]),
    ];
    for (b, a, want) in cases {
        let r = lockdiff::diff(&lock(b), &lock(a));
        assert_eq!(signal_names(&r), *want, "{b} -> {a}");
        // and nothing at all between a file and itself
        for f in [b, a] {
            let same = lockdiff::diff(&lock(f), &lock(f));
            assert!(
                same.changes.is_empty() && same.signals.is_empty() && same.notes.is_empty(),
                "{f}: {same:?}"
            );
        }
    }
}

#[test]
fn honest_upgrade_changes() {
    let changes = |b: &str, a: &str| -> Vec<String> {
        let r = lockdiff::diff(&lock(b), &lock(a));
        let mut v: Vec<String> = r
            .changes
            .iter()
            .map(|c| {
                format!(
                    "{} {} {}>{} {}{}",
                    c.kind.name(),
                    c.name,
                    c.from.as_deref().unwrap_or(""),
                    c.to.as_deref().unwrap_or(""),
                    c.level.map(|l| l.name()).unwrap_or(""),
                    if c.breaking { " breaking" } else { "" }
                )
            })
            .collect();
        v.sort();
        v
    };
    assert_eq!(
        changes("cargo/cargo-old-v3.lock", "cargo/cargo-new-v4.lock"),
        [
            "added semver >1.0.23 ",
            "added smallvec >1.13.2 ",
            "downgraded cfg-if 1.0.5>1.0.0 patch",
            "removed-version cfg-if 0.1.10> ",
            "upgraded either 1.9.0>1.13.0 minor",
            "upgraded itoa 1.0.9>1.0.11 patch",
            "upgraded memchr 2.6.4>2.7.4 minor",
            "upgraded ryu 1.0.17>1.0.18 patch",
        ]
    );
    // the same Python project through uv, Poetry and PDM: the same upgrades
    // (uv also keeps a second requests for Python >= 3.10)
    let python = [
        "added docopt >0.6.2 ",
        "added pyyaml >6.0.2 ",
        "added six >1.16.0 ",
        "upgraded attrs 23.1.0>23.2.0 minor",
        "upgraded pytest 7.4.4>8.3.5 major breaking",
        "upgraded requests 2.31.0>2.32.5 minor",
        "upgraded ujson 5.9.0>5.10.0 minor",
    ];
    for tool in ["poetry", "pdm"] {
        assert_eq!(
            changes(
                &format!("python/{tool}-old.lock"),
                &format!("python/{tool}-new.lock")
            ),
            python,
            "{tool}"
        );
    }
    let mut uv: Vec<String> = python.iter().map(|s| s.to_string()).collect();
    uv.insert(0, "added-version requests >2.34.2 ".into());
    uv.sort();
    assert_eq!(changes("python/uv-old.lock", "python/uv-new.lock"), uv);
    assert_eq!(
        changes("go/gosum-old.sum", "go/gosum-new.sum"),
        [
            "added golang.org/x/mod >v0.22.0 ",
            "added rsc.io/quote >v1.5.2 ",
            "added rsc.io/sampler >v1.3.1 ",
            "upgraded github.com/google/uuid v1.5.0>v1.6.0 minor",
            "upgraded golang.org/x/text v0.14.0>v0.21.0 minor breaking",
        ]
    );
    let gomod = changes("go/gomod-old.mod", "go/gomod-new.mod");
    assert!(
        gomod.contains(&"upgraded go 1.21>1.22.0 minor".to_string()),
        "{gomod:?}"
    );
    assert!(
        gomod.contains(&"added toolchain >go1.24.7 ".to_string()),
        "{gomod:?}"
    );
}

#[test]
fn cargo_encodings_read_alike() {
    // cargo's v1 and v2 encodings of the same resolve (cargo/encodings.py)
    let v3 = inventory::pkg_tsv(&lock("cargo/cargo-old-v3.lock"));
    for f in ["cargo/cargo-old-v1.lock", "cargo/cargo-old-v2.lock"] {
        assert_eq!(inventory::pkg_tsv(&lock(f)), v3, "{f}");
    }
    let r = lockdiff::diff(
        &lock("cargo/cargo-old-v1.lock"),
        &lock("cargo/cargo-old-v3.lock"),
    );
    assert!(r.changes.is_empty() && r.signals.is_empty(), "{r:?}");
}

#[test]
fn detection_by_name_and_content() {
    for (name, rel, want) in [
        ("Cargo.lock", "cargo/cargo-new-v4.lock", Format::Cargo),
        ("x", "cargo/cargo-old-v1.lock", Format::Cargo),
        ("uv.lock", "python/uv-new.lock", Format::Uv),
        ("x", "python/uv-new.lock", Format::Uv),
        ("poetry.lock", "python/poetry-new.lock", Format::Poetry),
        ("x", "python/poetry-new.lock", Format::Poetry),
        ("pdm.lock", "python/pdm-new.lock", Format::Pdm),
        ("x", "python/pdm-new.lock", Format::Pdm),
        ("requirements.txt", "python/pip-new.txt", Format::Pip),
        ("requirements-dev.txt", "python/pip-new.txt", Format::Pip),
        ("x", "python/pip-new.txt", Format::Pip),
        ("go.mod", "go/gomod-new.mod", Format::GoMod),
        ("x", "go/gomod-new.mod", Format::GoMod),
        ("go.sum", "go/gosum-new.sum", Format::GoSum),
        ("go.work.sum", "go/gosum-new.sum", Format::GoSum),
        ("x", "go/gosum-new.sum", Format::GoSum),
    ] {
        assert_eq!(
            lockdiff::detect(name, &read(rel)),
            Some(want),
            "{name} {rel}"
        );
    }
    assert_eq!(lockdiff::detect("x", b"hello\n"), None);
}

#[test]
fn go_mod_reads_as_go_mod_graph() {
    // the main module's edges in `go mod graph`: every require at its
    // version, plus go@ and toolchain@
    for v in ["old", "new"] {
        let want = fs::read_to_string(format!("{DATA}/oracle/go/gomod-{v}.graph")).unwrap();
        let l = lock(&format!("go/gomod-{v}.mod"));
        let mut got: Vec<String> = l
            .packages
            .iter()
            .map(|p| format!("{}@{}", p.name, p.version))
            .collect();
        got.sort();
        let want: Vec<&str> = want.lines().collect();
        assert_eq!(got, want, "gomod-{v}");
    }
}
