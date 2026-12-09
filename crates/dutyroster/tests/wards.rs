//! The product on three fixture wards (enough, tight, short of staff), fixed cells,
//! contradicting hard rules, the printable workbook and malformed input.

mod oracle;

use dutyroster::model::{self, Model, Roster, check, model_from_json, roster_from_json, roster_to_json};
use dutyroster::{SolveOptions, Status, capacity, pin_problems, solve, stats, wasm, xlsx};

/// The engine's verdict equals the product's own checker (the test oracle) on `r`.
fn same_as_oracle(m: &Model, r: &Roster) {
    let (c, o) = (check(m, r), oracle::check(m, r));
    assert_eq!((c.cost, c.hard_units), (o.cost, o.hard_units), "engine check vs oracle\n{c:#?}\n{o:#?}");
}

const POLLS: u64 = 4000;

fn ward(name: &str) -> (String, Model) {
    let src = std::fs::read_to_string(format!("tests/data/ward-{name}.json")).unwrap();
    let m = model_from_json(&src).unwrap();
    (src, m)
}

fn run(m: &Model) -> dutyroster::Solved {
    let mut t = 0.0;
    let mut now = || {
        t += 0.001;
        t
    };
    let mut last = None;
    let s = solve(m, &SolveOptions { polls: Some(POLLS), ..SolveOptions::default() }, &mut now, &mut |c, _| {
        if let Some(l) = last {
            assert!(c < l, "progress must only report better rosters");
        }
        last = Some(c);
    })
    .unwrap();
    if let (Some(r), Some(c)) = (&s.roster, &s.check) {
        assert_eq!(&check(m, r), c, "the report's check is the checker's");
        same_as_oracle(m, r);
    }
    s
}

#[test]
fn enough_and_tight_wards_keep_every_hard_rule() {
    for name in ["enough", "tight"] {
        let (_, m) = ward(name);
        assert_eq!(capacity(&m).short(), 0, "{name}");
        let s = run(&m);
        assert!(matches!(s.status, Status::Optimal | Status::Best), "{name}: {:?}", s.status);
        let c = s.check.as_ref().unwrap();
        assert!(
            c.valid(),
            "{name}: hard rules broken: {:?}",
            c.violations.iter().filter(|v| v.hard).collect::<Vec<_>>()
        );
        assert_eq!(s.cost, Some(c.cost), "{name}: solver cost = checker cost");
        assert!(c.violations.iter().all(|v| v.rule != "cover_min"), "{name}: no shortfall when there is room");
        // every hard request (leave) holds
        let r = s.roster.as_ref().unwrap();
        for q in m.requests.iter().filter(|q| q.hard) {
            assert_eq!(r.cells[q.who][q.day], q.code, "{name}: hard request");
        }
        eprintln!("{name}: {:?}, cost {}, {} improvements", s.status, c.cost, s.improvements);
    }
}

#[test]
fn short_ward_gets_a_roster_with_shortfalls_listed() {
    let (_, m) = ward("short");
    let cap = capacity(&m);
    assert_eq!((cap.needed, cap.possible, cap.short()), (308, 240, 68));
    let s = run(&m);
    let c = s.check.as_ref().expect("a roster even when staff are short");
    assert!(c.valid(), "hard rules still hold");
    let short: usize = c.violations.iter().filter(|v| v.rule == "cover_min").map(|v| v.how_much).sum();
    let extra_work: usize =
        c.violations.iter().filter(|v| v.rule == "off_count" && v.kind == "too_few").map(|v| v.how_much).sum();
    // what is not staffed is listed, and what is staffed came out of days off
    assert!(short > 0, "shortfalls must be listed");
    assert!(
        short + extra_work >= cap.short(),
        "short {short} + days off taken {extra_work} cover the gap {}",
        cap.short()
    );
    let texts: Vec<String> = c.violations.iter().filter(|v| v.rule == "cover_min").map(|v| v.text.clone()).collect();
    assert!(texts.iter().all(|t| t.contains("명 부족")), "{texts:?}");
    eprintln!("short: {} people-shifts short, {} days off worked; e.g. {}", short, extra_work, texts[0]);
}

