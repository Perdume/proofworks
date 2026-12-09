//! The schedule bundle (cron_schedule, semver_check, license_check,
//! k8s_quantity) replayed against the engines' recorded oracle corpora,
//! through the same `Server::call` path as `tools/call`. Every structured
//! result is validated against the tool's output schema.
//!
//! Oracles behind the corpora: cronie, robfig/cron v3.0.1 and Quartz 2.5.2
//! (crates/cronspec/suite), node-semver 7.8.6 (crates/semverreq/tests),
//! npm spdx-expression-parse 5.0.0 and spdx-satisfies 6.0.1
//! (crates/spdx/tests), Kubernetes apimachinery v0.37.3
//! (crates/k8squantity/tests/data).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use mcpserve::json::{self, Json};
use mcpserve::{Server, schema};

mod semver_corpus {
    include!("../../semverreq/tests/corpus.rs");
}
mod spdx_corpus {
    include!("../../spdx/tests/corpus.rs");
}
mod spdx_sat_corpus {
    include!("../../spdx/tests/satisfies_corpus.rs");
}

fn server() -> &'static Server {
    static S: OnceLock<Server> = OnceLock::new();
    S.get_or_init(devfacts::server)
}

/// Call a tool; the result must be a success whose structured content
/// matches the declared output schema.
fn call(tool: &str, args: Json) -> Json {
    let s = server();
    let r = s.call(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"));
    assert!(!r.is_error, "{tool} {}: tool error: {}", json::to_string(&args), r.summary);
    assert!(!r.summary.is_empty());
    let out = r.structured.expect("structured result");
    let t = s.tools().iter().find(|t| t.name == tool).unwrap();
    if let Err(e) = schema::validate(t.output_schema.as_ref().unwrap(), &out) {
        panic!("{tool} {}: output schema: {e}", json::to_string(&args));
    }
    out
}

fn call_err(tool: &str, args: Json) -> String {
    let r = server().call(tool, &args).unwrap();
    assert!(r.is_error, "{tool} {} should be a tool error", json::to_string(&args));
    r.summary
}

fn get<'a>(v: &'a Json, path: &[&str]) -> &'a Json {
    path.iter().fold(v, |v, k| json::get(v, k).unwrap_or_else(|| panic!("missing {k} in {}", json::to_string(v))))
}

fn st<'a>(v: &'a Json, path: &[&str]) -> &'a str {
    json::as_str(get(v, path)).unwrap_or_else(|| panic!("{path:?} is not a string"))
}

fn bo(v: &Json, path: &[&str]) -> bool {
    json::as_bool(get(v, path)).unwrap_or_else(|| panic!("{path:?} is not a bool"))
}

fn arr<'a>(v: &'a Json, path: &[&str]) -> &'a [Json] {
    json::as_array(get(v, path)).unwrap_or_else(|| panic!("{path:?} is not an array"))
}

fn o(pairs: Vec<(&str, Json)>) -> Json {
    json::obj(pairs)
}

const CRONSPEC_SUITE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../cronspec/suite");
const K8SQ_DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../k8squantity/tests/data");

// ---------------------------------------------------------------------------
// cron_schedule
// ---------------------------------------------------------------------------

