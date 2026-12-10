//! The everyday commands of the `fastdate` binary.
use std::process::Command;

fn run(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_fastdate")).args(args).current_dir(env!("CARGO_MANIFEST_DIR")).output().unwrap();
    (out.status.success(), String::from_utf8(out.stdout).unwrap())
}

#[test]
fn conv_all_input_forms() {
    let (ok, out) = run(&["conv", "1700000000123ms", "Sunday, 06-Nov-94 08:49:37 GMT", "2016-12-31T23:59:60Z", "-1.25"]);
    assert!(ok, "{out}");
    for want in [
        "rfc3339   2023-11-14T22:13:20.123Z",
        "http-date Tue, 14 Nov 2023 22:13:20 GMT",
        "rfc3339   1994-11-06T08:49:37Z",
        "unix      1483228800",
        "note      leap second",
        "unix      -1.250000000",
        "rfc3339   1969-12-31T23:59:58.750Z",
    ] {
        assert!(out.contains(want), "missing {want:?} in\n{out}");
    }
    let (ok, out) = run(&["conv", "2024-02-30T00:00:00Z"]);
    assert!(!ok && out.contains("Day at byte 8"), "{out}");
}

#[test]
fn scan_reports_each_invalid_token() {
    let (ok, out) = run(&["scan", "tests/data/scan_sample.json"]);
    assert!(!ok);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines,
        [
            "tests/data/scan_sample.json:1:14: Day at byte 8: 2024-02-30T10:00:00Z",
            "tests/data/scan_sample.json:2:14: OffsetHour at byte 20: 2024-01-01T00:00:00+24:00",
            "tests/data/scan_sample.json:2:52: no offset (local date-time; --allow-local accepts it): 2024-01-01T12:00:00",
            "tests/data/scan_sample.json:2:84: Syntax at byte 19: 2024-01-01T00:00:00,5Z",
            "tests/data/scan_sample.json:3:80: LeapSecond at byte 17: 2015-06-29T23:59:60Z",
            "tests/data/scan_sample.json:3:112: Hour at byte 11: 2024-01-01T24:00:00Z",
        ]
    );
    let (_, out) = run(&["scan", "--strict-space", "--allow-local", "tests/data/scan_sample.json"]);
    assert!(out.contains(":3:12: space separator (RFC 3339 ABNF requires T): 2024-01-01 00:00:00Z"), "{out}");
    assert!(!out.contains("no offset"), "{out}");
}

#[test]
fn lint_line_per_value() {
    let (ok, out) = run(&["lint", "tests/data/scan_sample.json"]);
    assert!(!ok && out.contains("scan_sample.json:1:1: Syntax"), "{out}");
}

#[test]
fn db_check_ranges_and_text() {
    let (ok, out) = run(&["db-check", "0000-02-29", "0044-03-15 BC"]);
    assert!(!ok, "MariaDB has no 0000-02-29, and no BC dates");
    for want in [
        "date      0000-02-29 = 0001-02-29 BC, day -719469 from 1970-01-01",
        "postgres  stored as -730426 (days since 2000-01-01), prints 0001-02-29 BC",
        "sqlite    stored as 148704638400000 (iJD: Julian day x 86400000), prints 0000-02-29",
        "duckdb    stored as -719469 (days since 1970-01-01), prints 0001-02-29 (BC)",
        "mariadb   rejected: no 0000-02-29 (MariaDB's isleap(0) is false)",
        "date      -0043-03-15 = 0044-03-15 BC, day -735160 from 1970-01-01",
        "sqlite    stored as 147348936000000 (iJD: Julian day x 86400000), prints -0043-03-15",
        "mariadb   out of range: 0000-01-01 ..= 9999-12-31",
    ] {
        assert!(out.contains(want), "missing {want:?} in\n{out}");
    }
    let (ok, out) = run(&["db-check", "--db", "postgres,duckdb", "1999-12-31", "-4713-11-24"]);
    assert!(ok, "{out}");
    assert!(out.contains("postgres  stored as -1 (days since 2000-01-01), prints 1999-12-31"), "{out}");
    assert!(out.contains("postgres  stored as -2451545 (days since 2000-01-01), prints 4714-11-24 BC"), "{out}");
    assert!(!out.contains("sqlite"), "{out}");
    let (ok, out) = run(&["db-check", "--db", "sqlite", "-4713-11-24"]);
    assert!(!ok && out.contains("sqlite    out of range: -4713-11-25 ..= 9999-12-31"), "{out}");
    let (ok, out) = run(&["db-check", "2024-02-30"]);
    assert!(!ok && out.contains("not a date"), "{out}");
}
