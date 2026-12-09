#![allow(clippy::type_complexity)]
//! Lint claims against the real schedulers (tests/data/lint_record.tsv,
//! recorded by research/cronspec/lint_record.py from cronie and
//! robfig/cron v3.0.1).

use std::collections::{HashMap, HashSet};

use cronspec::civil::days_from_civil;
use cronspec::{Dialect, LintOptions, Zone, lint, lint_with, parse};

fn first(s: &str) -> Option<i64> {
    s.split(' ').next().and_then(|x| x.parse().ok())
}

#[test]
fn claims_match_recorded_oracles() {
    let text = include_str!("data/lint_record.tsv");
    // (zone, expr) -> start -> (kind, cronie, k8s)
    let mut rec: HashMap<(String, String), Vec<(i64, String, String, String)>> = HashMap::new();
    for l in text.lines().filter(|l| !l.starts_with('#')) {
        let c: Vec<&str> = l.split('\t').collect();
        rec.entry((c[0].into(), c[1].into())).or_default().push((c[2].parse().unwrap(), c[3].into(), c[4].into(), c[5].into()));
    }
    let mut zones: HashMap<String, Zone> = HashMap::new();
    let (mut claims, mut explained, mut agree) = (0, 0, 0);
    let mut keys: Vec<_> = rec.keys().cloned().collect();
    keys.sort();
    for (zn, expr) in keys {
        let rows = &rec[&(zn.clone(), expr.clone())];
        let z = zones.entry(zn.clone()).or_insert_with(|| Zone::load(&zn).unwrap()).clone();
        let opts = LintOptions {
            dialects: Some(vec![Dialect::Cronie, Dialect::K8s]),
            zone: if zn == "UTC" { None } else { Some(&z) },
            from: days_from_civil(2026, 1, 1) * 86_400,
            years: 1,
        };
        let fs = lint_with(&expr, &opts);
        let claimed: Vec<_> = fs.iter().filter(|f| f.code == "runs-differ" || f.code == "dst-differs").collect();
        // Every claim is borne out by both oracles at its witness start.
        let mut starts = HashSet::new();
        for f in &claimed {
            let w = f.witness.as_ref().unwrap_or_else(|| panic!("{expr}: claim without witness"));
            let r = rows.iter().find(|r| r.0 == w.start).unwrap_or_else(|| panic!("{zn} {expr}: witness {} not recorded", w.start));
            let mine: HashMap<Dialect, Option<i64>> = w.runs.iter().cloned().collect();
            assert_eq!(mine[&Dialect::Cronie], first(&r.2), "{zn} {expr} @{}: cronie", w.start);
            assert_eq!(mine[&Dialect::K8s], first(&r.3), "{zn} {expr} @{}: k8s", w.start);
            assert_ne!(first(&r.2), first(&r.3), "{zn} {expr}: claim but oracles agree");
            starts.insert(w.start);
            claims += 1;
        }
        // Wherever the oracles disagree, lint said so.
        for (start, kind, c, k) in rows {
            let (ce, ke) = (c.starts_with('!'), k.starts_with('!'));
            assert_eq!(ce, parse(Dialect::Cronie, &expr).is_err(), "{expr}: cronie acceptance");
            assert_eq!(ke, parse(Dialect::K8s, &expr).is_err(), "{expr}: k8s acceptance");
            if kind != "fixed" || ce || ke {
                continue;
            }
            if c != k {
                assert!(!claimed.is_empty(), "{zn} {expr} @{start}: oracles disagree, lint is silent\n  cronie {c}\n  k8s    {k}");
                explained += 1;
            } else {
                agree += 1;
            }
        }
    }
    println!("lint: {claims} claims confirmed by cronie and robfig/cron; {explained} oracle disagreements all flagged; {agree} agreements");
    assert!(claims > 100 && explained > 100);
}

#[test]
fn lint_examples() {
    let codes = |e: &str| lint(e).into_iter().map(|f| f.code).collect::<Vec<_>>();
    assert!(codes("0 0 */2 * 1").contains(&"runs-differ"));
    assert!(codes("0 9 * * 7").contains(&"rejected"));
    assert!(codes("5/15 * * * *").contains(&"rejected"));
    assert!(codes("0 0 31 2 *").contains(&"never"));
    assert!(codes("*/7 * * * *").contains(&"uneven-step"));
    assert!(codes("* * * * *").contains(&"github-interval"));
    assert!(codes("0 0 12 ? * 2-6").contains(&"sunday-is-1"));
    assert!(codes("0 0 12 ? * 2-6").contains(&"field-shift"));
    assert!(codes("0 15 10 15W * ?").contains(&"quartz-w"));
    assert!(codes("0 5X * * * ?").contains(&"quartz-ignored-text"));
    assert!(!codes("0 5 * * * ?").contains(&"quartz-ignored-text"));
    assert!(codes("0 0 9 * * *").is_empty() || !codes("0 0 9 * * *").contains(&"runs-differ"));
    assert!(lint("0 9 * * 1-5").iter().all(|f| f.severity < cronspec::Severity::Warning));
}