/// Every recorded run of the cronie, robfig/cron and Quartz conformance
/// suites, through the tool. Where cronspec deliberately keeps the documented
/// meaning instead of a reference implementation's defect (cronspec
/// FINDINGS.md, the same exceptions as crates/cronspec/tests/suite.rs), the
/// tool must say so: Quartz `W` days carry the `quartz-w` warning, erratic
/// Quartz fields and cronie's random `~` are reported as invalid.
#[test]
fn cron_schedule_replays_the_recorded_scheduler_runs() {
    let mut total = 0;
    for dialect in ["cronie", "k8s", "quartz"] {
        let (mut n, mut known) = (0, 0);
        for file in ["realistic", "dst", "random"] {
            let path = format!("{CRONSPEC_SUITE}/{dialect}/{file}.tsv");
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
            for line in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
                let f: Vec<&str> = line.split('\t').collect();
                let (zone, expr, start, count) = (f[0], f[1], f[2], f[3].parse::<u64>().unwrap());
                let expected = f.get(4).copied().unwrap_or("");
                let out = call(
                    "cron_schedule",
                    o(vec![
                        ("expression", json::s(expr)),
                        ("dialect", json::s(dialect)),
                        ("timezone", json::s(zone)),
                        ("from", json::s(start)),
                        ("count", json::n(count.clamp(1, 50))),
                    ]),
                );
                n += 1;
                if expected == "!error" {
                    assert!(!bo(&out, &["valid"]), "{dialect} {zone} {expr:?}: the scheduler rejects it, the tool accepted it");
                    assert!(arr(&out, &["runs"]).is_empty());
                    continue;
                }
                if !bo(&out, &["valid"]) {
                    let err = st(&out, &["error"]);
                    let deliberate = (dialect == "quartz" && err.contains("erratic")) || (dialect == "cronie" && expr.contains('~') && err.contains("unsupported"));
                    assert!(deliberate, "{dialect} {expr:?}: the scheduler accepts it, the tool says {err}");
                    known += 1;
                    continue;
                }
                let got: Vec<&str> = arr(&out, &["runs"]).iter().map(|r| st(r, &["utc"])).collect();
                let want: Vec<&str> = expected.split(' ').filter(|x| !x.is_empty()).collect();
                if got != want && dialect == "quartz" && expr.to_ascii_uppercase().contains('W') {
                    // Quartz 2.5.2 loses some W runs (FINDINGS F5): the tool keeps
                    // them, warns, and otherwise agrees.
                    assert!(finding(&out, "quartz-w").is_some(), "{expr:?}: W deviation without the quartz-w warning");
                    let last_got = *got.last().unwrap();
                    assert!(want.iter().filter(|w| **w <= last_got).all(|w| got.contains(w)), "{expr:?}: a Quartz run is missing");
                    known += 1;
                    continue;
                }
                assert_eq!(got, want, "{dialect} {zone} {expr:?} from {start}");
                if want.len() < count as usize {
                    assert!(!bo(&out, &["more_runs"]), "{dialect} {expr:?}: the scheduler has no more runs");
                }
            }
        }
        println!("oracle: cron_schedule == {dialect} recorded runs on {n} suite rows ({known} deliberate deviations, each reported)");
        total += n;
    }
    assert!(total > 10_000, "suite unexpectedly small: {total}");
}

/// Local times carry the zone's offset at that instant and name the weekday.
#[test]
fn cron_schedule_local_times_and_weekdays() {
    let out = call(
        "cron_schedule",
        o(vec![
            ("expression", json::s("0 9 * * 1-5")),
            ("dialect", json::s("github")),
            ("timezone", json::s("Asia/Seoul")),
            ("from", json::s("2026-01-01T00:00:00Z")),
            ("count", json::n(3)),
        ]),
    );
    let runs: Vec<(&str, &str, &str)> =
        arr(&out, &["runs"]).iter().map(|r| (st(r, &["utc"]), st(r, &["local"]), st(r, &["weekday"]))).collect();
    assert_eq!(
        runs,
        [
            ("2026-01-02T00:00:00Z", "2026-01-02T09:00:00+09:00", "Fri"),
            ("2026-01-05T00:00:00Z", "2026-01-05T09:00:00+09:00", "Mon"),
            ("2026-01-06T00:00:00Z", "2026-01-06T09:00:00+09:00", "Tue"),
        ]
    );
    // A wall-clock `from` is read in the zone.
    let out = call(
        "cron_schedule",
        o(vec![
            ("expression", json::s("0 9 * * *")),
            ("dialect", json::s("cronie")),
            ("timezone", json::s("Asia/Seoul")),
            ("from", json::s("2026-01-01T09:00")),
            ("count", json::n(1)),
        ]),
    );
    assert_eq!(st(&arr(&out, &["runs"])[0], &["local"]), "2026-01-02T09:00:00+09:00");
    // prev lists runs before `from`, newest first.
    let out = call(
        "cron_schedule",
        o(vec![
            ("expression", json::s("30 2 * * *")),
            ("dialect", json::s("k8s")),
            ("timezone", json::s("America/New_York")),
            ("from", json::s("2026-03-08T12:00:00Z")),
            ("count", json::n(2)),
            ("direction", json::s("prev")),
        ]),
    );
    let got: Vec<&str> = arr(&out, &["runs"]).iter().map(|r| st(r, &["local"])).collect();
    assert_eq!(got, ["2026-03-07T02:30:00-05:00", "2026-03-06T02:30:00-05:00"]);
}

fn finding<'a>(out: &'a Json, code: &str) -> Option<&'a Json> {
    arr(out, &["findings"]).iter().find(|f| st(f, &["code"]) == code)
}

