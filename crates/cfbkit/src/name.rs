//! Directory entry names: validation and the specification's sort order.

use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::Error;

/// Longest name, in UTF-16 code units, without the terminating NUL.
pub(crate) const MAX_NAME: usize = 31;

/// One UTF-16 code unit upper-cased the way \[MS-CFB\] 2.6.4 compares names:
/// simple (one to one) upper-casing of the character; surrogates and characters
/// whose upper case is not a single BMP character stay as they are.
pub(crate) fn upper_unit(u: u16) -> u16 {
    if u < 0x80 {
        return (u as u8).to_ascii_uppercase() as u16;
    }
    let Some(c) = char::from_u32(u as u32) else {
        return u; // a surrogate
    };
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(x), None) if (x as u32) < 0x1_0000 => x as u32 as u16,
        _ => u,
    }
}

/// The key the directory tree is sorted by: length first, then the upper-cased
/// UTF-16 code units.
pub(crate) fn sort_key(units: &[u16]) -> (usize, Vec<u16>) {
    (units.len(), units.iter().map(|&u| upper_unit(u)).collect())
}

/// Compares two entry names the way the directory tree of a compound file is
/// ordered (\[MS-CFB\] 2.6.4): a shorter name (in UTF-16 code units) sorts
/// first; names of the same length compare by their upper-cased code units.
/// Names that differ only in letter case compare equal, and a storage may not
/// hold two such names.
pub fn compare_names(a: &str, b: &str) -> Ordering {
    let ua: Vec<u16> = a.encode_utf16().collect();
    let ub: Vec<u16> = b.encode_utf16().collect();
    ua.len().cmp(&ub.len()).then_with(|| {
        for (x, y) in ua.iter().zip(ub.iter()) {
            let o = upper_unit(*x).cmp(&upper_unit(*y));
            if o != Ordering::Equal {
                return o;
            }
        }
        Ordering::Equal
    })
}

/// Checks one path component for writing and returns its UTF-16 units.
pub(crate) fn check_component(c: &str) -> Result<Vec<u16>, Error> {
    if c.is_empty() {
        return Err(Error::BadName("empty name (a path starts or ends with '/' or holds '//')"));
    }
    if c.contains(['\\', ':', '!']) {
        return Err(Error::BadName("names may not contain \\ : or !"));
    }
    if c.contains('\0') {
        return Err(Error::BadName("names may not contain NUL"));
    }
    let units: Vec<u16> = c.encode_utf16().collect();
    if units.len() > MAX_NAME {
        return Err(Error::BadName("longer than 31 UTF-16 code units"));
    }
    Ok(units)
}
