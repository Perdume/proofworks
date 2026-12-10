//! Small pieces against values worked out by hand: RK numbers, number text, R1C1
//! formulas, numbers and dates typed into HTML cells, kind detection, character sets.

use xlslegacy::biff8::rk;
use xlslegacy::formula::r1c1_to_a1;
use xlslegacy::html::{parse_date, parse_number};
use xlslegacy::text::{self, Charset};
use xlslegacy::{Kind, detect, number_text};

fn rk_int(n: i32) -> u32 {
    ((n << 2) | 2) as u32
}

#[test]
fn rk_numbers() {
    assert_eq!(rk(rk_int(5)), 5.0);
    assert_eq!(rk(rk_int(-12345)), -12345.0);
    assert_eq!(rk(rk_int(12345) | 1), 123.45);
    assert_eq!(rk(rk_int(-1) | 1), -0.01);
    assert_eq!(rk(rk_int((1 << 29) - 1)), 536_870_911.0);
    assert_eq!(rk(rk_int(-(1 << 29))), -536_870_912.0);
    // the high 30 bits of an IEEE double
    assert_eq!(rk((1.5f64.to_bits() >> 32) as u32), 1.5);
    assert_eq!(rk((1.5f64.to_bits() >> 32) as u32 | 1), 0.015);
    assert_eq!(rk((45306.0f64.to_bits() >> 32) as u32), 45306.0);
}

#[test]
fn number_texts() {
    for (n, want) in [
        (0.1, "0.1"),
        (45306.0, "45306"),
        (-12345.0, "-12345"),
        (0.30000000000000004, "0.30000000000000004"),
        (1.2345678901234567e20, "1.2345678901234567E+20"),
        (1e21, "1E+21"),
        (123456789012345680.0, "1.2345678901234568E+17"),
        (1e-7, "1E-7"),
        (0.0001, "0.0001"),
        (1e-5, "1E-5"),
        (-0.0, "0"),
    ] {
        assert_eq!(number_text(n), want, "{n:?}");
        assert_eq!(number_text(n).parse::<f64>().unwrap(), n, "{n:?} reads back");
    }
}

#[test]
fn r1c1() {
    for (f, row, col, want) in [
        ("=R[-1]C*2", 3, 3, "D3*2"),
        ("=SUM(R3C1:R[-1]C[-3])", 3, 4, "SUM($A$3:B3)"),
        ("='다른 시트'!R1C1&\"R1C1\"", 3, 5, "'다른 시트'!$A$1&\"R1C1\""),
        ("=ROUND(R[-3]C[2]/7,2)", 6, 2, "ROUND(E4/7,2)"),
        ("=RC", 0, 0, "A1"),
        ("=R2C[1]+R[1]C2", 9, 25, "AA$2+$B11"),
        ("=R:R+C:C+R2:R3+C[1]:C[2]", 4, 1, "5:5+B:B+$2:$3+C:D"),
        ("=Sheet1!R1C1:R2C2", 0, 0, "Sheet1!$A$1:$B$2"),
        ("=RANDOM()+CR(1)", 0, 0, "RANDOM()+CR(1)"),
    ] {
        assert_eq!(r1c1_to_a1(f, row, col), want, "{f}");
    }
}

#[test]
fn typed_numbers() {
    for (s, v, raw) in [
        ("1,234", 1234.0, "1234"),
        ("1,234,567.50", 1234567.5, "1234567.50"),
        ("-35,000", -35000.0, "-35000"),
        ("(1,000)", -1000.0, "-1000"),
        ("₩15,000", 15000.0, "15000"),
        ("-₩500", -500.0, "-500"),
        ("12.5%", 0.125, "0.125"),
        ("1.5E3", 1500.0, "1.5E3"),
        (" 0012 ", 12.0, "0012"),
        (".5", 0.5, ".5"),
    ] {
        assert_eq!(parse_number(s), Some((v, String::from(raw))), "{s:?}");
    }
    for s in ["", "1,23", "12,3456", ",123", "1.2.3", "abc", "1e", "--1", "1 2", "1e999"] {
        assert_eq!(parse_number(s), None, "{s:?}");
    }
}

#[test]
fn typed_dates() {
    for (s, v) in [
        ("2026-03-05", 46086.0),
        ("2026/3/5", 46086.0),
        ("2026.03.05.", 46086.0),
        ("2024-01-15 13:30", 45306.5625),
        ("2024-01-15T06:00:00", 45306.25),
        ("1900-03-01", 61.0),
        ("1900-02-29", 60.0),
        ("2024-02-29", 45351.0),
    ] {
        assert_eq!(parse_date(s, false), Some(v), "{s}");
    }
    assert_eq!(parse_date("2024-01-15", true), Some(45306.0 - 1462.0));
    for s in [
        "26-03-05",
        "2026-13-01",
        "2026-02-30",
        "2023-02-29",
        "2026-04-31",
        "2026-03-00",
        "2026-03-05 x",
        "20260305",
        "2026-03",
    ] {
        assert_eq!(parse_date(s, false), None, "{s}");
    }
}

#[test]
fn kinds() {
    let cfb = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0];
    assert_eq!(detect(&cfb), Kind::Cfb);
    assert_eq!(detect(&[0x09, 0x08, 0x10, 0x00, 0x00, 0x06, 0x05, 0x00]), Kind::Biff);
    assert_eq!(detect(b"PK\x03\x04rest"), Kind::Zip);
    assert_eq!(detect(b"\xEF\xBB\xBF<html><table>"), Kind::Html);
    assert_eq!(detect(b"  <TABLE border=1><tr><td>1"), Kind::Html);
    assert_eq!(detect("<html><meta charset=euc-kr>".as_bytes()), Kind::Html);
    assert_eq!(
        detect(b"<?xml version=\"1.0\"?>\n<?mso-application progid=\"Excel.Sheet\"?>\n<Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\">"),
        Kind::Xml2003
    );
    assert_eq!(detect(b"a,b,c\n1,2,3\n"), Kind::Text);
    assert_eq!(detect(&[0xFF, 0xD8, 0xFF, 0xE0]), Kind::Unknown);
}

#[test]
fn charsets() {
    for (label, cs) in [
        ("euc-kr", Charset::Cp949),
        ("ks_c_5601-1987", Charset::Cp949),
        ("CP949", Charset::Cp949),
        ("windows-949", Charset::Cp949),
        ("UTF-8", Charset::Utf8),
        ("utf8", Charset::Utf8),
        ("windows-1252", Charset::Windows1252),
        ("iso-8859-1", Charset::Windows1252),
    ] {
        assert_eq!(Charset::from_label(label), Some(cs), "{label}");
    }
    assert_eq!(Charset::from_codepage(949), Charset::Cp949);
    assert_eq!(Charset::from_codepage(1200), Charset::Utf16Le);
    // 똠방각하 in CP949 (똠 is a UHC extension syllable)
    assert_eq!(text::decode_cp949(&[0x8C, 0x63, 0xB9, 0xE6, 0xB0, 0xA2, 0xC7, 0xCF]), "똠방각하");
    assert_eq!(text::decode_cp949(&[0x41, 0xB0]), "A\u{FFFD}");
    assert_eq!(text::decode_cp949(&[0xB0, 0x41]), "캚"); // a UHC code, not an error
    assert_eq!(text::decode_cp949(&[0xC9, 0x41]), "\u{FFFD}A");
}