fn witness_run<'a>(f: &'a Json, dialect: &str) -> Option<&'a str> {
    arr(f, &["witness", "runs"]).iter().find(|r| st(r, &["dialect"]) == dialect).and_then(|r| json::as_str(get(r, &["next_run"])))
}

/// The examples SELECTION.md names as what models get wrong.
#[test]
fn cron_schedule_catches_the_documented_mistakes() {
    // Day-of-month and day-of-week: AND in crontab (field starts with `*`), OR in Kubernetes.
    let args = |d: &str| {
        o(vec![("expression", json::s("0 8 */3 * 1")), ("dialect", json::s(d)), ("from", json::s("2026-01-01T00:00:00Z")), ("count", json::n(1))])
    };
    let cronie = call("cron_schedule", args("cronie"));
    let k8s = call("cron_schedule", args("k8s"));
    assert_eq!(st(&arr(&cronie, &["runs"])[0], &["utc"]), "2026-01-19T08:00:00Z");
    assert_eq!(st(&arr(&k8s, &["runs"])[0], &["utc"]), "2026-01-01T08:00:00Z");
    assert_eq!(st(&cronie, &["day_rule", "rule"]), "and");
    assert_eq!(st(&k8s, &["day_rule", "rule"]), "or");
    let f = finding(&cronie, "runs-differ").expect("runs-differ warning");
    assert_eq!(st(f, &["severity"]), "warning");
    assert_eq!(witness_run(f, "k8s"), Some("2026-01-01T08:00:00+00:00"));
    assert_eq!(witness_run(f, "cronie"), Some("2026-01-19T08:00:00+00:00"));

    // Spring forward: cron runs the skipped 02:30 at 03:00, Kubernetes skips the day.
    let args = |d: &str| {
        o(vec![
            ("expression", json::s("30 2 * * *")),
            ("dialect", json::s(d)),
            ("timezone", json::s("America/New_York")),
            ("from", json::s("2026-03-07T12:00:00Z")),
            ("count", json::n(1)),
        ])
    };
    let cronie = call("cron_schedule", args("cronie"));
    let k8s = call("cron_schedule", args("k8s"));
    assert_eq!(st(&arr(&cronie, &["runs"])[0], &["local"]), "2026-03-08T03:00:00-04:00");
    assert_eq!(st(&arr(&k8s, &["runs"])[0], &["local"]), "2026-03-09T02:30:00-04:00");
    let f = finding(&k8s, "dst-differs").expect("dst-differs warning");
    assert_eq!(witness_run(f, "k8s"), Some("2026-03-09T02:30:00-04:00"));
    assert_eq!(witness_run(f, "cronie"), Some("2026-03-08T03:00:00-04:00"));
    assert_eq!(st(&k8s, &["dst", "policy"]), "robfig");
    assert!(bo(&k8s, &["dst", "zone_has_dst"]));

    // Quartz weekday 2-6 is Mon-Fri; crontab 2-6 is Tue-Sat.
    let q = call(
        "cron_schedule",
        o(vec![("expression", json::s("0 0 12 ? * 2-6")), ("dialect", json::s("quartz")), ("from", json::s("2026-01-01T00:00:00Z"))]),
    );
    let dow = arr(&q, &["fields"]).iter().find(|f| st(f, &["field"]) == "day_of_week").unwrap();
    assert_eq!(st(dow, &["values"]), "Mon-Fri");
    assert!(finding(&q, "sunday-is-1").is_some());
    let c = call("cron_schedule", o(vec![("expression", json::s("0 12 * * 2-6")), ("dialect", json::s("cronie"))]));
    let dow = arr(&c, &["fields"]).iter().find(|f| st(f, &["field"]) == "day_of_week").unwrap();
    assert_eq!(st(dow, &["values"]), "Tue-Sat");

    // GitHub: 5-minute floor.
    let g = call("cron_schedule", o(vec![("expression", json::s("*/2 * * * *")), ("dialect", json::s("github"))]));
    assert!(finding(&g, "github-interval").is_some());

    // Quartz `#`, `L`, `W` read in words.
    let q = call("cron_schedule", o(vec![("expression", json::s("0 0 8 ? * 6#3")), ("dialect", json::s("quartz"))]));
    let dow = arr(&q, &["fields"]).iter().find(|f| st(f, &["field"]) == "day_of_week").unwrap();
    assert_eq!(st(dow, &["special"]), "the third Friday of the month");
}

