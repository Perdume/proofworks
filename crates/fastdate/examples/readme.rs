//! The examples from README.md; `make verify` runs this (`cargo run --example readme`).
use fastdate::rfc3339::{LeapSeconds, ParseErrorKind, ParseOptions, Precision, parse_with};
use fastdate::{Offset, Timestamp, httpdate, rfc3339};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(fastdate::civil_from_days(19_723), (2024, 1, 1));
    assert_eq!(fastdate::days_from_civil(2024, 1, 1), 19_723);
    assert_eq!(fastdate::Weekday::from_days(19_723), fastdate::Weekday::Monday);
    assert!(fastdate::is_leap_year(2024) && !fastdate::is_leap_year(2100));
    assert_eq!(fastdate::ordinal_from_days(19_723 + 59), (2024, 60, true));
    assert_eq!(fastdate::month_day_from_ordinal(60, true), (2, 29));

    let mut buf = [0u8; 20];
    rfc3339::format_utc_secs(1_700_000_000, &mut buf)?;
    assert_eq!(&buf, b"2023-11-14T22:13:20Z");
    let ts = Timestamp::new(1_700_000_000, 123_000_000).unwrap();
    let s = rfc3339::format(ts, Offset::Fixed(-480), Precision::AutoSi)?;
    assert_eq!(s.as_str(), "2023-11-14T14:13:20.123-08:00");
    let dt = rfc3339::parse(b"2016-12-31T23:59:60Z")?;
    assert_eq!(dt.second, 60);
    let ts = rfc3339::parse_timestamp(b"2023-11-14T22:13:20.5+09:00")?;
    assert_eq!((ts.secs(), ts.nanos()), (1_700_000_000 - 9 * 3600, 500_000_000));
    let e = rfc3339::parse(b"2024-02-30T00:00:00Z").unwrap_err();
    assert_eq!((e.kind, e.pos), (ParseErrorKind::Day, 8));

    let mut h = [0u8; 29];
    httpdate::format(784_111_777, &mut h)?;
    assert_eq!(&h, b"Sun, 06 Nov 1994 08:49:37 GMT");
    let dt = httpdate::parse(b"Sunday, 06-Nov-94 08:49:37 GMT", Timestamp::now())?;
    assert_eq!(dt.to_timestamp().unwrap().secs(), 784_111_777);

    let secs: Vec<i64> = (0..1000).map(|i| 1_700_000_000 + i * 37).collect();
    let mut out = vec![0u8; 20 * secs.len()];
    fastdate::batch::format_rfc3339_utc(&secs, &mut out)?;
    assert_eq!(&out[..20], b"2023-11-14T22:13:20Z");

    use fastdate::db::{Db, days_of};
    let d = days_of(-43, 3, 15).unwrap();
    assert_eq!(Db::Postgres.text(d).unwrap().to_string(), "0044-03-15 BC");
    assert_eq!(Db::Sqlite.text(d).unwrap().to_string(), "-0043-03-15");
    assert_eq!(Db::DuckDb.store(d), Some(d));
    assert_eq!(Db::MariaDb.store(d), None);

    let lenient = ParseOptions { space_separator: true, leap_seconds: LeapSeconds::Syntax, ..ParseOptions::default() };
    parse_with(b"2024-01-01 12:00:60Z", &lenient)?;
    println!("README examples: ok ({})", fastdate::batch::kernel_name());
    Ok(())
}
