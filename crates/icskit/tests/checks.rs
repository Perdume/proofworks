//! Single values and lines: what breaks a rule of RFC 5545 is reported on its
//! line, and what only looks like it is not.
use icskit::{Check, Date, Report, Time, When, Zone};

/// Reads one event with `lines` (from line 7 on) after its UID and DTSTAMP.
fn event(lines: &str) -> Report {
    let ics = format!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//a//b//KO\nBEGIN:VEVENT\nUID:1\nDTSTAMP:20260201T000000Z\n{lines}\nEND:VEVENT\nEND:VCALENDAR\n"
    );
    icskit::read(ics.replace('\n', "\r\n").as_bytes())
}

/// The lines `check` is reported on.
fn lines(r: &Report, check: Check) -> Vec<u32> {
    r.findings.iter().filter(|f| f.check == check).map(|f| f.line).collect()
}

fn at(h: u8, zone: Zone) -> Option<When> {
    Some(When::at(Date::new(2026, 3, 9).unwrap(), Time::new(h, 0, 0).unwrap(), zone))
}

#[test]
fn a_tzid_needs_a_time_on_that_clock() {
    // RFC 5545 §3.2.19: TZID MUST NOT stand on a DATE or on a UTC time.
    let r = event("DTSTART;TZID=Asia/Seoul:20260309T090000Z\nDTEND;TZID=Asia/Seoul:20260309T100000Z\nSUMMARY:가");
    assert_eq!(lines(&r, Check::BadValue), [7, 8], "{:?}", r.findings);
    // What does read is kept: the finding says that apps differ on it.
    let ev = r.events().next().unwrap();
    assert_eq!((&ev.start, &ev.end), (&at(9, Zone::Utc), &at(10, Zone::Utc)));

    for date in ["DTSTART;TZID=Asia/Seoul;VALUE=DATE:20260309", "DTSTART;TZID=Asia/Seoul:20260309"] {
        let r = event(&format!("{date}\nSUMMARY:가"));
        assert_eq!(lines(&r, Check::BadValue), [7], "{date}: {:?}", r.findings);
        assert_eq!(r.events().next().unwrap().start, Some(When::date(Date::new(2026, 3, 9).unwrap())));
    }
    let r = event(
        "DTSTART:20260309T000000Z\nSUMMARY:가\nRECURRENCE-ID;TZID=Asia/Seoul:20260309T000000Z\n\
         EXDATE;TZID=Asia/Seoul:20260316T000000Z,20260323T000000Z\nRDATE;TZID=Asia/Seoul:20260401T000000Z",
    );
    assert_eq!(lines(&r, Check::BadValue), [9, 10, 10, 11], "{:?}", r.findings);

    for fine in [
        "DTSTART;TZID=Asia/Seoul:20260309T090000\nDTEND;TZID=Asia/Seoul:20260309T100000\nEXDATE;TZID=Asia/Seoul:20260316T090000",
        "DTSTART:20260309T000000Z\nDTEND:20260309T010000Z",
        "DTSTART;VALUE=DATE:20260309\nDTEND;VALUE=DATE:20260310\nEXDATE;VALUE=DATE:20260316",
    ] {
        let r = event(&format!("{fine}\nSUMMARY:가"));
        assert_eq!(lines(&r, Check::BadValue), [], "{fine}: {:?}", r.findings);
    }
    println!("checks: values and lines against RFC 5545 are reported on their line, their like are not");
}