#[test]
fn cron_schedule_invalid_input() {
    // Rejected by the dialect: a result (valid=false) that says which dialects accept it.
    let out = call("cron_schedule", o(vec![("expression", json::s("0 9 * * 7")), ("dialect", json::s("k8s"))]));
    assert!(!bo(&out, &["valid"]));
    assert!(st(&out, &["error"]).contains("7 is not accepted"), "{}", st(&out, &["error"]));
    assert_eq!(get(&out, &["fields"]), &Json::Null);
    let r = server().call("cron_schedule", &o(vec![("expression", json::s("0 9 * * 7")), ("dialect", json::s("k8s"))])).unwrap();
    assert!(r.summary.contains("valid in cronie"), "{}", r.summary);
    // Bad arguments: tool errors the model can act on.
    assert!(call_err("cron_schedule", o(vec![("expression", json::s("* * * * *")), ("dialect", json::s("cronie")), ("timezone", json::s("Mars/Olympus"))]))
        .contains("IANA name"));
    assert!(call_err("cron_schedule", o(vec![("expression", json::s("* * * * *")), ("dialect", json::s("cronie")), ("from", json::s("2026-13-01T00:00"))]))
        .contains("RFC 3339"));
    assert!(call_err("cron_schedule", o(vec![("expression", json::s("* * * * *")), ("dialect", json::s("vixie2"))])).contains("dialect"));
    assert!(call_err("cron_schedule", o(vec![("expression", json::s("* * * * *")), ("dialect", json::s("cronie")), ("count", json::n(51))]))
        .contains("maximum"));
}

// ---------------------------------------------------------------------------
// semver_check
// ---------------------------------------------------------------------------

/// node-semver's satisfies on the 9274-case corpus, one call per range.
#[test]
fn semver_check_matches_node_satisfies() {
    let mut by_range: BTreeMap<&str, Vec<(&str, bool, bool)>> = BTreeMap::new();
    for c in semver_corpus::CASES {
        by_range.entry(c.range).or_default().push((c.v, c.valid, c.sat));
    }
    let mut n = 0;
    for (range, cases) in &by_range {
        for chunk in cases.chunks(1000) {
            let out = call(
                "semver_check",
                o(vec![("range", json::s(*range)), ("versions", json::strs(chunk.iter().map(|c| c.0)))]),
            );
            assert_eq!(bo(&out, &["valid"]), chunk[0].1, "range {range:?} validity");
            for (r, (v, _, sat)) in arr(&out, &["results"]).iter().zip(chunk) {
                assert_eq!(st(r, &["version"]), *v);
                assert_eq!(bo(r, &["satisfies"]), *sat, "{v} in {range:?}");
                n += 1;
            }
        }
    }
    println!("oracle: semver_check satisfies == node-semver on {n} cases ({} ranges)", by_range.len());
}

/// node-semver's `new Range(r).range` and maxSatisfying.
#[test]
fn semver_check_matches_node_desugar_and_max() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../semverreq/tests/data/desugar.tsv")).unwrap();
    let (mut r, mut m) = (0, 0);
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "R" => {
                let out = call("semver_check", o(vec![("range", json::s(f[1])), ("versions", json::arr(vec![]))]));
                assert_eq!(bo(&out, &["valid"]), f[2] == "1", "{:?}", f[1]);
                if f[2] == "1" {
                    assert_eq!(st(&out, &["desugared"]), f[3], "{:?}", f[1]);
                    let sets: Vec<String> = arr(&out, &["comparator_sets"])
                        .iter()
                        .map(|s| json::as_array(s).unwrap().iter().map(|c| json::as_str(c).unwrap()).collect::<Vec<_>>().join(" "))
                        .collect();
                    assert_eq!(sets.join("||"), f[3]);
                } else {
                    assert_eq!(get(&out, &["desugared"]), &Json::Null);
                }
                r += 1;
            }
            "M" => {
                let out = call("semver_check", o(vec![("range", json::s(f[1])), ("versions", json::strs(f[3..].iter().copied()))]));
                let want = if f[2] == "-" { Json::Null } else { json::s(f[2]) };
                assert_eq!(get(&out, &["max_satisfying"]), &want, "maxSatisfying {:?}", f[1]);
                m += 1;
            }
            _ => {}
        }
    }
    println!("oracle: semver_check desugared == node-semver range on {r} ranges, max_satisfying on {m} pools");
}

