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

#[test]
fn dtstamp_and_an_absolute_trigger_are_in_utc() {
    // RFC 5545 §3.8.7.2 and §3.8.6.3.
    let stamp = |line: &str| {
        let ics = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nBEGIN:VEVENT\r\nUID:1\r\n{line}\r\nDTSTART;VALUE=DATE:20260309\r\nSUMMARY:가\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        lines(&icskit::read(ics.as_bytes()), Check::MissingDtstamp)
    };
    assert_eq!(stamp("DTSTAMP:20260201T000000Z"), []);
    for bad in ["DTSTAMP:20260201T090000", "DTSTAMP;TZID=Asia/Seoul:20260201T090000", "DTSTAMP:20260201", "DTSTAMP:now"] {
        assert_eq!(stamp(bad), [6], "{bad}");
    }
    let trigger = |value: &str| {
        let r = event(&format!(
            "DTSTART;VALUE=DATE:20260309\nSUMMARY:가\nBEGIN:VALARM\nACTION:DISPLAY\nDESCRIPTION:가\nTRIGGER;VALUE=DATE-TIME:{value}\nEND:VALARM"
        ));
        lines(&r, Check::BadValue)
    };
    assert_eq!(trigger("20260308T060000Z"), []);
    assert_eq!(trigger("20260308T150000"), [12]);
}

#[test]
fn an_event_ends_after_it_starts() {
    // RFC 5545 §3.8.2.2: DTEND MUST be later than DTSTART; §3.8.2.5: a
    // DURATION is positive.
    for bad in [
        "DTSTART:20260309T000000Z\nDTEND:20260309T000000Z",
        "DTSTART;TZID=Asia/Seoul:20260309T090000\nDTEND:20260309T000000Z",
        "DTSTART:20260309T000000Z\nDTEND:20260308T235959Z",
        "DTSTART;VALUE=DATE:20260309\nDTEND;VALUE=DATE:20260309",
        "DTSTART:20260309T000000Z\nDURATION:PT0S",
        "DTSTART:20260309T000000Z\nDURATION:-PT1H",
        "DTSTART;VALUE=DATE:20260309\nDURATION:P0D",
    ] {
        let r = event(&format!("{bad}\nSUMMARY:가"));
        assert_eq!(lines(&r, Check::EndNotAfterStart), [8], "{bad}: {:?}", r.findings);
    }
    for fine in [
        "DTSTART:20260309T000000Z",
        "DTSTART:20260309T000000Z\nDTEND:20260309T000001Z",
        "DTSTART;TZID=Asia/Seoul:20260309T090000\nDTEND:20260309T000100Z",
        "DTSTART:20260309T000000Z\nDURATION:PT1M",
        "DTSTART;VALUE=DATE:20260309\nDURATION:P1D",
    ] {
        let r = event(&format!("{fine}\nSUMMARY:가"));
        assert_eq!(lines(&r, Check::EndNotAfterStart), [], "{fine}: {:?}", r.findings);
    }
}

#[test]
fn a_second_line_of_what_stands_once_is_reported() {
    let r = event(
        "DTSTART;VALUE=DATE:20260309\nSUMMARY:개학식\nSUMMARY:입학식\nDTSTART;VALUE=DATE:20260310\nUID:2\nSUMMARY:총회\n\
         CATEGORIES:가\nCATEGORIES:나\nCOMMENT:다\nCOMMENT:라\nEXDATE;VALUE=DATE:20260401\nEXDATE;VALUE=DATE:20260402",
    );
    assert_eq!(lines(&r, Check::BadLine), [9, 10, 11, 12], "{:?}", r.findings);
    // The first line of each counts.
    let ev = r.events().next().unwrap();
    assert_eq!((ev.uid.as_deref(), ev.summary.as_deref()), (Some("1"), Some("개학식")));
    assert_eq!(ev.start, Some(When::date(Date::new(2026, 3, 9).unwrap())));
}

