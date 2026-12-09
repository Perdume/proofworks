//! PEP 440 numbers are unbounded, so they are kept as decimal digit strings
//! without leading zeros (`"0"` for zero), the form `pep440::parse` produces.

use alloc::string::String;
use core::cmp::Ordering;

/// Numeric order of two normalized digit strings.
pub(crate) fn cmp(a: &str, b: &str) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// `n + 1`.
pub(crate) fn inc(n: &str) -> String {
    let mut digits: alloc::vec::Vec<u8> = n.bytes().collect();
    let mut i = digits.len();
    loop {
        if i == 0 {
            digits.insert(0, b'1');
            break;
        }
        i -= 1;
        if digits[i] == b'9' {
            digits[i] = b'0';
        } else {
            digits[i] += 1;
            break;
        }
    }
    digits.into_iter().map(char::from).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn inc_and_cmp() {
        assert_eq!(super::inc("0"), "1");
        assert_eq!(super::inc("9"), "10");
        assert_eq!(super::inc("1299"), "1300");
        assert_eq!(super::inc("99999999999999999999"), "100000000000000000000");
        assert!(super::cmp("10", "9").is_gt());
        assert!(super::cmp("123", "124").is_lt());
    }
}