#[test]
fn semver_check_explains_the_documented_mistakes() {
    let out = call(
        "semver_check",
        o(vec![("range", json::s("^1.2.0")), ("versions", json::strs(["1.3.0-beta", "1.9.9", "2.0.0", "1.2", "v1.2.0"]))]),
    );
    let reasons: Vec<(&str, bool, &str)> =
        arr(&out, &["results"]).iter().map(|r| (st(r, &["version"]), bo(r, &["satisfies"]), st(r, &["reason"]))).collect();
    assert_eq!(
        reasons,
        [
            ("1.3.0-beta", false, "prerelease_excluded"),
            ("1.9.9", true, "satisfies"),
            ("2.0.0", false, "outside_range"),
            ("1.2", false, "invalid_version"),
            ("v1.2.0", true, "satisfies"),
        ]
    );
    assert_eq!(st(&out, &["desugared"]), ">=1.2.0 <2.0.0-0");
    assert_eq!(st(&out, &["max_satisfying"]), "1.9.9");
    assert!(arr(&out, &["notes"]).iter().any(|n| json::as_str(n).unwrap().contains("prerelease rule")));

    for (range, desugared) in [("^0.2.3", ">=0.2.3 <0.3.0-0"), ("^0.0.3", ">=0.0.3 <0.0.4-0"), ("1.0", ">=1.0.0 <1.1.0-0"), ("*", "")] {
        let out = call("semver_check", o(vec![("range", json::s(range)), ("versions", json::arr(vec![]))]));
        assert_eq!(st(&out, &["desugared"]), desugared, "{range}");
    }
    let out = call("semver_check", o(vec![("range", json::s("1.0")), ("versions", json::arr(vec![]))]));
    assert!(arr(&out, &["notes"]).iter().any(|n| json::as_str(n).unwrap().contains("Cargo")));

    // An invalid range is a fact, not a tool error.
    let out = call("semver_check", o(vec![("range", json::s("v=1.2.3")), ("versions", json::strs(["1.2.3"]))]));
    assert!(!bo(&out, &["valid"]));
    assert_eq!(st(&arr(&out, &["results"])[0], &["reason"]), "invalid_range");
}

// ---------------------------------------------------------------------------
// license_check
// ---------------------------------------------------------------------------

/// npm spdx-expression-parse validity and AST on the 11471-case corpus.
#[test]
fn license_check_matches_npm_parse() {
    let mut n = 0;
    for c in spdx_corpus::CASES {
        let out = call("license_check", o(vec![("expression", json::s(c.input))]));
        assert_eq!(bo(&out, &["valid"]), c.valid, "{:?}", c.input);
        if c.valid {
            assert_eq!(st(&out, &["ast"]), c.ast, "{:?}", c.input);
            // the infix form parses back to the same tree
            let again = call("license_check", o(vec![("expression", get(&out, &["normalized"]).clone())]));
            assert_eq!(st(&again, &["ast"]), c.ast);
        } else {
            assert!(!arr(&out, &["problems"]).is_empty(), "{:?}: invalid but no problem reported", c.input);
        }
        n += 1;
    }
    println!("oracle: license_check valid + ast == npm spdx-expression-parse on {n} expressions");
}

/// npm spdx-satisfies on the 8028-case corpus.
#[test]
fn license_check_matches_npm_satisfies() {
    let (mut n, mut errors) = (0, 0);
    for c in spdx_sat_corpus::CASES {
        let args = o(vec![("expression", json::s(c.expr)), ("approved", json::strs(c.licenses.iter().copied()))]);
        let r = server().call("license_check", &args).unwrap();
        if c.valid {
            let out = call("license_check", args);
            assert_eq!(json::as_bool(get(&out, &["satisfies"])), Some(c.result), "{:?} with {:?}", c.expr, c.licenses);
            // satisfied_by, when given, is an alternative that is itself approved
            if let Some(by) = json::as_array(get(&out, &["satisfied_by"])) {
                let joined = by.iter().map(|x| json::as_str(x).unwrap()).collect::<Vec<_>>().join(" AND ");
                assert_eq!(spdx::satisfies(&joined, c.licenses), Ok(true));
            }
        } else if r.is_error {
            errors += 1; // an approved entry is an AND/OR expression or invalid
        } else {
            // spdx-satisfies threw: either the expression is invalid, or it is
            // valid for npm's parser 5.0.0 but not for the 3.0.1 parser that
            // spdx-satisfies uses (lower-case operators), or spdx-compare threw
            // on a GFDL-*-invariants-or-later id; no verdict either way.
            let out = call("license_check", args);
            assert_eq!(get(&out, &["satisfies"]), &Json::Null, "{:?}: the oracle threw but the tool evaluated it", c.expr);
            if bo(&out, &["valid"]) {
                assert!(arr(&out, &["notes"]).iter().any(|n| json::as_str(n).unwrap().contains("spdx-satisfies 6.0.1")), "{:?}", c.expr);
            }
        }
        n += 1;
    }
    println!("oracle: license_check satisfies == npm spdx-satisfies on {n} cases ({errors} rejected policies)");
}

