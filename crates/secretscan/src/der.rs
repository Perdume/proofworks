//! A strict DER reader for the few structures private keys use.

use crate::bignum::Big;

/// A cursor over DER bytes.
pub struct Der<'a> {
    pub b: &'a [u8],
    pub p: usize,
}

impl<'a> Der<'a> {
    pub fn new(b: &'a [u8]) -> Der<'a> {
        Der { b, p: 0 }
    }
    pub fn done(&self) -> bool {
        self.p == self.b.len()
    }
    /// Read one element: `(tag, contents)`. Lengths must be minimal (DER).
    pub fn any(&mut self) -> Option<(u8, &'a [u8])> {
        let tag = *self.b.get(self.p)?;
        let l0 = *self.b.get(self.p + 1)?;
        let mut p = self.p + 2;
        let len = if l0 < 0x80 {
            l0 as usize
        } else {
            let k = (l0 & 0x7F) as usize;
            if k == 0 || k > 4 {
                return None;
            }
            let mut n = 0usize;
            for i in 0..k {
                n = (n << 8) | *self.b.get(p + i)? as usize;
            }
            if n < 0x80 || (k > 1 && n >> (8 * (k - 1)) == 0) {
                return None; // not minimal
            }
            p += k;
            n
        };
        let end = p.checked_add(len)?;
        if end > self.b.len() {
            return None;
        }
        self.p = end;
        Some((tag, &self.b[p..end]))
    }
    pub fn expect(&mut self, tag: u8) -> Option<&'a [u8]> {
        match self.any()? {
            (t, c) if t == tag => Some(c),
            _ => None,
        }
    }
    /// A non-negative INTEGER in minimal two's complement.
    pub fn uint(&mut self) -> Option<Big> {
        let c = self.expect(0x02)?;
        if c.is_empty() || c[0] & 0x80 != 0 {
            return None;
        }
        if c.len() > 1 && c[0] == 0 && c[1] & 0x80 == 0 {
            return None;
        }
        Some(Big::from_be(c))
    }
    /// A small INTEGER.
    pub fn small(&mut self) -> Option<u32> {
        let b = self.uint()?;
        if b.0.len() > 1 {
            return None;
        }
        Some(*b.0.first().unwrap_or(&0))
    }
}
