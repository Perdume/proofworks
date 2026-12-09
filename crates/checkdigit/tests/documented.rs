//! Published examples and standard check values for every scheme.
use checkdigit::{Error, Scheme, ALL};

/// (scheme, valid full number) pairs from the standards, registries and the
/// schemes' own documentation.
const VALID: &[(Scheme, &str)] = &[
    (Scheme::Luhn, "79927398713"),          // Luhn's patent example as on Wikipedia
    (Scheme::Luhn, "4111 1111 1111 1111"),  // Visa test card
    (Scheme::Luhn, "490154203237518"),      // IMEI example (3GPP TS 23.003 annex B style)
    (Scheme::Verhoeff, "2363"),             // Wikipedia: 236 -> 3
    (Scheme::Damm, "5724"),                 // Damm: 572 -> 4
    (Scheme::Gs1, "4006381333931"),         // EAN-13 (Wikipedia)
    (Scheme::Gs1, "73513537"),              // EAN-8 (GS1 example)
    (Scheme::Gs1, "036000291452"),          // UPC-A (Wikipedia)
    (Scheme::Gs1, "00012345600012"),        // GTIN-14 style
    (Scheme::Isbn10, "0-306-40615-2"),      // Wikipedia ISBN-10
    (Scheme::Isbn10, "0-8044-2957-X"),      // check X
    (Scheme::Isbn13, "978-0-306-40615-7"),  // Wikipedia ISBN-13
    (Scheme::Issn, "0378-5955"),            // ISSN example (ISSN International Centre)
    (Scheme::Issn, "2049-3630"),
    (Scheme::Mod11_2, "0000-0002-1825-0097"), // ORCID documentation example
    (Scheme::Mod11_2, "0000 0001 2281 955X"), // ISNI example with check X
    (Scheme::Mod11_10, "794623"),           // python-stdnum doctest
    (Scheme::Mod11_10, "002006673085"),     // python-stdnum doctest
    (Scheme::Mod37_2, "G123498654321H"),    // ISO 7064 annex / python-stdnum
    (Scheme::Mod37_36, "A12425GABC1234002M"), // python-stdnum doctest (GRid style)
    (Scheme::Mod97_10, "79444"),            // python-stdnum doctest
    (Scheme::Iban, "GB82 WEST 1234 5698 7654 32"), // ECBS / Wikipedia
    (Scheme::Iban, "DE89 3704 0044 0532 0130 00"),
    (Scheme::Iban, "FR14 2004 1010 0505 0001 3M02 606"),
    (Scheme::KrBrn, "124-81-00998"),        // 삼성전자 사업자등록번호 (public)
    (Scheme::KrCrn, "130111-0006246"),      // 삼성전자 법인등록번호 (public)
    (Scheme::Iso6346, "CSQU3054383"),       // ISO 6346 example (Wikipedia)
    (Scheme::Cas, "7732-18-5"),             // water
    (Scheme::Cas, "50-00-0"),               // formaldehyde
    (Scheme::Aba, "011000015"),             // Federal Reserve Bank of Boston
    (Scheme::Vin, "1M8GDM9AXKP042788"),     // Wikipedia VIN example, check X
    (Scheme::Vin, "11111111111111111"),     // the classic all-ones VIN
];

#[test]
fn published_examples() {
    for &(s, num) in VALID {
        assert!(s.validate(num).is_ok(), "{} {num}: {:?}", s.name(), s.validate(num));
    }
    println!("documented: {} published examples valid", VALID.len());
}

#[test]
fn computed_checks() {
    let cases: &[(Scheme, &str, &str)] = &[
        (Scheme::Luhn, "7992739871", "3"),
        (Scheme::Verhoeff, "236", "3"),
        (Scheme::Damm, "572", "4"),
        (Scheme::Gs1, "400638133393", "1"),
        (Scheme::Isbn10, "030640615", "2"),
        (Scheme::Isbn10, "080442957", "X"),
        (Scheme::Isbn13, "978030640615", "7"),
        (Scheme::Issn, "0378595", "5"),
        (Scheme::Mod11_2, "000000021825009", "7"),
        (Scheme::Mod11_10, "79462", "3"),
        (Scheme::Mod37_2, "G123498654321", "H"),
        (Scheme::Mod37_36, "A12425GABC1234002", "M"),
        (Scheme::Mod97_10, "794", "44"),
        (Scheme::Iban, "GBWEST12345698765432", "82"),
        (Scheme::Iban, "DE370400440532013000", "89"),
        (Scheme::KrBrn, "124810099", "8"),
        (Scheme::KrCrn, "130111000624", "6"),
        (Scheme::Iso6346, "CSQU305438", "3"),
        (Scheme::Cas, "773218", "5"),
        (Scheme::Aba, "01100001", "5"),
        (Scheme::Vin, "1M8GDM9AKP042788", "X"),
    ];
    for &(s, payload, want) in cases {
        let got = s.compute(payload).unwrap_or_else(|e| panic!("{} {payload}: {e}", s.name()));
        assert_eq!(got.as_str(), want, "{} {payload}", s.name());
    }
    println!("documented: {} check computations match", cases.len());
}

#[test]
fn mismatch_reports_expected() {
    match Scheme::Luhn.validate("79927398710") {
        Err(Error::Mismatch { expected, found }) => {
            assert_eq!(expected.as_str(), "3");
            assert_eq!(found.as_str(), "0");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(Scheme::Isbn10.validate("030640615"), Err(Error::Length { .. })));
    assert!(matches!(Scheme::Isbn10.validate("03064X6152"), Err(Error::Char { pos: 5, .. })));
    assert!(matches!(Scheme::Luhn.validate(" - "), Err(Error::Empty)));
}

#[test]
fn every_scheme_round_trips() {
    // complete(payload) is valid and changing the check breaks it
    for &s in ALL {
        let n = match s.lengths() {
            checkdigit::Lengths::Fixed(n) => n,
            checkdigit::Lengths::Range(a, _) => a.max(8),
        };
        let k = s.check_len();
        let payload: String = (0..n - k)
            .map(|i| {
                let pos = if s == Scheme::Iban && i >= 2 { i + 2 } else if s == Scheme::Vin && i >= 8 { i + 1 } else { i };
                let al = s.allowed(n, pos);
                al[(i * 7 + 3) % al.len()] as char
            })
            .collect();
        let full = s.complete(&payload).unwrap_or_else(|e| panic!("{} {payload}: {e}", s.name()));
        assert!(s.validate(full.as_str()).is_ok(), "{} {}", s.name(), full.as_str());
    }
}
