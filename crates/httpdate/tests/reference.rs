//! Oracle tests for `httpdate`: a differential against Go `net/http.ParseTime`
//! (RFC 9110 §5.6.7) and `http.TimeFormat`.
mod corpus;

use httpdate::{canonical, format, parse};

#[test]
fn documented_formats() {
    // RFC 9110 §5.6.7: the three forms all denote the same instant.
    assert_eq!(parse("Sun, 06 Nov 1994 08:49:37 GMT"), Some(784111777));
    assert_eq!(parse("Sunday, 06-Nov-94 08:49:37 GMT"), Some(784111777));
    assert_eq!(parse("Sun Nov  6 08:49:37 1994"), Some(784111777));
    assert_eq!(parse("Sun Nov 6 08:49:37 1994"), Some(784111777)); // one-space variant
    assert_eq!(format(784111777), "Sun, 06 Nov 1994 08:49:37 GMT");
    assert_eq!(parse("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
    // strictness
    assert_eq!(parse("Sun, 06 Nov 1994 08:49:37 UTC"), None); // GMT only
    assert_eq!(parse("Sun, 30 Feb 1994 08:49:37 GMT"), None); // calendar
    assert_eq!(parse("Sun, 06 Nov 1994 08:49:60 GMT"), None); // leap second
    assert_eq!(parse("Sunday, 06-Nov-68 08:49:37 GMT"), parse("Sun, 06 Nov 2068 08:49:37 GMT")); // pivot
    assert_eq!(parse("Sunday, 06-Nov-69 08:49:37 GMT"), parse("Sun, 06 Nov 1969 08:49:37 GMT"));
    println!("documented: three HTTP-date formats, GMT-only, calendar and 2-digit-year rules hold");
}

#[test]
fn differential_against_net_http() {
    let mut rejected = 0usize;
    for (input, expect) in corpus::CASES {
        match expect {
            Some((unix, canon)) => {
                assert_eq!(parse(input), Some(*unix), "parse({input:?})");
                assert_eq!(canonical(input).as_deref(), Some(*canon), "canonical({input:?})");
                // the canonical form round-trips: format(parse(x)) == canon and
                // parse(canon) == x.
                assert_eq!(format(*unix), *canon, "format({unix})");
                assert_eq!(parse(canon), Some(*unix), "reparse canonical {canon:?}");
            }
            None => {
                assert_eq!(parse(input), None, "{input:?} rejected by net/http must be rejected by us");
                rejected += 1;
            }
        }
    }
    println!("oracle: {}/{} Go net/http.ParseTime cases agree ({} rejected), 0 mismatch", corpus::CASES.len(), corpus::CASES.len(), rejected);
}
