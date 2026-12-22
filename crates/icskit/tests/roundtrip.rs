//! Calendars written by icskit read back exactly, with no finding.
mod common;

use common::*;
use icskit::{Check, Clock, Date, NewCalendar, NewEvent, Span, Time, When, Zone};

fn norm(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

fn clean(s: &str) -> String {
    norm(&s.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t')).collect::<String>())
}

#[test]
fn random_calendars_read_back_exactly() {
    let seeds: u64 = std::env::var("ICSKIT_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000);
    let mut events = 0usize;
    let mut octets = 0usize;
    for seed in 0..seeds {
        let mut rng = Rng(seed);
        let cal = calendar(&mut rng, seed as usize);
        let ics = icskit::write(&cal).unwrap_or_else(|e| panic!("seed {seed}: {e:?}"));
        octets += ics.len();
        // Byte-level: CRLF only, 75 octets, UTF-8 on every physical line.
        assert!(!ics.replace("\r\n", "").contains(['\r', '\n']), "seed {seed}: a bare CR or LF");
        for l in ics.split("\r\n") {
            assert!(l.len() <= 75, "seed {seed}: {} octets", l.len());
        }
        let r = icskit::read(ics.as_bytes());
        let floating = cal.clock == Clock::Floating;
        for f in &r.findings {
            assert!(floating && f.check == Check::FloatingTime, "seed {seed}: {f:?}\n{ics}");
        }
        assert_eq!(r.calendars.len(), 1);
        let got = &r.calendars[0];
        assert_eq!(got.name.as_deref().map(norm), cal.name.as_deref().map(clean), "seed {seed}");
        assert_eq!(got.events.len(), cal.events.len());
        let mut uids = std::collections::BTreeSet::new();
        for (want, ev) in cal.events.iter().zip(&got.events) {
            assert!(uids.insert(ev.uid.clone().unwrap()), "seed {seed}: UID repeated");
            assert_eq!(ev.summary.as_deref().map(norm), Some(clean(&want.summary)), "seed {seed}");
            let opt = |s: &str| if s.trim().is_empty() { None } else { Some(clean(s)) };
            assert_eq!(ev.location.as_deref().map(norm), opt(&want.location), "seed {seed}");
            assert_eq!(ev.description.as_deref().map(norm), opt(&want.description), "seed {seed}");
            let cats: Vec<String> = want.categories.iter().map(|c| clean(c)).filter(|c| !c.trim().is_empty()).collect();
            assert_eq!(ev.categories, cats, "seed {seed}");
            assert_eq!(ev.alarms.len(), want.alarms.len());
            match want.span {
                Span::Days { first, last } => {
                    assert!(ev.all_day());
                    assert_eq!(ev.start, Some(When::date(first)));
                    assert_eq!(ev.last_day(), Some(last), "seed {seed}");
                    assert_eq!(ev.end, Some(When::date(last.add_days(1).unwrap())));
                }
                Span::Timed { start, end } => {
                    let zone = match &cal.clock {
                        Clock::Fixed { tzid, .. } => Zone::Tzid(tzid.clone()),
                        Clock::Utc => Zone::Utc,
                        Clock::Floating => Zone::Floating,
                    };
                    assert_eq!(ev.start, Some(When::at(start.0, start.1, zone.clone())));
                    // An end equal to the start is written as no end at all.
                    let end = end.filter(|e| *e != start);
                    assert_eq!(ev.end, end.map(|(d, t)| When::at(d, t, zone.clone())));
                    let (d, t) = end.unwrap_or(start);
                    assert_eq!(ev.effective_end(), Some(When::at(d, t, zone)));
                }
            }
            let rule = want.rrule.as_ref().map(|r| icskit::parse_rrule(r).unwrap().canonical());
            assert_eq!(ev.rrule_canonical, rule);
            events += 1;
        }
        // The same input always gives the same bytes.
        assert_eq!(icskit::write(&cal).unwrap(), ics);
    }
    println!("roundtrip: {seeds} random calendars, {events} events, {} KB read back exactly with no finding", octets / 1024);
}

#[test]
fn uids_do_not_move_when_other_events_are_added() {
    let d = |m, d| Date::new(2026, m, d).unwrap();
    let stamp = (d(1, 1), Time::new(0, 0, 0).unwrap());
    let a = NewEvent::new(Span::Days { first: d(3, 2), last: d(3, 2) }, "개학식");
    let b = NewEvent::new(Span::Days { first: d(3, 2), last: d(3, 2) }, "개학식"); // same day and title
    let c = NewEvent::new(Span::Days { first: d(4, 1), last: d(4, 3) }, "중간고사");
    let uids = |evs: Vec<NewEvent>| -> Vec<String> {
        let mut cal = NewCalendar::new(Clock::seoul(), stamp);
        cal.events = evs;
        let r = icskit::read(icskit::write(&cal).unwrap().as_bytes());
        assert!(r.findings.is_empty(), "{:?}", r.findings);
        r.events().map(|e| e.uid.clone().unwrap()).collect()
    };
    let one = uids(vec![a.clone(), b.clone()]);
    let two = uids(vec![c.clone(), a.clone(), b.clone()]);
    assert_ne!(one[0], one[1], "two equal events get two UIDs");
    assert_eq!(one, two[1..], "adding an event in front keeps the others' UIDs");
}

#[test]
fn two_calendars_do_not_share_uids() {
    let d = |m, d| Date::new(2026, m, d).unwrap();
    let uid = |name: Option<&str>, ev: &NewEvent| -> String {
        let mut cal = NewCalendar::new(Clock::seoul(), (d(1, 1), Time::new(0, 0, 0).unwrap()));
        cal.name = name.map(String::from);
        cal.events.push(ev.clone());
        icskit::read(icskit::write(&cal).unwrap().as_bytes()).events().next().unwrap().uid.clone().unwrap()
    };
    let name = Some("가람초 학사일정");
    let ev = NewEvent::new(Span::Days { first: d(3, 2), last: d(3, 2) }, "입학식");
    let ours = uid(name, &ev);
    assert_eq!(ours, uid(name, &ev));
    assert_ne!(ours, uid(Some("한빛중 학사일정"), &ev), "the same day and title in another school's calendar");
    assert_ne!(ours, uid(None, &ev));
    // Importing a corrected table again: a new place or memo keeps the UID,
    // a new date or title makes another event.
    let moved = NewEvent { location: "강당".into(), description: "10시까지".into(), alarms: vec![10], ..ev.clone() };
    assert_eq!(ours, uid(name, &moved));
    assert_ne!(ours, uid(name, &NewEvent { span: Span::Days { first: d(3, 3), last: d(3, 3) }, ..ev.clone() }));
    assert_ne!(ours, uid(name, &NewEvent { summary: "입학식(변경)".into(), ..ev.clone() }));
}

/// `s` with control characters, a line of its own and every character with a
/// meaning in content lines after it.
fn hostile(s: &str) -> String {
    format!("{s}\u{1}\r\nX-INJECTED:1\u{85}\n;=,:\\\"^n\u{7f}")
}

#[test]
fn no_value_starts_a_line_of_its_own() {
    let d = Date::new(2026, 3, 9).unwrap();
    let t = |h| Time::new(h, 0, 0).unwrap();
    let clock = Clock::Fixed { tzid: hostile("Asia/Seoul"), offset_secs: 9 * 3600, abbr: hostile("KST") };
    let mut cal = NewCalendar::new(clock, (d, t(0)));
    cal.name = Some(hostile("달력"));
    cal.prodid = hostile("-//a//b//KO");
    let mut ev = NewEvent::new(Span::Timed { start: (d, t(15)), end: Some((d, t(16))) }, &hostile("제목"));
    ev.location = hostile("장소");
    ev.description = hostile("메모");
    ev.categories = vec![hostile("분류")];
    ev.alarms = vec![10];
    ev.uid = Some(hostile("uid"));
    cal.events.push(ev);
    let ics = icskit::write(&cal).unwrap();
    assert!(!ics.replace("\r\n", "").contains(char::is_control), "a control character in\n{ics}");
    assert!(!ics.contains("\r\nX-INJECTED"), "{ics}");
    let r = icskit::read(ics.as_bytes());
    assert!(r.findings.is_empty(), "{:?}\n{ics}", r.findings);
    let got = &r.calendars[0];
    let ev = &got.events[0];
    let same = |got: Option<&str>, given: &str| assert_eq!(got, Some(clean(&hostile(given)).as_str()), "{ics}");
    same(got.name.as_deref(), "달력");
    same(got.prodid.as_deref(), "-//a//b//KO");
    same(got.timezones.first().map(String::as_str), "Asia/Seoul");
    same(ev.start.as_ref().and_then(When::tzid), "Asia/Seoul");
    same(ev.uid.as_deref(), "uid");
    same(ev.summary.as_deref(), "제목");
    same(ev.location.as_deref(), "장소");
    same(ev.description.as_deref(), "메모");
    same(ev.categories.first().map(String::as_str), "분류");
}

#[test]
fn an_rrule_is_written_as_it_was_checked() {
    let d = Date::new(2026, 3, 9).unwrap();
    let write = |rule: &str| {
        let mut cal = NewCalendar::new(Clock::seoul(), (d, Time::new(0, 0, 0).unwrap()));
        let mut ev = NewEvent::new(Span::Days { first: d, last: d }, "반복");
        ev.rrule = Some(rule.to_string());
        cal.events.push(ev);
        icskit::write(&cal)
    };
    // Dropping characters would change the rule, and a line break in it would
    // write the caller's text as a line of the file.
    for bad in [
        "FREQ=DAILY;X-NOTE=1\r\nATTENDEE:mailto:a@example.com",
        "FREQ=DAILY;X-NOTE=1\nEND:VEVENT",
        "FREQ=DAILY\r\n;COUNT=3",
        "FREQ=DAILY;\tCOUNT=3",
        "FREQ=DAILY;X-NOTE=\u{1}",
        "FREQ=DAILY;X-NOTE=\u{85}1",
    ] {
        let errs = write(bad).expect_err(bad);
        assert!(errs.len() == 1 && errs[0].event == 0 && errs[0].message.contains("제어 문자"), "{bad:?}: {errs:?}");
        assert!(icskit::parse_rrule(bad).is_err(), "{bad:?}");
    }
    for (given, line) in [
        ("FREQ=WEEKLY;COUNT=10;BYDAY=MO,WE\n", "RRULE:FREQ=WEEKLY;COUNT=10;BYDAY=MO,WE"),
        // A reader that does not trim takes ` COUNT` for another part and
        // repeats the event for ever.
        (" freq=weekly; count=3 ;;byday=mo,we; ", "RRULE:FREQ=WEEKLY;COUNT=3;BYDAY=MO,WE"),
        // FREQ comes first (RFC 5545 §3.3.10).
        ("COUNT=3;FREQ=DAILY;X-Note=a b", "RRULE:FREQ=DAILY;COUNT=3;X-NOTE=a b"),
    ] {
        let ics = write(given).unwrap();
        assert!(ics.contains(&format!("\r\n{line}\r\n")), "{given:?}:\n{ics}");
        assert!(icskit::read(ics.as_bytes()).findings.is_empty(), "{given:?}");
    }
}

#[test]
fn an_event_that_ends_as_it_starts_has_no_dtend() {
    // DTEND MUST be later than DTSTART; without one the event ends as it
    // starts (RFC 5545 §3.6.1, §3.8.2.2).
    let at = (Date::new(2026, 3, 9).unwrap(), Time::new(15, 0, 0).unwrap());
    let mut cal = NewCalendar::new(Clock::seoul(), at);
    cal.events.push(NewEvent::new(Span::Timed { start: at, end: Some(at) }, "마감"));
    let ics = icskit::write(&cal).unwrap();
    assert!(!ics.contains("DTEND"), "{ics}");
    let r = icskit::read(ics.as_bytes());
    assert!(r.findings.is_empty(), "{:?}", r.findings);
    let ev = r.events().next().unwrap();
    assert_eq!(ev.effective_end(), ev.start);
}

#[test]
fn write_refuses_what_cannot_be_written() {
    let d = |m, d| Date::new(2026, m, d).unwrap();
    let t = |h| Time::new(h, 0, 0).unwrap();
    let mut cal = NewCalendar::new(Clock::seoul(), (d(1, 1), t(0)));
    cal.events.push(NewEvent::new(Span::Days { first: d(3, 5), last: d(3, 4) }, "거꾸로"));
    cal.events.push(NewEvent::new(Span::Timed { start: (d(3, 5), t(15)), end: Some((d(3, 5), t(14))) }, "거꾸로 시각"));
    let mut bad_rule = NewEvent::new(Span::Days { first: d(3, 6), last: d(3, 6) }, "반복");
    bad_rule.rrule = Some(String::from("FREQ=WEEKLY;UNTIL=20260401T000000Z"));
    cal.events.push(bad_rule);
    let mut bad_url = NewEvent::new(Span::Days { first: d(3, 7), last: d(3, 7) }, "링크");
    bad_url.url = Some(String::from("https://a.example/x y"));
    cal.events.push(bad_url);
    cal.events.push(NewEvent::new(Span::Days { first: d(3, 8), last: d(3, 8) }, "괜찮음"));
    let errs = icskit::write(&cal).unwrap_err();
    let idx: Vec<usize> = errs.iter().map(|e| e.event).collect();
    assert_eq!(idx, vec![0, 1, 2, 3]);
    assert!(errs[0].message.contains("앞이에요"));
    assert!(errs[2].message.contains("UNTIL"));
}

#[test]
fn alarms_and_zones_are_written_as_apps_expect() {
    let d = Date::new(2026, 3, 9).unwrap();
    let mut cal = NewCalendar::new(Clock::named("Asia/Tokyo").unwrap(), (d, Time::new(0, 0, 0).unwrap()));
    let mut ev = NewEvent::new(Span::Timed { start: (d, Time::new(9, 30, 0).unwrap()), end: None }, "알림");
    ev.alarms = vec![0, 10, 1440, 2880 + 90];
    cal.events.push(ev);
    let ics = icskit::write(&cal).unwrap();
    for want in [
        "TZID:Asia/Tokyo\r\n",
        "TZOFFSETTO:+0900\r\n",
        "TZNAME:JST\r\n",
        "DTSTART;TZID=Asia/Tokyo:20260309T093000\r\n",
        "TRIGGER:PT0S\r\n",
        "TRIGGER:-PT10M\r\n",
        "TRIGGER:-P1D\r\n",
        "TRIGGER:-P2DT1H30M\r\n",
    ] {
        assert!(ics.contains(want), "missing {want:?} in\n{ics}");
    }
    assert!(!ics.contains("DTEND"));
    assert!(Clock::named("Europe/Paris").is_none(), "zones with daylight time are refused");
    assert_eq!(Clock::named("UTC"), Some(Clock::Utc));
}