#[test]
fn fixed_cells_stay_and_the_rest_is_solved_again() {
    let (_, mut m) = ward("enough");
    let first = run(&m).roster.unwrap();
    // A head nurse fixes 12 cells by hand: alternate people get a day off or a day shift.
    let off = m.off();
    let mut pins = Vec::new();
    for k in 0..12 {
        let p = (k * 7) % m.people.len();
        let d = (k * 5 + 3) % m.days;
        let code = if first.cells[p][d] == off { 0 } else { off };
        pins.push(model::Pin { who: p, day: d, code });
    }
    m.pins = pins.clone();
    let s = run(&m);
    let r = s.roster.as_ref().unwrap();
    for pin in &pins {
        assert_eq!(r.cells[pin.who][pin.day], pin.code, "fixed cell {pin:?} changed");
    }
    assert!(s.check.as_ref().unwrap().violations.iter().all(|v| v.rule != "pin"));
    // whichever way it ends, it never needs to break a fixed cell
    assert!(matches!(s.status, Status::Optimal | Status::Best | Status::Conflict));
}

#[test]
fn contradicting_hard_rules_give_the_least_bad_roster_and_name_the_conflict() {
    let (_, mut m) = ward("enough");
    // N on the 5th and D on the 6th, both "must": N then D is forbidden (hard).
    m.requests.push(model::Request { who: 0, day: 4, code: 2, hard: true });
    m.requests.push(model::Request { who: 0, day: 5, code: 0, hard: true });
    let s = run(&m);
    assert_eq!(s.status, Status::Conflict);
    let c = s.check.as_ref().unwrap();
    assert_eq!(
        c.hard_units,
        1,
        "exactly one hard unit broken: {:?}",
        c.violations.iter().filter(|v| v.hard).collect::<Vec<_>>()
    );
    let broken: Vec<String> = c.violations.iter().filter(|v| v.hard).map(|v| v.text.clone()).collect();
    eprintln!("conflict: {broken:?}");
    assert!(broken[0].contains("N→D") || broken[0].contains("요청이 지켜지지 않음"), "{broken:?}");
}

#[test]
fn a_fixed_cell_on_a_shift_the_person_cannot_work_is_refused() {
    let (src, m) = ward("enough");
    let who = m.people.iter().position(|p| !p.cannot.is_empty()).unwrap();
    let mut m2 = m.clone();
    m2.pins.push(model::Pin { who, day: 0, code: m.people[who].cannot[0] });
    assert_eq!(pin_problems(&m2).len(), 1);
    assert!(pin_problems(&m2)[0].contains("할 수 없게"));
    let j = model::model_to_json(&m2);
    let mut now = || 0.0;
    let e = wasm::solve_json(&j, "{}", &mut now, &mut |_, _, _| {}).unwrap_err();
    assert!(e.contains("할 수 없게"), "{e}");
    assert!(wasm::solve_json(&src, "{\"polls\":10}", &mut now, &mut |_, _, _| {}).is_ok());
}

#[test]
fn hand_edits_are_rechecked() {
    let (src, m) = ward("enough");
    let r = run(&m).roster.unwrap();
    let mut edited = r.clone();
    // put the first person on N then D: forbidden, and the cover of that day changes
    edited.cells[0][9] = 2;
    edited.cells[0][10] = 0;
    let j = wasm::check_op(&src, &roster_to_json(&m, &edited)).unwrap();
    let rep = dutyroster::json::parse(&j).unwrap();
    assert_eq!(rep.get("valid").and_then(dutyroster::json::Json::as_bool), Some(false));
    assert!(j.contains("N→D"), "{j}");
    // and the original is fine
    let j0 = wasm::check_op(&src, &roster_to_json(&m, &r)).unwrap();
    assert!(j0.contains("\"valid\":true"));
}

