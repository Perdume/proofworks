//! Big-endian readers over byte slices and the box (atom) walker.
//!
//! Every read is bounds-checked and returns `None` past the end, so a lying
//! length can only make a parse stop early, never index out of range.

/// A forward cursor over a byte slice.
#[derive(Clone)]
pub(crate) struct Cur<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Cur<'a> {
    pub(crate) fn new(d: &'a [u8]) -> Self {
        Cur { d, p: 0 }
    }
    pub(crate) fn left(&self) -> usize {
        self.d.len() - self.p
    }
    pub(crate) fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.p.checked_add(n)?;
        let s = self.d.get(self.p..end)?;
        self.p = end;
        Some(s)
    }
    pub(crate) fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }
    pub(crate) fn rest(&mut self) -> &'a [u8] {
        let s = &self.d[self.p..];
        self.p = self.d.len();
        s
    }
    pub(crate) fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }
    pub(crate) fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|s| u16::from_be_bytes([s[0], s[1]]))
    }
    pub(crate) fn u24(&mut self) -> Option<u32> {
        self.take(3).map(|s| u32::from_be_bytes([0, s[0], s[1], s[2]]))
    }
    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    pub(crate) fn i32(&mut self) -> Option<i32> {
        self.u32().map(|v| v as i32)
    }
    pub(crate) fn u64(&mut self) -> Option<u64> {
        self.take(8).map(|s| u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
    }
    pub(crate) fn fourcc(&mut self) -> Option<[u8; 4]> {
        self.take(4).map(|s| [s[0], s[1], s[2], s[3]])
    }
    /// Version byte and 24-bit flags of a full box.
    pub(crate) fn full(&mut self) -> Option<(u8, u32)> {
        let v = self.u8()?;
        Some((v, self.u24()?))
    }
}

pub(crate) fn be32(d: &[u8]) -> u32 {
    u32::from_be_bytes([d[0], d[1], d[2], d[3]])
}

pub(crate) fn be64(d: &[u8]) -> u64 {
    u64::from_be_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]])
}

/// One child box inside a parent's payload.
#[derive(Clone, Copy)]
pub(crate) struct Atom<'a> {
    pub(crate) typ: [u8; 4],
    /// Payload after the header.
    pub(crate) body: &'a [u8],
    /// The whole box, header included.
    pub(crate) whole: &'a [u8],
}

/// Children of a container payload. A box that claims more than its parent
/// holds is cut at the parent's end (as QuickTime players do); a size field
/// below the header length ends the walk; size 0 means "to the end".
pub(crate) struct Atoms<'a> {
    d: &'a [u8],
    p: usize,
}

pub(crate) fn atoms(d: &[u8]) -> Atoms<'_> {
    Atoms { d, p: 0 }
}

impl<'a> Iterator for Atoms<'a> {
    type Item = Atom<'a>;
    fn next(&mut self) -> Option<Atom<'a>> {
        let left = self.d.len() - self.p;
        if left < 8 {
            return None;
        }
        let h = &self.d[self.p..];
        let size32 = be32(h);
        let typ = [h[4], h[5], h[6], h[7]];
        let (hl, size) = match size32 {
            0 => (8usize, left as u64),
            1 => {
                if left < 16 {
                    return None;
                }
                (16, be64(&h[8..]))
            }
            n => (8, n as u64),
        };
        if size < hl as u64 {
            self.p = self.d.len();
            return None;
        }
        let size = size.min(left as u64) as usize;
        let whole = &self.d[self.p..self.p + size];
        self.p += size;
        Some(Atom { typ, body: &whole[hl..], whole })
    }
}

/// First child of type `t`.
pub(crate) fn child<'a>(d: &'a [u8], t: &[u8; 4]) -> Option<Atom<'a>> {
    atoms(d).find(|a| &a.typ == t)
}

/// Rescale `a * b / c` rounded to nearest, ties away from zero (the rounding
/// FFmpeg's `av_rescale` uses for edit-list durations). `c == 0` gives 0.
pub(crate) fn rescale(a: i64, b: i64, c: i64) -> i64 {
    if c == 0 {
        return 0;
    }
    let n = a as i128 * b as i128;
    let c = c as i128;
    let half = c.abs() / 2;
    let q = if (n >= 0) == (c > 0) { (n.abs() + half) / c.abs() } else { -((n.abs() + half) / c.abs()) };
    q.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rescale_rounds_half_away() {
        assert_eq!(rescale(276, 44100, 1000), 12172); // 12171.6
        assert_eq!(rescale(1, 1, 2), 1);
        assert_eq!(rescale(-1, 1, 2), -1);
        assert_eq!(rescale(5, 3, 0), 0);
    }

    #[test]
    fn atoms_cut_and_stop() {
        let d = [0, 0, 0, 12, b'a', b'b', b'c', b'd', 1, 2, 3, 4, 0, 0, 0, 99, b'x', b'y', b'z', b'w', 9];
        let v: alloc::vec::Vec<_> = atoms(&d).collect();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].body, &[1, 2, 3, 4]);
        assert_eq!(v[1].body, &[9]);
        let bad = [0, 0, 0, 3, b'a', b'b', b'c', b'd'];
        assert_eq!(atoms(&bad).count(), 0);
    }
}
