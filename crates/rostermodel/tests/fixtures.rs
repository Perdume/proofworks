//! Positive and negative fixtures for every rule kind: the checker finds exactly the expected
//! violations (kind, person, day, units), messages read right, and the encoding with the
//! roster pinned costs exactly what the checker says (lowest and highest cost alike).

mod common;

use common::*;
use rostermodel::{Model, ViolationKind as K, check, encode};
use satkit::maxsat::Outcome;

const BASE: &str = r#""shifts": ["D", "E", "N", {"id": "O", "name": "휴무", "work": false}],
  "people": [{"name": "가", "grades": ["경력"]}, {"name": "나"}, {"name": "다", "grades": ["경력"]}]"#;

type Want = (K, Option<usize>, Option<u32>, u64);

fn model(days: u32, extra: &str, rules: &str) -> Model {
    let text = format!(r#"{{"days": {days}, {extra} {BASE}, "rules": [{rules}]}}"#);
    Model::from_json(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// Check `rows` against `m`: violations as expected, and the pinned encoding agrees.
fn case(m: &Model, rows: &[&str], want: &[Want]) -> Vec<String> {
    let r = roster_from(m, rows);
    let rep = check(m, &r).unwrap();
    let got: Vec<Want> = rep.violations.iter().map(|v| (v.kind, v.who, v.day, v.how_much)).collect();
    assert_eq!(
        got,
        want,
        "rows {rows:?}\nmessages {:?}",
        rep.violations.iter().map(|v| &v.message).collect::<Vec<_>>()
    );
    let (w, dec) = encode(m).unwrap();
    let res = solve(&w, &pin(&dec, m, &r), None);
    if rep.feasible() {
        assert_eq!(res.outcome, Outcome::Optimum);
        assert_eq!(res.cost, Some(rep.cost), "pinned cost, rows {rows:?}");
        assert_eq!(max_cost(&w, &pin(&dec, m, &r)), Some(rep.cost), "pinned highest cost, rows {rows:?}");
    } else {
        assert_eq!(res.outcome, Outcome::HardUnsat, "rows {rows:?}");
    }
    rep.violations.iter().map(|v| v.message.clone()).collect()
}

#[test]
fn cover() {
    let m = model(3, "", r#"{"type": "cover", "shift": "D", "min": 2, "max": 2, "weight": 10}"#);
    case(&m, &["DDO", "DOD", "ODD"], &[]);
    let msgs = case(
        &m,
        &["DDD", "DOO", "DON"],
        &[(K::Over, None, Some(1), 1), (K::Short, None, Some(2), 1), (K::Short, None, Some(3), 1)],
    );
    assert_eq!(msgs[..2], ["1일 D: 1명 초과 (최대 2명, 배정 3명)", "2일 D: 1명 부족 (필요 2명, 배정 1명)"]);
    case(
        &m,
        &["OOO", "OOO", "OOD"],
        &[(K::Short, None, Some(1), 2), (K::Short, None, Some(2), 2), (K::Short, None, Some(3), 1)],
    );
    // Hard: the same shortfall makes the roster infeasible.
    let h = model(2, "", r#"{"type": "cover", "shift": ["D", "E"], "min": 2}"#);
    case(&h, &["DE", "EE", "OO"], &[]);
    let msgs = case(&h, &["DE", "OO", "OO"], &[(K::Short, None, Some(1), 1), (K::Short, None, Some(2), 1)]);
    assert_eq!(msgs[0], "1일 D/E: 1명 부족 (필요 2명, 배정 1명)");
}

#[test]
fn cover_grade_and_days() {
    // Grade: at least one 경력 (가, 다) on N.
    let m = model(2, "", r#"{"type": "cover", "shift": "N", "grade": "경력", "min": 1, "weight": 3}"#);
    case(&m, &["NO", "OO", "ON"], &[]);
    let msgs = case(&m, &["NO", "ON", "OO"], &[(K::Short, None, Some(2), 1)]);
    assert_eq!(msgs, ["2일 N 경력: 1명 부족 (필요 1명, 배정 0명)"]);
    // Weekend only: day 1 is a Friday, days 2-3 the weekend, day 4 a holiday Monday.
    let w = model(
        4,
        r#""first_weekday": "fri", "holidays": [4],"#,
        r#"{"type": "cover", "shift": "D", "min": 1, "days": "weekend", "weight": 1}"#,
    );
    case(&w, &["ODDO", "OOOO", "OOOO"], &[]);
    case(&w, &["DOOD", "OOOO", "OOOO"], &[(K::Short, None, Some(2), 1), (K::Short, None, Some(3), 1)]);
    let h = model(
        4,
        r#""first_weekday": "fri", "holidays": [4],"#,
        r#"{"type": "cover", "shift": "D", "min": 1, "days": "weekend_or_holiday", "weight": 1}"#,
    );
    case(&h, &["ODDO", "OOOO", "OOOO"], &[(K::Short, None, Some(4), 1)]);
    let l = model(4, "", r#"{"type": "cover", "shift": "D", "min": 1, "days": [1, 3], "weight": 1}"#);
    case(&l, &["DODO", "OOOO", "OOOO"], &[]);
    case(&l, &["ODOD", "OOOO", "OOOO"], &[(K::Short, None, Some(1), 1), (K::Short, None, Some(3), 1)]);
}

#[test]
fn forbid() {
    let m = model(
        4,
        "",
        r#"{"type": "forbid", "pattern": ["N", "D"]}, {"type": "forbid", "pattern": ["N", "O", "D"], "weight": 2}"#,
    );
    case(&m, &["NNOO", "DDDD", "EEEE"], &[]);
    let msgs =
        case(&m, &["NDOO", "NODE", "EEEE"], &[(K::Forbid, Some(0), Some(1), 1), (K::Forbid, Some(1), Some(1), 1)]);
    assert_eq!(msgs, ["가: 1일~2일 금지된 순서 N→D", "나: 1일~3일 금지된 순서 N→O→D"]);
    // History: the previous month ended on N, so D on day 1 breaks N→D.
    let h = Model::from_json(
        r#"{"days": 2, "shifts": ["D", "N", "O"], "people": [{"name": "가", "history": ["D", "N"]}],
            "rules": [{"type": "forbid", "pattern": ["N", "D"], "weight": 1}, {"type": "forbid", "pattern": [["D", "N"], "N", "D"], "weight": 5}]}"#,
    )
    .unwrap();
    let msgs = case(&h, &["DO"], &[(K::Forbid, Some(0), Some(1), 1), (K::Forbid, Some(0), Some(1), 1)]);
    assert_eq!(msgs[0], "가: 지난달~1일 금지된 순서 N→D");
    case(&h, &["OD"], &[]);
}

#[test]
fn max_run() {
    let m = model(5, "", r#"{"type": "max_run", "shift": "N", "max": 2, "weight": 4}"#);
    case(&m, &["NNONN", "OOOOO", "DDDDD"], &[]);
    let msgs = case(&m, &["NNNOO", "NNNNN", "DDDDD"], &[(K::Run, Some(0), Some(3), 1), (K::Run, Some(1), Some(3), 3)]);
    assert_eq!(msgs[1], "나: 1일~5일 N 5일 연속 (최대 2일)");
    // Working days in a row (every working shift).
    let w = model(5, "", r#"{"type": "max_run", "shift": "work", "max": 3, "weight": 1}"#);
    case(&w, &["DENOD", "DDDDO", "OOOOO"], &[(K::Run, Some(1), Some(4), 1)]);
    // History counts toward the run: two N last month, so N on day 1 is the third.
    let h = Model::from_json(
        r#"{"days": 3, "shifts": ["N", "O"], "people": [{"name": "가", "history": ["N", "N"]}, {"name": "나", "history": ["N", "N", "N", "N"]}],
            "rules": [{"type": "max_run", "shift": "N", "max": 2, "weight": 1}]}"#,
    )
    .unwrap();
    // 나's run of four in the history is last month's; only windows ending this month count.
    let msgs = case(&h, &["NOO", "NOO"], &[(K::Run, Some(0), Some(1), 1), (K::Run, Some(1), Some(1), 1)]);
    assert_eq!(msgs[0], "가: 지난달~1일 N 3일 연속 (최대 2일)");
    case(&h, &["ONN", "OOO"], &[]);
}

#[test]
fn rest_after() {
    let m = model(5, "", r#"{"type": "rest_after", "shift": "N", "rest_days": 2, "weight": 3}"#);
    case(&m, &["NNOOD", "DNOOE", "DDDDN"], &[]);
    let msgs = case(
        &m,
        &["NODOO", "NDDOO", "OONEO"],
        &[(K::Rest, Some(0), Some(3), 1), (K::Rest, Some(1), Some(2), 2), (K::Rest, Some(2), Some(4), 1)],
    );
    assert_eq!(msgs[0], "가: 1일에 끝난 N 뒤 O 2일이 필요한데 1일 모자람 (3일 D)");
    let h = Model::from_json(
        r#"{"days": 3, "shifts": ["D", "N", {"id": "O", "work": false}], "people": [{"name": "가", "history": ["N"]}],
            "rules": [{"type": "rest_after", "shift": "N", "rest_days": 2}]}"#,
    )
    .unwrap();
    let msgs = case(&h, &["DOD"], &[(K::Rest, Some(0), Some(1), 1)]);
    assert_eq!(msgs[0], "가: 지난달에 끝난 N 뒤 O 2일이 필요한데 1일 모자람 (1일 D)");
    case(&h, &["OOD"], &[]);
    case(&h, &["NNO"], &[]); // the block goes on to day 2; day 3 is off and day 4 is past the end
}

#[test]
fn rest_after_block_end_violation_counts_day_after() {
    let h = Model::from_json(
        r#"{"days": 4, "shifts": ["D", "N", {"id": "O", "work": false}], "people": ["가"],
            "rules": [{"type": "rest_after", "shift": "N", "rest_days": 2, "weight": 1}]}"#,
    )
    .unwrap();
    case(&h, &["NNDO"], &[(K::Rest, Some(0), Some(3), 1)]);
}

#[test]
fn count() {
    let m = model(5, "", r#"{"type": "count", "shift": "off", "min": 2, "max": 3, "weight": 2}"#);
    case(&m, &["DDDOO", "OOODD", "ODOEO"], &[]);
    let msgs = case(
        &m,
        &["DDDDO", "OOOOD", "NNNNN"],
        &[(K::TooFew, Some(0), None, 1), (K::TooMany, Some(1), None, 1), (K::TooFew, Some(2), None, 2)],
    );
    assert_eq!(msgs[0], "가: O 1일, 최소 2일보다 1일 적음");
    // Weekend work at most 1 (days 1 and 2 are Saturday and Sunday).
    let w = model(
        3,
        r#""first_weekday": "sat","#,
        r#"{"type": "count", "shift": "work", "max": 1, "days": "weekend", "label": "주말 근무"}"#,
    );
    case(&w, &["DOD", "ONN", "OOO"], &[]);
    let msgs = case(&w, &["DEO", "OOO", "OOO"], &[(K::TooMany, Some(0), None, 1)]);
    assert_eq!(msgs[0], "[주말 근무] 가: 주말 근무 2일, 최대 1일보다 1일 많음");
}

#[test]
fn request() {
    let m = model(
        3,
        "",
        r#"{"type": "request", "who": "나", "day": 2, "shift": "O", "weight": 5},
        {"type": "request", "who": "가", "day": 1, "shift": "N", "want": false},
        {"type": "request", "who": "다", "day": 3, "shift": ["D", "E"]}"#,
    );
    case(&m, &["DNN", "DOD", "NNE"], &[]);
    let msgs = case(
        &m,
        &["NDD", "DDD", "OOO"],
        &[(K::Request, Some(1), Some(2), 1), (K::Request, Some(0), Some(1), 1), (K::Request, Some(2), Some(3), 1)],
    );
    assert_eq!(
        msgs,
        [
            "나: 2일 O 요청이 지켜지지 않음 (배정 D)",
            "가: 1일 N 빼 달라는 요청이 지켜지지 않음 (배정 N)",
            "다: 3일 D/E 요청이 지켜지지 않음 (배정 O)",
        ]
    );
}

#[test]
fn fair() {
    let m = model(4, "", r#"{"type": "fair", "shift": "N", "weight": 2}"#);
    case(&m, &["NNOO", "ONNO", "OONN"], &[]);
    let msgs = case(&m, &["NNNO", "OONO", "OOOO"], &[(K::Unfair, None, None, 3)]);
    assert_eq!(msgs[0], "N 횟수 차이 3 (가장 많은 가 3일, 가장 적은 다 0일)");
    // Only among 경력 (가 and 다); 나 is not compared.
    let g = model(4, "", r#"{"type": "fair", "shift": "N", "grade": "경력", "weight": 1}"#);
    case(&g, &["NOOO", "NNNN", "OONO"], &[]);
    // Weekend work spread.
    let w =
        model(4, r#""first_weekday": "sat","#, r#"{"type": "fair", "shift": "work", "days": "weekend", "weight": 1}"#);
    case(&w, &["DDOO", "DOOO", "OODD"], &[(K::Unfair, None, None, 2)]);
}

#[test]
fn cannot_and_switches() {
    let m = Model::from_json(
        r#"{"days": 2, "shifts": ["D", "N", "O"], "people": [{"name": "가", "cannot": ["N"]}, "나"],
            "rules": [{"type": "cover", "shift": "N", "min": 1, "weight": 0}, {"type": "count", "shift": "N", "max": 0, "people": ["나"], "weight": 1}]}"#,
    )
    .unwrap();
    // Weight 0 switches the cover rule off; the count rule applies only to 나.
    case(&m, &["DO", "OO"], &[]);
    let msgs = case(&m, &["NO", "NN"], &[(K::Cannot, Some(0), Some(1), 1), (K::TooMany, Some(1), None, 2)]);
    assert_eq!(msgs[0], "가: 1일 N 불가 근무");
}