fn read_xlsx(bytes: &[u8]) -> Vec<ooxml::reader::Sheet> {
    let z = zipkit::read::Archive::open(bytes).expect("zip");
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    for e in &z.entries {
        let name = String::from_utf8(e.name.clone()).unwrap();
        parts.push((name, z.extract(bytes, e, 1 << 30).expect("member")));
    }
    let refs: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    ooxml::reader::read(&refs).expect("workbook")
}

#[test]
fn workbook_reads_back_cell_for_cell() {
    let (_, m) = ward("tight");
    let r = run(&m).roster.unwrap();
    let bytes = xlsx(&m, &r, "2027년 1월 근무표");
    assert_eq!(bytes, xlsx(&m, &r, "2027년 1월 근무표"), "deterministic");
    let sheets = read_xlsx(&bytes);
    assert_eq!(sheets.len(), 2);
    let roster = &sheets[0];
    let text = |row: usize, col: usize| -> String {
        match roster.rows.get(row).and_then(|r| r.get(col)) {
            Some(ooxml::reader::Cell::Text(s)) => s.clone(),
            Some(ooxml::reader::Cell::Number(s)) => s.clone(),
            _ => String::new(),
        }
    };
    assert_eq!(text(0, 0), "2027년 1월 근무표");
    let st = stats(&m, &r);
    for (p, person) in m.people.iter().enumerate() {
        assert_eq!(text(2 + p, 0), person.name);
        for d in 0..m.days {
            assert_eq!(text(2 + p, 2 + d), m.code_name(r.cells[p][d]));
        }
        assert_eq!(text(2 + p, 2 + m.days + m.off()), st[p].off.to_string());
    }
    let problems = &sheets[1];
    assert_eq!(problems.rows.len(), 1 + check(&m, &r).violations.len() + 2);
}

#[test]
fn malformed_input_never_panics() {
    let (src, m) = ward("tight");
    let roster = roster_to_json(&m, &Roster { cells: vec![vec![m.off(); m.days]; m.people.len()] });
    let mut seed = 0x1234_5678_9abc_def1u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut parsed = 0;
    for _ in 0..3000 {
        let mut b = src.clone().into_bytes();
        for _ in 0..(1 + next() % 4) {
            let i = (next() as usize) % b.len();
            b[i] = b"0123456789-,:[]{}\"NDEO x"[(next() % 24) as usize];
        }
        let s = String::from_utf8_lossy(&b);
        if let Ok(m2) = model_from_json(&s) {
            parsed += 1;
            let (w, _) = model::encode(&m2).unwrap();
            assert!(w.num_vars() > 0);
            let mut r = Roster { cells: vec![vec![m2.off(); m2.days]; m2.people.len()] };
            same_as_oracle(&m2, &r);
            for (p, row) in r.cells.iter_mut().enumerate() {
                for (d, c) in row.iter_mut().enumerate() {
                    *c = (p * 7 + d * 3 + (next() as usize)) % m2.codes();
                }
            }
            same_as_oracle(&m2, &r);
            for v in &check(&m2, &r).violations {
                assert!(!v.text.is_empty());
            }
            let _ = roster_from_json(&m2, &roster);
        }
        let mut rb = roster.clone().into_bytes();
        let i = (next() as usize) % rb.len();
        rb[i] = b"[]\",NO"[(next() % 6) as usize];
        let _ = roster_from_json(&m, &String::from_utf8_lossy(&rb));
    }
    assert!(parsed > 100, "mutations should often still parse ({parsed})");
    for bad in
        ["", "{}", "[]", "{\"start\":\"2027-02-30\"}", "{\"start\":\"2027-01-01\",\"shifts\":[],\"people\":[{}]}"]
    {
        assert!(model_from_json(bad).is_err(), "{bad}");
    }
}
