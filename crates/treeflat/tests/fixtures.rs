//! Synthetic answers in the shapes public data APIs send give exactly the
//! reviewed reports and tables in tests/data/*/NAME.expected.
//! TREEFLAT_BLESS=1 rewrites them (then review the diff).
mod common;

use common::{answers_in, data, opts_for};
use std::collections::BTreeSet;
use treeflat::{Check, ColumnKind, Merged, Options, Report, Table};

/// At most this many rows of a table are written to an expected file.
const SHOWN: usize = 15;

fn table(t: &Table) -> String {
    let mut s = String::new();
    for c in &t.columns {
        let kind = match (c.kind, c.why) {
            (ColumnKind::Number, _) => "number".to_string(),
            (ColumnKind::Text, None) => "text".to_string(),
            (ColumnKind::Text, Some(w)) => format!("text ({})", w.id()),
        };
        s.push_str(&format!("  {}\t{kind}\n", c.name));
    }
    s.push_str(&format!("rows: {}\n", t.rows.len()));
    let mut short = t.clone();
    short.rows.truncate(SHOWN);
    for line in short.to_tsv().lines() {
        s.push_str("| ");
        s.push_str(line);
        s.push('\n');
    }
    if t.rows.len() > SHOWN {
        s.push_str(&format!("| ... {} more rows\n", t.rows.len() - SHOWN));
    }
    s
}

fn describe(r: &Report) -> String {
    let mut s = String::from("findings:\n");
    for f in &r.findings {
        s.push_str(&format!(
            "  {} {} line {} x{}: {}\n",
            f.severity().as_str(),
            f.check.id(),
            f.line,
            f.count,
            f.message
        ));
    }
    s.push_str(&format!(
        "format: {}\nencoding: {}\ndeclared: {}\nrecord path: {}\nrecords: {}\n",
        r.format.map_or("-", |f| f.as_str()),
        r.encoding.map_or("-", |e| e.as_str()),
        r.declared_encoding.as_deref().unwrap_or("-"),
        r.record_path.as_deref().unwrap_or("-"),
        r.records
    ));
    let h = &r.header;
    let f = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".to_string());
    s.push_str(&format!(
        "header: resultCode={} resultMsg={} totalCount={} pageNo={} numOfRows={}\n",
        f(&h.result_code),
        f(&h.result_msg),
        f(&h.total_count),
        f(&h.page_no),
        f(&h.num_of_rows)
    ));
    if let Some(e) = &r.api_error {
        s.push_str(&format!("api error: {} | {} | {}\n", e.code, e.message, e.explain));
    }
    if !r.candidates.is_empty() {
        let c: Vec<String> = r.candidates.iter().map(|(p, n)| format!("{p} ({n})")).collect();
        s.push_str(&format!("lists: {}\n", c.join(", ")));
    }
    if !r.namespaces.is_empty() {
        let c: Vec<String> = r.namespaces.iter().map(|(p, u)| format!("{p}={u}")).collect();
        s.push_str(&format!("namespaces: {}\n", c.join(", ")));
    }
    s.push_str("columns:\n");
    s.push_str(&table(&r.table));
    s
}

