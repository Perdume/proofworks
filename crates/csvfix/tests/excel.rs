//! The Excel reading model on values whose fate is documented or long known.

use csvfix::excel::{Change, reading};

#[test]
fn known_values() {
    let long = "x".repeat(32_768);
    let cases: &[(&str, Change, Option<&str>)] = &[
        // text stays text
        ("abc", Change::None, None),
        ("홍길동", Change::None, None),
        ("010-1234-5678", Change::None, None),
        ("2020.01.01", Change::None, None),
        ("1.2.3", Change::None, None),
        ("-", Change::None, None),
        ("@", Change::None, None),
        ("yes", Change::None, None),
        ("", Change::None, None),
        // numbers that look the same
        ("123", Change::Typed, None),
        ("0", Change::Typed, None),
        ("-5", Change::Typed, None),
        ("1.5", Change::Typed, None),
        ("0.25", Change::Typed, None),
        ("1,000", Change::Typed, None),
        ("50%", Change::Typed, None),
        ("TRUE", Change::Typed, None),
        ("2024-01-05", Change::Typed, None),
        ("10:30", Change::Typed, None),
        ("99999999999", Change::Typed, None),
        // leading zeros
        ("007", Change::LeadingZero, Some("7")),
        ("06236", Change::LeadingZero, Some("6236")),
        ("01012345678", Change::LeadingZero, Some("1012345678")),
        ("0880123456789", Change::LeadingZero, Some("8.80123E+11")),
        // past 15 significant digits
        ("1234567812345678", Change::DigitsLost, Some("1.23457E+15")),
        ("4111111111111111", Change::DigitsLost, Some("4.11111E+15")),
        // 12 to 15 digits: scientific display
        ("123456789012", Change::Exponent, Some("1.23457E+11")),
        ("202412090001", Change::Exponent, Some("2.02412E+11")),
        ("8801234567890", Change::Exponent, Some("8.80123E+12")),
        // long decimals
        ("3.14159265358979", Change::Rounded, None),
        // dates
        ("1-2", Change::Date, Some("(날짜)")),
        ("3/4", Change::Date, Some("(날짜)")),
        ("SEP1", Change::Date, Some("(날짜)")),
        ("MARCH1", Change::Date, Some("(날짜)")),
        ("2026-12", Change::Date, Some("(날짜)")),
        ("Jan-2026", Change::Date, Some("(날짜)")),
        ("1-Sep", Change::Date, Some("(날짜)")),
        ("2026/1/5", Change::Date, Some("(날짜)")),
        ("2026-12-09 10:30", Change::Date, Some("(날짜)")),
        // times
        ("1:2", Change::Time, Some("(시각)")),
        ("09:05", Change::Time, Some("(시각)")),
        ("25:00", Change::Time, Some("(시각)")),
        ("12345:00", Change::None, None),
        // numbers that change shape
        ("1E5", Change::Number, Some("(지수 표기 숫자)")),
        ("(123)", Change::Number, Some("-123")),
        ("123-", Change::Number, Some("-123")),
        (".5", Change::Number, Some("0.5")),
        ("1.50", Change::Number, Some("1.5")),
        ("+1", Change::Number, Some("1")),
        (" 42", Change::Number, Some("42")),
        // formulas
        ("=1+1", Change::Formula, Some("(수식 결과 또는 #NAME?)")),
        ("=cmd|' /C calc'!A0", Change::Formula, Some("(수식 결과 또는 #NAME?)")),
        ("+82 10-1234-5678", Change::Formula, Some("#NAME?")),
        ("@SUM(1)", Change::Formula, Some("#NAME?")),
        ("-2+3", Change::Formula, Some("#NAME?")),
        // truth values in another case
        ("true", Change::Bool, Some("TRUE")),
        ("False", Change::Bool, Some("FALSE")),
        // too long for a cell
        (long.as_str(), Change::TooLong, None),
    ];
    let mut bad = Vec::new();
    for &(v, change, shown) in cases {
        let got = reading(v);
        if got.0 != change || got.1.as_deref() != shown {
            bad.push(format!(
                "{:?}: got {:?} {:?}, want {:?} {:?}",
                &v[..v.len().min(30)],
                got.0,
                got.1,
                change,
                shown
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn every_change_is_described() {
    for c in Change::ALL {
        assert!(!c.describe_ko().is_empty());
        assert_eq!(Change::ALL.iter().filter(|&&k| k.code() == c.code()).count(), 1);
    }
    assert!(!Change::None.is_harmful() && !Change::Typed.is_harmful());
    assert!(Change::ALL.iter().filter(|c| c.is_harmful()).count() == 10);
}
