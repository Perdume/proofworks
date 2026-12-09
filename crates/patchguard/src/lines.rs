//! Line splitting and interning.
//!
//! A line is a byte slice that keeps its trailing `\n` when it has one, so a
//! final line without a newline is a different line from the same text with
//! one. That is exactly how `git apply` compares lines, and it makes the
//! "\ No newline at end of file" marker fall out of plain equality.

use alloc::vec;
use alloc::vec::Vec;

/// Split `buf` into lines, each including its `\n` if present.
pub(crate) fn split_lines(buf: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::with_capacity(buf.len() / 32 + 1);
    let mut start = 0;
    for (i, &b) in buf.iter().enumerate() {
        if b == b'\n' {
            out.push(&buf[start..=i]);
            start = i + 1;
        }
    }
    if start < buf.len() {
        out.push(&buf[start..]);
    }
    out
}

fn hash(s: &[u8]) -> u64 {
    // FxHash-style word-at-a-time mixing; only used for bucketing, every hit
    // is confirmed by comparing bytes.
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let mut h: u64 = s.len() as u64;
    let mut chunks = s.chunks_exact(8);
    for c in &mut chunks {
        let w = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        h = (h.rotate_left(5) ^ w).wrapping_mul(K);
    }
    for &b in chunks.remainder() {
        h = (h.rotate_left(5) ^ b as u64).wrapping_mul(K);
    }
    h ^ (h >> 29)
}

/// Maps distinct lines to dense `u32` ids.
pub(crate) struct Interner<'a> {
    slots: Vec<u32>, // 0 = empty, otherwise id + 1
    hashes: Vec<u64>,
    pub(crate) lines: Vec<&'a [u8]>,
}

impl<'a> Interner<'a> {
    pub(crate) fn new(expected: usize) -> Self {
        let cap = (expected.max(8) * 2).next_power_of_two();
        Interner { slots: vec![0; cap], hashes: Vec::new(), lines: Vec::new() }
    }

    pub(crate) fn len(&self) -> usize {
        self.lines.len()
    }

    fn find(&self, s: &[u8], h: u64) -> (usize, Option<u32>) {
        let mask = self.slots.len() - 1;
        let mut i = (h as usize) & mask;
        loop {
            let v = self.slots[i];
            if v == 0 {
                return (i, None);
            }
            let id = v - 1;
            if self.hashes[id as usize] == h && self.lines[id as usize] == s {
                return (i, Some(id));
            }
            i = (i + 1) & mask;
        }
    }

    pub(crate) fn intern(&mut self, s: &'a [u8]) -> u32 {
        let h = hash(s);
        let (slot, found) = self.find(s, h);
        if let Some(id) = found {
            return id;
        }
        let id = self.lines.len() as u32;
        self.lines.push(s);
        self.hashes.push(h);
        self.slots[slot] = id + 1;
        if self.lines.len() * 2 > self.slots.len() {
            self.grow();
        }
        id
    }

    #[cfg(test)]
    pub(crate) fn get(&self, s: &[u8]) -> Option<u32> {
        self.find(s, hash(s)).1
    }

    fn grow(&mut self) {
        let cap = self.slots.len() * 2;
        self.slots = vec![0; cap];
        let mask = cap - 1;
        for (id, &h) in self.hashes.iter().enumerate() {
            let mut i = (h as usize) & mask;
            while self.slots[i] != 0 {
                i = (i + 1) & mask;
            }
            self.slots[i] = id as u32 + 1;
        }
    }

    pub(crate) fn intern_all(&mut self, lines: &[&'a [u8]]) -> Vec<u32> {
        lines.iter().map(|l| self.intern(l)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_keeps_newlines() {
        assert_eq!(split_lines(b""), Vec::<&[u8]>::new());
        assert_eq!(split_lines(b"a"), vec![&b"a"[..]]);
        assert_eq!(split_lines(b"a\nb"), vec![&b"a\n"[..], &b"b"[..]]);
        assert_eq!(split_lines(b"a\n\n"), vec![&b"a\n"[..], &b"\n"[..]]);
    }

    #[test]
    fn interner_dedups_and_grows() {
        let words: Vec<Vec<u8>> = (0..1000).map(|i| alloc::format!("line {}\n", i % 300).into_bytes()).collect();
        let mut it = Interner::new(4);
        let ids: Vec<u32> = words.iter().map(|w| it.intern(w)).collect();
        assert_eq!(it.len(), 300);
        for (w, &id) in words.iter().zip(&ids) {
            assert_eq!(it.get(w), Some(id));
            assert_eq!(it.lines[id as usize], &w[..]);
        }
        assert_eq!(it.get(b"nope\n"), None);
    }
}
