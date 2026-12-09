//! Security signals on tampered lockfiles (research/lockdiff/attacks.py), and
//! none on honest changes.

use lockdiff::{Severity, SignalKind};
use std::fs;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");

fn lock(path: &str) -> lockdiff::Lockfile {
    let bytes = fs::read(format!("{DATA}/{path}")).unwrap();
    lockdiff::parse_named("package-lock.json", &bytes).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn report(before: &str, after: &str) -> lockdiff::Report {
    lockdiff::diff(&lock(before), &lock(after))
}

#[test]
fn every_attack_raises_exactly_its_signals() {
    let cases = fs::read_to_string(format!("{DATA}/signals/cases.tsv")).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let mut n = 0;
    for line in cases.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let (case, before, want) = (f[0], f[1], f[2]);
        let r = report(
            &format!("npm/{before}.json"),
            &format!("signals/{case}.json"),
        );
        let got: Vec<&str> = r.signals.iter().map(|s| s.kind.name()).collect();
        assert_eq!(got.join(","), want, "{case}: {:#?}", r.signals);
        seen.extend(r.signals.iter().map(|s| s.kind));
        n += 1;
    }
    assert_eq!(n, 12);
    for k in SignalKind::ALL {
        assert!(seen.contains(&k), "no attack case raises {}", k.name());
    }
    println!(
        "signals: {n} attacks raise exactly their signals; all {} signal kinds covered",
        SignalKind::ALL.len()
    );
}

#[test]
fn honest_upgrade_is_quiet() {
    // basic-old -> basic: chalk 3 -> 4 (major), debug 4.3 -> 4.4, semver 7.5 ->
    // 7.8, lru-cache and yallist dropped, all from registry.npmjs.org
    let r = report("npm/basic-old-v3.json", "npm/basic-v3.json");
    assert!(r.signals.is_empty(), "{:#?}", r.signals);
    assert_eq!(r.max_severity(), None);
    assert!(
        r.counts.major >= 1 && r.counts.removed >= 2,
        "{:?}",
        r.counts
    );
    let chalk = r.changes.iter().find(|c| c.name == "chalk").unwrap();
    assert_eq!(chalk.kind, lockdiff::ChangeKind::Upgraded);
    assert_eq!(chalk.level, Some(lockdiff::Level::Major));
    assert!(chalk.breaking);
    assert_eq!(chalk.direct, Some(lockdiff::DepKind::Prod));
}

#[test]
fn identical_lockfiles_report_nothing() {
    for f in fs::read_dir(format!("{DATA}/npm")).unwrap() {
        let name = f.unwrap().file_name().into_string().unwrap();
        let p = format!("npm/{name}");
        let r = report(&p, &p);
        assert!(
            r.changes.is_empty() && r.signals.is_empty() && r.notes.is_empty(),
            "{name}: {r:?}"
        );
    }
}

#[test]
fn signals_are_reported_once_and_ordered() {
    let r = report("npm/basic-v3.json", "signals/duplicate-key.json");
    let sev: Vec<Severity> = r.signals.iter().map(|s| s.severity()).collect();
    let mut sorted = sev.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(sev, sorted);
    let dup = r
        .signals
        .iter()
        .find(|s| s.kind == SignalKind::DuplicateKey)
        .unwrap();
    assert_eq!((dup.name.as_str(), dup.version.as_str()), ("ms", "2.1.3"));
    assert_eq!(dup.id, "packages[\"node_modules/ms\"].resolved");
    // a signal already present before the change is not reported again
    let again = report("signals/duplicate-key.json", "signals/duplicate-key.json");
    assert!(again.signals.is_empty(), "{:#?}", again.signals);
}

#[test]
fn userinfo_host_is_the_host_npm_fetches_from() {
    let r = report("npm/basic-v3.json", "signals/new-host-userinfo.json");
    let s = &r.signals[0];
    assert_eq!(s.kind, SignalKind::NewHost);
    assert_eq!(s.after.as_deref(), Some("evil.example"));
    assert_eq!(s.name, "debug");
}

#[test]
fn text_report_golden() {
    let r = report("npm/basic-v3.json", "signals/integrity-changed.json");
    let text = lockdiff::render::text(&r, 20);
    let want = fs::read_to_string(format!("{DATA}/golden/integrity-changed.txt")).unwrap();
    assert_eq!(text, want);
    let r = report("npm/basic-old-v3.json", "npm/basic-v3.json");
    let text = lockdiff::render::text(&r, 20);
    let want = fs::read_to_string(format!("{DATA}/golden/basic-upgrade.txt")).unwrap();
    assert_eq!(text, want);
    let json = lockdiff::render::json(
        &r,
        20,
        ["npm/basic-old-v3.json", "npm/basic-v3.json"],
        Some(Severity::High),
    );
    assert!(!json.contains('\n'));
    let want = fs::read_to_string(format!("{DATA}/golden/basic-upgrade.json")).unwrap();
    assert_eq!(json + "\n", want);
}
