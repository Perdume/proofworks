//! Conformance: replay every suite/<dialect>/<set>.tsv (runs recorded from
//! the real cronie, robfig/cron and Quartz) through cronspec.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use cronspec::civil::{Utc, parse_datetime};
use cronspec::{Dialect, ErrorKind, Zone, parse};

pub struct Outcome {
    pub cases: usize,
    pub accepted: usize,
    pub mismatches: Vec<String>,
    pub known: usize,
}

/// Deviations of a reference implementation from its own documented
/// meaning that cronspec deliberately does not copy (see FINDINGS.md).
fn known_deviation(d: Dialect, expr: &str, kind: Option<ErrorKind>) -> bool {
    match d {
        // Quartz accepts these but computes impossible weekdays / never-ending loops.
        Dialect::Quartz => kind == Some(ErrorKind::Erratic),
        // robfig panics on a TZ prefix without a following space; the
        // oracle records the panic as !error.
        Dialect::K8s => kind == Some(ErrorKind::Erratic) && expr.contains("TZ="),
        // cronie's random `~` is valid but not reproducible.
        Dialect::Cronie => kind == Some(ErrorKind::Unsupported) && expr.contains('~'),
        _ => false,
    }
}

/// Quartz 2.5.2 W defects (FINDINGS.md F5): every run Quartz made is a
/// cronspec run, and every run Quartz missed is on a day a `W` entry chose.
fn quartz_w_defect(expr: &str, t0: i64, want: &str, z: &Zone) -> bool {
    let Ok(s) = parse(Dialect::Quartz, expr) else { return false };
    let want: Vec<i64> = want.split(' ').filter_map(|x| parse_datetime(x).map(|p| p.0)).collect();
    let Some(&last) = want.last() else { return false };
    let mut ours = Vec::new();
    let mut t = t0;
    while let Some(x) = s.next_after(t, z) {
        if x > last {
            break;
        }
        ours.push(x);
        t = x;
    }
    if !want.iter().all(|w| ours.contains(w)) {
        return false;
    }
    let missed: Vec<i64> = ours.into_iter().filter(|x| !want.contains(x)).collect();
    !missed.is_empty()
        && missed.iter().all(|&x| {
            let c = cronspec::civil::Civil::from_secs(x + z.offset_at(x) as i64);
            s.w_days(c.year, c.month).0 >> c.day & 1 == 1
        })
}

pub fn run_file(d: Dialect, path: &Path, zones: &mut HashMap<String, Zone>) -> Outcome {
    let text = fs::read_to_string(path).unwrap();
    let mut o = Outcome { cases: 0, accepted: 0, mismatches: Vec::new(), known: 0 };
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let c: Vec<&str> = line.split('\t').collect();
        assert_eq!(c.len(), 5, "{line}");
        let (zone, expr, start, n, want) = (c[0], c[1], c[2], c[3].parse::<usize>().unwrap(), c[4]);
        o.cases += 1;
        let z = zones.entry(zone.to_string()).or_insert_with(|| Zone::load(zone).unwrap());
        let t0 = parse_datetime(start).unwrap().0;
        let got = match parse(d, expr) {
            Err(e) => {
                if want == "!error" {
                    continue;
                }
                if known_deviation(d, expr, Some(e.kind)) {
                    o.known += 1;
                    continue;
                }
                format!("!error ({e})")
            }
            Ok(s) => {
                o.accepted += 1;
                let mut v = Vec::new();
                let mut t = t0;
                for _ in 0..n {
                    match s.next_after(t, z) {
                        Some(x) => {
                            v.push(Utc(x).to_string());
                            t = x;
                        }
                        None => break,
                    }
                }
                v.join(" ")
            }
        };
        if got != want && d == Dialect::Quartz && quartz_w_defect(expr, t0, want, z) {
            o.known += 1;
            continue;
        }
        if got != want {
            o.mismatches.push(format!("{zone}\t{expr}\t{start}\n      want {want}\n      got  {got}"));
        }
    }
    o
}

#[test]
fn conformance_suites() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("suite");
    let mut zones = HashMap::new();
    let mut total = 0;
    let mut bad = 0;
    for d in [Dialect::Cronie, Dialect::K8s, Dialect::Quartz] {
        let dir = root.join(d.name());
        let mut files: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
        files.sort();
        for f in files.into_iter().filter(|p| p.extension().is_some_and(|e| e == "tsv")) {
            let o = run_file(d, &f, &mut zones);
            println!(
                "suite {}/{}: {} cases, {} accepted, {} mismatches, {} known deviations",
                d.name(),
                f.file_stem().unwrap().to_string_lossy(),
                o.cases,
                o.accepted,
                o.mismatches.len(),
                o.known
            );
            for m in o.mismatches.iter().take(8) {
                println!("    {m}");
            }
            total += o.cases;
            bad += o.mismatches.len();
        }
    }
    println!("suite total: {total} cases, {bad} mismatches");
    assert_eq!(bad, 0);
}
