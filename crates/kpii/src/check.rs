//! Check digits and dates. Digits are values 0..=9, not ASCII.

/// Is `y-m-d` a real Gregorian date?
pub fn valid_date(y: u32, m: u32, d: u32) -> bool {
    if !(1..=12).contains(&m) || d == 0 {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    d <= days
}

/// Resident (`foreign == false`) or foreigner registration number check digit.
/// Resident: `(11 - Σ d[i]·w[i] mod 11) mod 10` with weights 2..9,2..5.
/// Foreigner: `(13 - Σ mod 11) mod 10`.
pub fn rrn_check_ok(d: &[u8; 13], foreign: bool) -> bool {
    const W: [u32; 12] = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
    let s: u32 = d[..12].iter().zip(W).map(|(&x, w)| x as u32 * w).sum();
    let c = if foreign { (13 - s % 11) % 10 } else { (11 - s % 11) % 10 };
    c == d[12] as u32
}

/// Luhn (ISO/IEC 7812) check over all digits.
pub fn luhn_ok(d: &[u8]) -> bool {
    let mut s = 0u32;
    for (i, &x) in d.iter().rev().enumerate() {
        let mut v = x as u32;
        if i % 2 == 1 {
            v *= 2;
            if v > 9 {
                v -= 9;
            }
        }
        s += v;
    }
    s % 10 == 0
}

/// EAN-13 / GTIN-13 check digit (product barcodes; Korea's prefix is 880).
pub fn ean13_ok(d: &[u8]) -> bool {
    if d.len() != 13 {
        return false;
    }
    let s: u32 = d[..12].iter().enumerate().map(|(i, &x)| x as u32 * if i % 2 == 1 { 3 } else { 1 }).sum();
    (10 - s % 10) % 10 == d[12] as u32
}

/// 사업자등록번호 check digit (weights 1,3,7,1,3,7,1,3,5 plus the carry of the 9th).
pub fn bizno_ok(d: &[u8]) -> bool {
    if d.len() != 10 {
        return false;
    }
    const W: [u32; 9] = [1, 3, 7, 1, 3, 7, 1, 3, 5];
    let mut s: u32 = d[..9].iter().zip(W).map(|(&x, w)| x as u32 * w).sum();
    s += d[8] as u32 * 5 / 10;
    (10 - s % 10) % 10 == d[9] as u32
}

/// Is this the shape of a 법인등록번호: a registry office (1101-28xx), a kind of company
/// (11-15 회사, 21 사단법인, 22 재단법인), a serial number and a check digit (weights 1,2,1,2,...)?
pub(crate) fn company_ok(d: &[u8; 13]) -> bool {
    let office = d[0] * 10 + d[1];
    let kind = d[4] * 10 + d[5];
    let s: u32 = d[..12].iter().enumerate().map(|(i, &x)| x as u32 * (1 + i as u32 % 2)).sum();
    (11..=28).contains(&office) && matches!(kind, 11..=15 | 21 | 22) && (10 - s % 10) % 10 == d[12] as u32
}

/// Card issuer ranges (IIN) and the lengths each issues.
pub(crate) fn card_iin_ok(d: &[u8]) -> bool {
    let n = d.len();
    let p = |k: usize| d[..k].iter().fold(0u32, |a, &x| a * 10 + x as u32);
    let p1 = p(1);
    let p2 = p(2);
    let p3 = p(3);
    let p4 = p(4);
    match p1 {
        // Visa
        4 => n == 13 || n == 16 || n == 19,
        // Mastercard 51-55, 2221-2720
        5 => (51..=55).contains(&p2) && n == 16,
        2 => (2221..=2720).contains(&p4) && n == 16,
        3 => {
            // Amex 34/37, JCB 3528-3589, Diners 300-305/36/38/39
            ((p2 == 34 || p2 == 37) && n == 15)
                || ((3528..=3589).contains(&p4) && (16..=19).contains(&n))
                || (((300..=305).contains(&p3) || p2 == 36 || p2 == 38 || p2 == 39) && (14..=19).contains(&n))
        }
        // Discover 6011/644-649/65, UnionPay 62
        6 => (p4 == 6011 || (644..=649).contains(&p3) || p2 == 65 || p2 == 62) && (16..=19).contains(&n),
        // Korean domestic-only cards (BC and others issue 94xx)
        9 => p2 == 94 && n == 16,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ds(s: &str) -> alloc::vec::Vec<u8> {
        s.bytes().filter(u8::is_ascii_digit).map(|c| c - b'0').collect()
    }
    #[test]
    fn known_values() {
        let mut a = [0u8; 13];
        a.copy_from_slice(&ds("900101-1234568"));
        assert!(rrn_check_ok(&a, false));
        assert!(luhn_ok(&ds("4111 1111 1111 1111")));
        assert!(!luhn_ok(&ds("4111 1111 1111 1112")));
        assert!(ean13_ok(&ds("8801234567893")));
        assert!(ean13_ok(&ds("9788937460449")));
        assert!(bizno_ok(&ds("220-81-62517")));
        assert!(valid_date(2024, 2, 29) && !valid_date(2023, 2, 29) && !valid_date(1900, 2, 29));
        assert!(card_iin_ok(&ds("4111111111111111")) && card_iin_ok(&ds("378282246310005")));
    }
}