fn check(name: &str, got: &str, expected: &std::path::Path, failures: &mut Vec<String>) {
    if std::env::var_os("TREEFLAT_BLESS").is_some() {
        std::fs::write(expected, got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(expected).unwrap_or_default();
    if want != got {
        let line = want
            .lines()
            .zip(got.lines())
            .position(|(a, b)| a != b)
            .unwrap_or(want.lines().count().min(got.lines().count()));
        failures.push(format!(
            "{name}: differs from {} at line {}:\n  want: {:?}\n  got:  {:?}",
            expected.display(),
            line + 1,
            want.lines().nth(line).unwrap_or(""),
            got.lines().nth(line).unwrap_or("")
        ));
    }
}

#[test]
fn fixtures_give_the_reviewed_reports() {
    let mut seen: BTreeSet<Check> = BTreeSet::new();
    let mut failures = Vec::new();
    let (mut files, mut rows) = (0, 0);
    for dir in ["answers", "edge"] {
        for p in answers_in(dir) {
            let r = treeflat::read(&std::fs::read(&p).unwrap(), &opts_for(&p));
            seen.extend(r.findings.iter().map(|f| f.check));
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            check(&name, &describe(&r), &p.with_file_name(format!("{name}.expected")), &mut failures);
            files += 1;
            rows += r.table.rows.len();
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let missing: Vec<&str> =
        Check::ALL.iter().filter(|c| !seen.contains(c) && **c != Check::DifferentPaths).map(|c| c.id()).collect();
    assert!(missing.is_empty(), "no fixture shows {missing:?}");
    println!(
        "fixtures: {files} answers give the reviewed reports and tables ({rows} rows); every check but different-paths shown"
    );
}

fn page(name: &str) -> Report {
    treeflat::read(&std::fs::read(data(&format!("pages/{name}"))).unwrap(), &Options::default())
}

#[test]
fn pages_merge_into_one_table() {
    let merge = |names: &[&str]| {
        let mut m = Merged::new();
        for n in names {
            m.add(page(n));
        }
        let (t, per_page, run) = m.finish();
        let mut s = String::new();
        for (i, f) in &per_page {
            s.push_str(&format!("  page {} {} {}: {}\n", names[*i], f.severity().as_str(), f.check.id(), f.message));
        }
        for f in &run {
            s.push_str(&format!("  run {} {}: {}\n", f.severity().as_str(), f.check.id(), f.message));
        }
        format!("== {}\nfindings:\n{s}columns:\n{}", names.join(" + "), table(&t))
    };
    let got = [
        merge(&["page1.json"]),
        merge(&["page1.json", "page2.json"]),
        merge(&["page1.json", "page2.xml"]),
        merge(&["page1.json", "other.json"]),
    ]
    .join("\n");
    let mut failures = Vec::new();
    check("pages", &got, &data("pages/merged.expected"), &mut failures);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(got.contains("run medium partial-page"), "one page of two is partial");
    assert!(got.contains("different-paths"));
    // Two pages of one answer make the table one page of all of it makes.
    let (one, _, _) = {
        let mut m = Merged::new();
        m.add(page("page1.json"));
        m.add(page("page2.json"));
        m.finish()
    };
    let mut whole = page("page1.json").table;
    whole.append(page("page2.json").table);
    assert_eq!(one, whole);
    println!(
        "fixtures: 2 pages (JSON + JSON, JSON + XML) merge into one 12-row table; a missing page and another answer are reported"
    );
}

#[test]
fn explain_covers_the_gateway_codes() {
    // data.go.kr's gateway table (selectErrCodePopupView.do, 2026-12-18): 23 and 29, and the
    // three names code 20 comes with.
    let per_second = treeflat::explain("23", "LIMITED_NUMBER_OF_SERVICE_REQUESTS_PER_SECOND_EXCEEDS_ERROR");
    assert!(per_second.contains("1초에"), "{per_second}");
    assert!(treeflat::explain("LIMITED_NUMBER_OF_SERVICE_REQUESTS_PER_SECOND_EXCEEDS_ERROR", "").contains("1초에"));
    assert!(treeflat::explain("22", "").contains("하루"));
    assert!(treeflat::explain("29", "").contains("차단된 IP"));
    assert!(treeflat::explain("20", "SERVICE_KEY_IS_NULL").contains("인증키가 없어요"));
    assert!(treeflat::explain("20", "PERMISSION_DENIED").contains("접근 권한"));
    let plain = treeflat::explain("20", "SERVICE ERROR");
    assert!(plain.contains("serviceKey") && plain.contains("활용 신청"), "{plain}");
    assert_eq!(treeflat::explain("05", ""), treeflat::explain("SERVICETIMEOUT_ERROR", ""));
}
