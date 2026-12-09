//! Wire-format primitives: varints, tags, wire types.

use alloc::vec::Vec;

/// Largest valid field number, 2^29 - 1.
pub const MAX_FIELD: u32 = (1 << 29) - 1;

/// Wire type 0: varint.
pub const VARINT: u8 = 0;
/// Wire type 1: 8 bytes, little endian.
pub const I64: u8 = 1;
/// Wire type 2: length-delimited.
pub const LEN: u8 = 2;
/// Wire type 3: start of a group.
pub const SGROUP: u8 = 3;
/// Wire type 4: end of a group.
pub const EGROUP: u8 = 4;
/// Wire type 5: 4 bytes, little endian.
pub const I32: u8 = 5;

/// A varint as it was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Varint {
    /// The value, bits above 64 discarded.
    pub value: u64,
    /// Bytes used.
    pub len: usize,
    /// No shorter encoding of `value` exists (and nothing was discarded).
    pub minimal: bool,
    /// The tenth byte carried bits above bit 63 (they were discarded).
    pub overflow: bool,
}

/// Why a varint could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarintError {
    /// The input ended inside the varint.
    Truncated,
    /// More than ten bytes.
    TooLong,
}

/// Reads a varint starting at `buf[pos]`.
///
/// Up to ten bytes are accepted. Bits of the tenth byte above bit 63 are
/// discarded and reported in [`Varint::overflow`].
pub fn read_varint(buf: &[u8], pos: usize) -> Result<Varint, VarintError> {
    let mut value: u64 = 0;
    let mut i = 0usize;
    loop {
        if i == 10 {
            return Err(VarintError::TooLong);
        }
        let Some(&b) = buf.get(pos + i) else {
            return Err(VarintError::Truncated);
        };
        let low = (b & 0x7f) as u64;
        let mut overflow = false;
        if i == 9 {
            overflow = low > 1;
            value |= (low & 1) << 63;
        } else {
            value |= low << (7 * i);
        }
        i += 1;
        if b < 0x80 {
            let minimal = !overflow && (i == 1 || b != 0) && i == varint_len(value);
            return Ok(Varint { value, len: i, minimal, overflow });
        }
    }
}

/// Bytes the shortest encoding of `v` takes (1 to 10).
pub fn varint_len(v: u64) -> usize {
    let bits = 64 - (v | 1).leading_zeros() as usize;
    bits.div_ceil(7)
}

/// Appends the shortest encoding of `v`.
pub fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// Appends a tag.
pub fn put_tag(out: &mut Vec<u8>, number: u32, wire_type: u8) {
    put_varint(out, ((number as u64) << 3) | wire_type as u64);
}

/// ZigZag-encodes a 64-bit signed value.
pub fn zigzag64(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

/// Decodes a ZigZag 64-bit value.
pub fn unzigzag64(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

/// ZigZag-encodes a 32-bit signed value.
pub fn zigzag32(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

/// Decodes a ZigZag 32-bit value.
pub fn unzigzag32(v: u32) -> i32 {
    ((v >> 1) as i32) ^ -((v & 1) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints() {
        for (bytes, value, minimal, overflow) in [
            (&[0x00][..], 0u64, true, false),
            (&[0x80, 0x00][..], 0, false, false),
            (&[0x7f][..], 127, true, false),
            (&[0x80, 0x01][..], 128, true, false),
            (&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01][..], u64::MAX, true, false),
            (&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x03][..], u64::MAX, false, true),
            (&[0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x00][..], 0, false, false),
        ] {
            let v = read_varint(bytes, 0).unwrap();
            assert_eq!((v.value, v.len, v.minimal, v.overflow), (value, bytes.len(), minimal, overflow), "{bytes:02x?}");
        }
        assert_eq!(read_varint(&[0x80], 0), Err(VarintError::Truncated));
        assert_eq!(read_varint(&[0x80; 11], 0), Err(VarintError::TooLong));
        for v in [0u64, 1, 127, 128, 300, u32::MAX as u64, u64::MAX] {
            let mut out = Vec::new();
            put_varint(&mut out, v);
            assert_eq!(out.len(), varint_len(v));
            let r = read_varint(&out, 0).unwrap();
            assert!(r.minimal && r.value == v);
        }
    }

    #[test]
    fn zigzag() {
        for v in [0i64, -1, 1, i64::MIN, i64::MAX] {
            assert_eq!(unzigzag64(zigzag64(v)), v);
        }
        for v in [0i32, -1, 1, i32::MIN, i32::MAX] {
            assert_eq!(unzigzag32(zigzag32(v)), v);
        }
        assert_eq!(zigzag32(-1), 1);
        assert_eq!(zigzag64(1), 2);
    }
}
