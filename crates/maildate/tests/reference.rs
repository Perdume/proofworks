//! Oracle test for `maildate`: a differential against CPython
//! `email.utils.parsedate_to_datetime` (RFC 5322 §3.3/§4.3).
mod corpus;

use maildate::{parse, parse_tz};

#[test]
fn differential() {
    let mut ok = 0usize;
    let mut rejected = 0usize;
    let mut unknown = 0usize;
    for &(input, expected) in corpus::CASES {
        let got = parse_tz(input);
        let want = expected.map(|(u, o)| (u, o));
        assert_eq!(got, want, "parse_tz mismatch on {input:?}");
        // parse() must agree with the timestamp part.
        assert_eq!(parse(input), want.map(|(u, _)| u), "parse mismatch on {input:?}");
        match expected {
            None => rejected += 1,
            Some((_, None)) => {
                unknown += 1;
                ok += 1;
            }
            Some((_, Some(_))) => ok += 1,
        }
    }
    println!(
        "oracle: {}/{} CPython email.utils cases agree ({ok} accepted [{unknown} unknown-zone], {rejected} rejected), 0 mismatch",
        corpus::CASES.len(),
        corpus::CASES.len()
    );
}

#[test]
fn documented() {
    use maildate::{canonical, format};
    // RFC §4.3 obsolete-zone table (faithful to Python, unlike Go net/mail).
    assert_eq!(parse("Tue, 11 Nov 2025 09:08:07 EST"), Some(1762870087)); // -0500
    assert_eq!(parse("Tue, 11 Nov 2025 09:08:07 PDT"), Some(1762877287)); // -0700
    assert_eq!(parse("Tue, 11 Nov 2025 09:08:07 UT"), Some(1762852087)); // 0
    // 68/69 pivot (POSIX, not §4.3's 49/50).
    assert_eq!(parse("1 Jan 68 0:0:0 +0000"), parse("1 Jan 2068 0:0:0 +0000"));
    assert_eq!(parse("1 Jan 69 0:0:0 +0000"), parse("1 Jan 1969 0:0:0 +0000"));
    // Numeric zone is HHMM: "+05" is five minutes.
    assert_eq!(parse_tz("1 Jan 2020 00:00:00 +05"), Some((1577836500, Some(300))));
    // -0000 vs +0000: same instant, different known-ness.
    assert_eq!(parse_tz("1 Jan 2020 0:0:0 -0000"), Some((1577836800, None)));
    assert_eq!(parse_tz("1 Jan 2020 0:0:0 +0000"), Some((1577836800, Some(0))));
    // out-of-range offset and calendar are rejected.
    assert_eq!(parse("1 Jan 2020 00:00:00 +9999"), None);
    assert_eq!(parse("30 Feb 2006 00:00:00 +0000"), None);
    assert_eq!(parse("1 Jan 2006 23:59:60 +0000"), None);
    // format + round-trip.
    assert_eq!(format(1136214245), "Mon, 02 Jan 2006 15:04:05 +0000");
    assert_eq!(canonical("Mon, 02 Jan 2006 15:04:05-0700").as_deref(), Some("Mon, 02 Jan 2006 22:04:05 +0000"));
    println!("documented: obs-zone table, 68/69 pivot, HHMM offsets, -0000 vs +0000, calendar/offset rejection, format round-trip");
}
