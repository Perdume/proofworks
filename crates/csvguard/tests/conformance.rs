//! `conformance/cases.jsonl` (written by research/csvguard/conformance.py from the real
//! readers): every model returns what its real reader returned, [`csvguard::parse`] gives
//! the recorded RFC 4180 table and [`csvguard::check`] the recorded rules.
mod support;

use csvguard::{Dialect, Profile, check, parse};
use support::json::{self, Json};

fn rows_of(j: &Json) -> Vec<Vec<Option<String>>> {
    j.arr().iter().map(|r| r.arr().iter().map(|f| f.str().map(String::from)).collect()).collect()
}

#[test]
fn cases_match_the_real_readers() {
    let data = include_str!("../conformance/cases.jsonl");
    let mut n = 0;
    for line in data.lines() {
        let case = json::parse(line);
        let id = case.get("id").unwrap().str().unwrap();
        let input = case.get("input").unwrap().str().unwrap();
        let rfc: Vec<Vec<Option<String>>> = parse(input.as_bytes())
            .rows()
            .into_iter()
            .map(|r| r.into_iter().map(|v| Some(String::from_utf8(v.into_owned()).unwrap())).collect())
            .collect();
        assert_eq!(rfc, rows_of(case.get("rfc").unwrap()), "{id}: RFC table");
        for (key, strict) in [("rules", false), ("strict_rules", true)] {
            let mut got: Vec<String> =
                check(input.as_bytes(), Profile { strict }).iter().map(|v| v.rule.code().to_string()).collect();
            got.sort();
            got.dedup();
            let want: Vec<String> = case.get(key).unwrap().arr().iter().map(|s| s.str().unwrap().to_string()).collect();
            assert_eq!(got, want, "{id}: {key}");
        }
        let readers = case.get("readers").unwrap();
        for d in Dialect::ALL {
            let rec = readers.get(d.id()).unwrap();
            let r = d.read(input);
            let want_rows = rows_of(rec.get("rows").unwrap());
            let count = match rec.get("row_count") {
                Some(Json::Num(c)) => *c as usize,
                _ => want_rows.len(),
            };
            assert_eq!(r.rows.len(), count, "{id}: {} row count", d.id());
            assert_eq!(r.rows[..want_rows.len()], want_rows[..], "{id}: {} rows", d.id());
            assert_eq!(r.error.as_deref(), rec.get("err").unwrap().str(), "{id}: {} error", d.id());
        }
        n += 1;
    }
    println!("conformance: {n} cases, models == recorded real readers, RFC tables and rules as recorded");
}