#[test]
fn by_parts_fit_the_frequency() {
    // The table and the MUST NOTs of RFC 5545 §3.3.10.
    for bad in [
        "FREQ=WEEKLY;BYMONTHDAY=1",
        "BYMONTHDAY=1;FREQ=WEEKLY",
        "FREQ=DAILY;BYYEARDAY=100",
        "FREQ=WEEKLY;BYYEARDAY=100",
        "FREQ=MONTHLY;BYYEARDAY=100",
        "FREQ=MONTHLY;BYWEEKNO=10",
        "FREQ=DAILY;BYWEEKNO=10",
        "FREQ=WEEKLY;BYDAY=1MO",
        "FREQ=DAILY;BYDAY=MO,-1FR",
        "FREQ=YEARLY;BYWEEKNO=10;BYDAY=1MO",
        "FREQ=MONTHLY;BYSETPOS=1",
        "FREQ=MONTHLY;BYSETPOS=1;WKST=MO",
    ] {
        assert!(icskit::parse_rrule(bad).is_err(), "{bad}");
        let r = event(&format!("DTSTART;VALUE=DATE:20260309\nSUMMARY:가\nRRULE:{bad}"));
        assert_eq!(lines(&r, Check::BadValue), [9], "{bad}: {:?}", r.findings);
    }
    for fine in [
        "FREQ=WEEKLY;BYDAY=MO,WE",
        "FREQ=DAILY;BYDAY=MO;BYMONTH=3;BYMONTHDAY=1",
        "FREQ=MONTHLY;BYDAY=2MO,-1FR",
        "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
        "FREQ=MONTHLY;BYMONTHDAY=-1",
        "FREQ=YEARLY;BYDAY=20MO",
        "FREQ=YEARLY;BYWEEKNO=20;BYDAY=MO",
        "FREQ=YEARLY;BYYEARDAY=1,100,200;BYMONTH=1",
        "FREQ=HOURLY;BYYEARDAY=100;BYMINUTE=0,30",
    ] {
        assert!(icskit::parse_rrule(fine).is_ok(), "{fine}: {:?}", icskit::parse_rrule(fine));
    }
}

#[test]
fn zone_names_of_the_tz_database_are_known() {
    for name in [
        "Asia/Seoul", "America/Argentina/Buenos_Aires", "Etc/GMT+9", "UTC", "US/Pacific", "Canada/Eastern", "Brazil/East",
        "Chile/Continental", "Mexico/General", "Japan", "ROK", "ROC", "PRC", "Hongkong", "Singapore", "GMT0", "EST5EDT", "Zulu",
        "/Asia/Seoul",
    ] {
        assert!(icskit::iana_like(name), "{name}");
    }
    for name in ["KST", "Korea Time", "Korea Standard Time", "Korea", "Seoul", "US/", "/", "", "Asia/서울", "Factory"] {
        assert!(!icskit::iana_like(name), "{name}");
    }
    let r = event("DTSTART;TZID=ROK:20260309T090000\nSUMMARY:가");
    assert_eq!(lines(&r, Check::UnknownTzid), []);
    assert_eq!(lines(&r, Check::MissingVtimezone), [7]);
}

#[test]
fn cp949_that_happens_to_be_utf8_is_reported() {
    let file = |title: &[u8]| {
        let mut b = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nBEGIN:VEVENT\r\nUID:1\r\nDTSTAMP:20260201T000000Z\r\nDTSTART;VALUE=DATE:20260309\r\nSUMMARY:".to_vec();
        b.extend_from_slice(title);
        b.extend_from_slice(b"\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
        lines(&icskit::read(&b), Check::NotUtf8)
    };
    // 홍창호, 황철환 and 입학식 홍창호 in CP949.
    assert_eq!(file(b"\xc8\xab\xc3\xa2\xc8\xa3"), [8]);
    assert_eq!(file(b"3 \xc8\xb2\xc3\xb6\xc8\xaf"), [8]);
    let both = b"\xc8\xab\xc3\xa2\xc8\xa3\r\nLOCATION:\xc0\xd4\xc7\xd0\xbd\xc4 \xc8\xab\xc3\xa2\xc8\xa3";
    assert_eq!(file(both), [8]);
    assert_eq!(icskit::scan(both).1.not_utf8, icskit::Count { n: 2, first: 1 });
    for title in [
        "홍창호", "café", "créée", "Köln", "Öğüş ı", "naïve", "æ, é", "A·B", "···", "3·1", "50°C ±1", "½", "«été»", "¿Qué?",
        "Đà Nẵng", "Привет", "日本", "ȫâȣ 홍창호", "üç", "İç mekân", "Hvað ert þú", "ööö", "æøå",
    ] {
        assert_eq!(file(title.as_bytes()), [], "{title}");
    }
    // A byte order mark says that the file is UTF-8.
    assert_eq!(icskit::scan("ȫâȣ".as_bytes()).1.not_utf8.n, 1);
    assert_eq!(icskit::scan("\u{feff}ȫâȣ".as_bytes()).1.not_utf8.n, 0);
}
