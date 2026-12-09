//! A byte-string interner: equal keys get equal dense ids.

use alloc::vec;
use alloc::vec::Vec;

const K: u64 = 0x9E37_79B9_7F4A_7C15;
const EMPTY: u32 = u32::MAX;

pub(crate) fn hash_bytes(b: &[u8]) -> u64 {
    let mut h = (b.len() as u64).wrapping_mul(K);
    let mut chunks = b.chunks_exact(8);
    for c in &mut chunks {
        let w = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        h = (h ^ w).wrapping_mul(K).rotate_left(29);
    }
    let rem = chunks.remainder();
    if !rem.is_empty() {
        let mut buf = [0u8; 8];
        buf[..rem.len()].copy_from_slice(rem);
        h = (h ^ u64::from_le_bytes(buf)).wrapping_mul(K).rotate_left(29);
    }
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^ (h >> 33)
}

/// Open addressing with linear probing. A slot holds an id and the high half of its hash,
/// so a probe touches the key bytes only when the hash halves agree.
pub(crate) struct Interner {
    arena: Vec<u8>,
    ends: Vec<usize>,
    slots: Vec<(u32, u32)>,
    mask: usize,
}

impl Interner {
    pub fn with_capacity(n: usize) -> Interner {
        let cap = (n.max(8) * 2).next_power_of_two();
        Interner { arena: Vec::new(), ends: Vec::with_capacity(n), slots: vec![(EMPTY, 0); cap], mask: cap - 1 }
    }

    /// The number of distinct keys so far; ids are `0..len()`.
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn get(&self, id: u32) -> &[u8] {
        let i = id as usize;
        let start = if i == 0 { 0 } else { self.ends[i - 1] };
        &self.arena[start..self.ends[i]]
    }

    /// The id of `key`, adding it if new (new ids count up from 0).
    pub fn intern(&mut self, key: &[u8]) -> u32 {
        let h = hash_bytes(key);
        let fp = (h >> 32) as u32;
        let mut i = (h as usize) & self.mask;
        loop {
            let (id, f) = self.slots[i];
            if id == EMPTY {
                break;
            }
            if f == fp && self.get(id) == key {
                return id;
            }
            i = (i + 1) & self.mask;
        }
        let id = self.ends.len() as u32;
        self.arena.extend_from_slice(key);
        self.ends.push(self.arena.len());
        self.slots[i] = (id, fp);
        if self.ends.len() * 2 > self.slots.len() {
            self.grow();
        }
        id
    }

    fn grow(&mut self) {
        let cap = self.slots.len() * 2;
        let old = core::mem::replace(&mut self.slots, vec![(EMPTY, 0); cap]);
        self.mask = cap - 1;
        for (id, _) in old.into_iter().filter(|s| s.0 != EMPTY) {
            let h = hash_bytes(self.get(id));
            let mut i = (h as usize) & self.mask;
            while self.slots[i].0 != EMPTY {
                i = (i + 1) & self.mask;
            }
            self.slots[i] = (id, (h >> 32) as u32);
        }
    }
}

/// Rows grouped by id, each group in row order (compressed sparse rows).
pub(crate) struct Groups {
    start: Vec<u32>,
    rows: Vec<u32>,
}

impl Groups {
    pub fn new(ids: &[u32], n_ids: usize) -> Groups {
        let mut start = vec![0u32; n_ids + 1];
        for &id in ids {
            start[id as usize + 1] += 1;
        }
        for i in 0..n_ids {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut rows = vec![0u32; ids.len()];
        for (r, &id) in ids.iter().enumerate() {
            rows[fill[id as usize] as usize] = r as u32;
            fill[id as usize] += 1;
        }
        Groups { start, rows }
    }

    pub fn get(&self, id: usize) -> &[u32] {
        &self.rows[self.start[id] as usize..self.start[id + 1] as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interner() {
        let mut t = Interner::with_capacity(0);
        let keys: Vec<Vec<u8>> = (0..10_000u32).map(|i| alloc::format!("k{}", i % 3000).into_bytes()).collect();
        let ids: Vec<u32> = keys.iter().map(|k| t.intern(k)).collect();
        assert_eq!(t.len(), 3000);
        for (k, &id) in keys.iter().zip(&ids) {
            assert_eq!(t.get(id), &k[..]);
            assert_eq!(t.intern(k), id);
        }
        assert_eq!(t.intern(b""), 3000);
        assert_eq!(t.get(3000), b"");
    }
}