#[test]
fn license_check_explains_the_documented_mistakes() {
    let problem = |expr: &str| {
        let out = call("license_check", o(vec![("expression", json::s(expr))]));
        assert!(!bo(&out, &["valid"]), "{expr}");
        let p = &arr(&out, &["problems"])[0];
        (st(p, &["token"]).to_string(), json::as_str(get(p, &["suggestion"])).map(String::from))
    };
    assert_eq!(problem("mit"), ("mit".into(), Some("MIT".into())));
    assert_eq!(problem("Apache 2.0"), ("Apache 2.0".into(), Some("Apache-2.0".into())));
    assert_eq!(problem("GPLv3"), ("GPLv3".into(), Some("GPL-3.0-only".into())));
    assert_eq!(problem("GPL-2.0 +").0, "+");
    assert_eq!(problem("GPL-2.0-only WITH MIT").0, "MIT");

    let out = call("license_check", o(vec![("expression", json::s("GPL-3.0 OR MIT"))]));
    let l = &arr(&out, &["licenses"])[0];
    assert!(bo(l, &["deprecated"]));
    assert_eq!(st(l, &["replacement"]), "GPL-3.0-only or GPL-3.0-or-later");
    let out = call("license_check", o(vec![("expression", json::s("GPL-2.0+"))]));
    assert_eq!(st(&arr(&out, &["licenses"])[0], &["replacement"]), "GPL-2.0-or-later");

    // AND binds tighter than OR.
    let out = call("license_check", o(vec![("expression", json::s("MIT OR Apache-2.0 AND BSD-3-Clause"))]));
    assert_eq!(st(&out, &["ast"]), "(or MIT (and Apache-2.0 BSD-3-Clause))");

    // Policy: which alternative passes and what the others lack.
    let out = call(
        "license_check",
        o(vec![
            ("expression", json::s("(MIT AND GPL-3.0) OR (Apache-2.0 AND BSD-3-Clause)")),
            ("approved", json::strs(["MIT", "BSD-3-Clause", "GPL-2.0-or-later"])),
        ]),
    );
    assert!(bo(&out, &["satisfies"]));
    assert_eq!(json::to_string(get(&out, &["satisfied_by"])), r#"["MIT","GPL-3.0"]"#);
    let alt = &arr(&out, &["alternatives"])[1];
    assert_eq!(json::to_string(get(alt, &["missing"])), r#"["Apache-2.0"]"#);

    // A bad policy is a tool error naming the entry.
    assert!(call_err("license_check", o(vec![("expression", json::s("MIT")), ("approved", json::strs(["MIT OR ISC"]))])).contains("MIT OR ISC"));
    assert!(call_err("license_check", o(vec![("expression", json::s("MIT")), ("approved", json::strs(["mit"]))])).contains("did you mean MIT"));
    assert!(call_err("license_check", o(vec![("expression", json::s("MIT")), ("approved", json::strs(["GPL-2.0 with Classpath-exception-2.0"]))]))
        .contains("upper-case WITH"));
    // Valid for npm's package.json check, but npm's policy check throws on lower-case operators.
    let out = call("license_check", o(vec![("expression", json::s("MIT or ISC")), ("approved", json::strs(["MIT"]))]));
    assert!(bo(&out, &["valid"]));
    assert_eq!(get(&out, &["satisfies"]), &Json::Null);
    assert!(arr(&out, &["notes"]).iter().any(|n| json::as_str(n).unwrap().contains("`MIT OR ISC`")));
    // spdx-satisfies throws when it compares a GFDL invariants range with any other license.
    let out = call("license_check", o(vec![("expression", json::s("MIT")), ("approved", json::strs(["GFDL-1.3-invariants-or-later"]))]));
    assert_eq!(get(&out, &["satisfies"]), &Json::Null);
    assert!(arr(&out, &["notes"]).iter().any(|n| json::as_str(n).unwrap().contains("compares GFDL-1.3-invariants-or-later")));
    let out = call(
        "license_check",
        o(vec![("expression", json::s("GFDL-1.3-invariants-or-later")), ("approved", json::strs(["GFDL-1.3-invariants-or-later"]))]),
    );
    assert_eq!(get(&out, &["satisfies"]), &Json::Bool(true));
}

// ---------------------------------------------------------------------------
// k8s_quantity
// ---------------------------------------------------------------------------

/// (negative, digits without trailing zeros, power of ten) of a decimal
/// string such as `-0.025`, `1500` or `1.23e-38`.
fn decimal_key(s: &str) -> (bool, String, i64) {
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let (mant, e) = match s.split_once('e') {
        Some((m, e)) => (m, e.parse::<i64>().unwrap()),
        None => (s, 0),
    };
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    let mut digits = format!("{int}{frac}");
    let mut exp = e - frac.len() as i64;
    let lead = digits.len() - digits.trim_start_matches('0').len();
    digits.drain(..lead);
    while digits.ends_with('0') {
        digits.pop();
        exp += 1;
    }
    if digits.is_empty() {
        return (false, "0".into(), 0);
    }
    (neg, digits, exp)
}

fn unesc(s: &str) -> Option<String> {
    String::from_utf8(k8squantity::harness::unesc(s)).ok()
}

/// apimachinery's parse, String(), format, exact value, Value() and
/// MilliValue() on the recorded corpora, in batches of 100.
#[test]
fn k8s_quantity_matches_apimachinery() {
    let mut n = 0;
    for file in ["realistic", "boundary", "random-r4", "fuzz", "exhaustive4"] {
        // exhaustive4 has 111k rows: every 7th keeps the gate fast and still covers all shapes.
        n += replay_k8s_parse(&format!("{K8SQ_DATA}/{file}.tsv"), if file == "exhaustive4" { 7 } else { 1 });
    }
    println!("oracle: k8s_quantity == apimachinery parse/String()/Value()/MilliValue() on {n} strings");
}

/// Fresh quantities and pairs labelled live by the Go oracle
/// (research/devfacts/schedule/live-k8s.sh sets DEVFACTS_K8SQ_FRESH); skipped otherwise.
#[test]
fn k8s_quantity_matches_fresh_apimachinery_labels() {
    let Ok(dir) = std::env::var("DEVFACTS_K8SQ_FRESH") else { return };
    let n = replay_k8s_parse(&format!("{dir}/fresh.tsv"), 1);
    let m = replay_k8s_cmp(&format!("{dir}/fresh-pairs.tsv"));
    assert!(n > 0 && m > 0, "no fresh rows in {dir}");
    println!("oracle: k8s_quantity == apimachinery on {n} fresh strings and Cmp on {m} fresh pairs (labelled live)");
}

/// Replays one `oracle parse` TSV through the tool; returns the rows checked.
fn replay_k8s_parse(path: &str, step: usize) -> usize {
    let mut n = 0;
    {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let rows: Vec<Vec<&str>> = text
            .lines()
            .map(|l| l.split('\t').collect::<Vec<_>>())
            .filter(|f| f.len() > 1 && f[1] != "PANIC" && !f.contains(&"PANIC") && !f.contains(&"TOO-LARGE"))
            .collect();
        let rows: Vec<(String, &Vec<&str>)> = rows.iter().step_by(step).filter_map(|f| unesc(f[0]).map(|s| (s, f))).collect();
        for chunk in rows.chunks(100) {
            let out = call("k8s_quantity", o(vec![("quantities", json::strs(chunk.iter().map(|(s, _)| s.clone())))]));
            for (q, (input, f)) in arr(&out, &["quantities"]).iter().zip(chunk) {
                assert_eq!(st(q, &["input"]), input);
                if f[1] == "ERR" {
                    assert!(!bo(q, &["valid"]), "{input:?} is rejected by apimachinery");
                    assert!(st(q, &["error"]).starts_with("rejected by apimachinery"));
                } else {
                    assert!(bo(q, &["valid"]), "{input:?} is accepted by apimachinery");
                    assert_eq!(Some(st(q, &["canonical"]).to_string()), unesc(f[2]), "String() of {input:?}");
                    assert_eq!(st(q, &["format"]), f[4], "format of {input:?}");
                    assert_eq!(st(q, &["value"]), f[8], "Value() of {input:?}");
                    assert_eq!(st(q, &["milli_value"]), f[9], "MilliValue() of {input:?}");
                    let scale: i64 = f[7].parse().unwrap();
                    let (neg, digits) = match f[6].strip_prefix('-') {
                        Some(d) => (true, d),
                        None => (false, f[6]),
                    };
                    let want = decimal_key(&format!("{}{digits}e{}", if neg { "-" } else { "" }, -scale));
                    assert_eq!(decimal_key(st(q, &["exact"])), want, "exact value of {input:?}");
                }
                n += 1;
            }
        }
    }
    n
}

/// apimachinery's Cmp on the recorded pairs.
#[test]
fn k8s_quantity_order_matches_apimachinery_cmp() {
    let n = replay_k8s_cmp(&format!("{K8SQ_DATA}/pairs.tsv"));
    println!("oracle: k8s_quantity order == apimachinery Cmp on {n} pairs");
}

/// Replays one `oracle pairs` TSV (a, b, Cmp, ...) through the tool's order.
fn replay_k8s_cmp(path: &str) -> usize {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut n = 0;
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 3 || f[2] == "SKIP" || f[2] == "PANIC" {
            continue;
        }
        let (Some(a), Some(b)) = (unesc(f[0]), unesc(f[1])) else { continue };
        let out = call("k8s_quantity", o(vec![("quantities", json::strs([a.clone(), b.clone()]))]));
        let groups: Vec<Vec<&str>> =
            arr(&out, &["order"]).iter().map(|g| json::as_array(g).unwrap().iter().map(|x| json::as_str(x).unwrap()).collect()).collect();
        let got = if groups.len() == 1 {
            "0"
        } else if groups[0][0] == a && a != b {
            "-1"
        } else {
            "1"
        };
        if a != b {
            assert_eq!(got, f[2], "Cmp({a:?}, {b:?})");
        }
        n += 1;
    }
    n
}

#[test]
fn k8s_quantity_explains_the_documented_mistakes() {
    let out = call("k8s_quantity", o(vec![("quantities", json::strs(["1Gi", "1G", "500m", "0.5", "1.5Gi", "1e3", "1k", "1KB", "1000E"]))]));
    let q = |i: usize| &arr(&out, &["quantities"])[i];
    assert_eq!(st(q(0), &["exact"]), "1073741824");
    assert_eq!(st(q(1), &["exact"]), "1000000000");
    assert_eq!(st(q(3), &["canonical"]), "500m");
    assert_eq!(st(q(4), &["canonical"]), "1536Mi");
    assert!(!bo(q(7), &["valid"]));
    assert_eq!(st(q(8), &["canonical"]), "1");
    assert!(arr(q(8), &["findings"]).iter().any(|f| st(f, &["code"]) == "round-trip-changes-value"));
    assert_eq!(json::to_string(get(&out, &["order"])), r#"[["500m","0.5"],["1e3","1k"],["1G"],["1Gi"],["1.5Gi"],["1000E"]]"#);
    let r = server().call("k8s_quantity", &o(vec![("quantities", json::strs(["1G", "1Gi"]))])).unwrap();
    assert!(r.summary.contains("Order: 1G < 1Gi"), "{}", r.summary);
}

#[test]
fn tools_are_registered_with_schemas_and_hints() {
    let s = server();
    for name in ["cron_schedule", "semver_check", "license_check", "k8s_quantity"] {
        let t = s.tools().iter().find(|t| t.name == name).unwrap_or_else(|| panic!("{name} is not registered"));
        assert!(t.output_schema.is_some(), "{name}: outputSchema is required");
        assert!(t.annotations.read_only && t.annotations.idempotent && !t.annotations.destructive && !t.annotations.open_world);
        assert!(t.description.len() > 200, "{name}: the description must say when to call it");
        check_closed_objects(name, "inputSchema", &t.input_schema);
        check_closed_objects(name, "outputSchema", t.output_schema.as_ref().unwrap());
    }
}

/// Every object schema that lists `properties` also says whether others are
/// allowed, so a client never has to guess (the devfacts schema rule).
fn check_closed_objects(tool: &str, path: &str, schema: &Json) {
    match schema {
        Json::Object(members) => {
            let has = |k: &str| members.iter().any(|(key, _)| key == k);
            if has("properties") {
                assert!(has("additionalProperties"), "{tool}: {path} lists properties without additionalProperties");
            }
            for (key, value) in members {
                check_closed_objects(tool, &format!("{path}.{key}"), value);
            }
        }
        Json::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                check_closed_objects(tool, &format!("{path}[{i}]"), item);
            }
        }
        _ => {}
    }
}
