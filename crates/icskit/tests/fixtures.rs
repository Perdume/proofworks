//! The fixture files (research/icskit/make_fixtures.py) give exactly the
//! reviewed findings in tests/data/*/NAME.expected, and the exporter files
//! read to the events their apps show.
mod common;

use common::*;
use icskit::{Date, Severity};

fn findings_text(r: &icskit::Report) -> String {
    r.findings.iter().map(|f| format!("{} {} {} {}\n", f.severity().as_str(), f.check.id(), f.line, f.count)).collect()
}

#[test]
fn every_fixture_gives_its_reviewed_findings() {
    let mut n = 0;
    let mut rules = std::collections::BTreeSet::new();
    for dir in ["export", "lint"] {
        for p in files_in(&data(dir), "ics") {
            let r = icskit::read(&std::fs::read(&p).unwrap());
            let want = std::fs::read_to_string(p.with_extension("expected")).unwrap();
            assert_eq!(findings_text(&r), want, "{}", p.display());
            rules.extend(r.findings.iter().map(|f| f.check));
            n += 1;
        }
    }
    // Every check is exercised by some fixture, except the line-level ones
    // the other tests cover (fold.rs, robustness.rs).
    let missing: Vec<&str> = icskit::Check::ALL.iter().filter(|c| !rules.contains(c)).map(|c| c.id()).collect();
    assert_eq!(missing, Vec::<&str>::new(), "checks no fixture shows");
    println!("fixtures: {n} files give their reviewed findings; all {} checks shown", icskit::Check::ALL.len());
}

#[test]
fn exporter_files_read_as_the_apps_show_them() {
    let read = |name: &str| icskit::read(&std::fs::read(data(name)).unwrap());
    let d = |y, m, dd| Date::new(y, m, dd).unwrap();

    let g = read("export/google.ics");
    assert_eq!(g.calendars[0].name.as_deref(), Some("우리 반 일정"));
    let ev: Vec<_> = g.events().collect();
    assert_eq!(ev.len(), 3);
    assert_eq!((ev[0].summary.as_deref(), ev[0].last_day()), (Some("개학식"), Some(d(2026, 3, 2))));
    assert_eq!(ev[1].location.as_deref(), Some("본관 3층 시청각실, 서울 중구"));
    assert!(ev[1].description.as_deref().unwrap().ends_with("방과후학교 수강 신청 안내가 있으니 많은 참석 바랍니다. 주차 공간이 좁으니 대중교통을 이용해 주세요.\n문의: 교무실 02-123-4567"));
    assert_eq!(ev[1].rrule_canonical.as_deref(), Some("BYDAY=MO;COUNT=4;FREQ=WEEKLY;WKST=SU"));
    assert_eq!(ev[1].alarms[0].trigger.as_deref(), Some("-P0DT0H30M0S"));
    assert_eq!((ev[2].start.as_ref().map(|w| w.date), ev[2].last_day()), (Some(d(2026, 7, 23)), Some(d(2026, 8, 26))));

    let a = read("export/apple.ics");
    let ev: Vec<_> = a.events().collect();
    assert_eq!(ev[0].summary.as_deref(), Some("크리스마스 이브 저녁 🎄"));
    assert_eq!(ev[0].location.as_deref(), Some("서울특별시 중구 세종대로 110\n서울시청"));
    assert_eq!(ev[0].start.as_ref().unwrap().tzid(), Some("Asia/Seoul"));
    assert_eq!(ev[1].categories, vec!["가족", "기념일"]);

    let o = read("export/outlook.ics");
    let ev: Vec<_> = o.events().collect();
    assert_eq!(ev[0].start.as_ref().unwrap().tzid(), Some("Korea Standard Time"));
    assert_eq!(ev[0].summary.as_deref(), Some("주간 회의"));
    assert_eq!(ev[0].description.as_deref(), Some("안건: 예산 검토, 일정 조율\n장소는 바뀔 수 있습니다.\n"));

    let s = read("export/school-site.ics");
    assert!(s.findings.iter().all(|f| f.severity() == Severity::Low));
    assert_eq!(s.events().nth(1).unwrap().last_day(), Some(d(2026, 5, 5)));
}

#[test]
fn split_utf8_file_still_reads_its_text() {
    let r = icskit::read(&std::fs::read(data("lint/split-utf8.ics")).unwrap());
    let e = r.events().next().unwrap();
    assert_eq!(e.summary.as_deref(), Some("학부모 상담 주간 안내 (1학년 담임 선생님과 개별 상담 일정을 잡아 주세요)"));
    assert!(!e.description.as_deref().unwrap().contains('\u{FFFD}'));
}

#[test]
fn loose_events_are_still_listed() {
    let r = icskit::read(&std::fs::read(data("lint/loose-events.ics")).unwrap());
    assert_eq!(r.events().count(), 1);
    assert_eq!(r.calendars[0].line, 0);
}

#[test]
fn json_is_one_line_with_balanced_brackets() {
    for dir in ["export", "lint"] {
        for p in files_in(&data(dir), "ics") {
            let j = icskit::read(&std::fs::read(&p).unwrap()).to_json();
            assert!(!j.contains('\n'));
            assert!(balanced(&j), "{}: {j}", p.display());
        }
    }
}

/// Brackets outside strings balance and strings close (a cheap JSON check).
pub fn balanced(j: &str) -> bool {
    let mut depth: Vec<char> = Vec::new();
    let mut in_str = false;
    let mut esc = false;
    for c in j.chars() {
        if in_str {
            match (esc, c) {
                (true, _) => esc = false,
                (false, '\\') => esc = true,
                (false, '"') => in_str = false,
                (false, c) if (c as u32) < 0x20 => return false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' | '[' => depth.push(c),
            '}' => {
                if depth.pop() != Some('{') {
                    return false;
                }
            }
            ']' => {
                if depth.pop() != Some('[') {
                    return false;
                }
            }
            _ => {}
        }
    }
    !in_str && depth.is_empty()
}
