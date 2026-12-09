//! Small hash tables for `no_std`: string interning and fixed-width `u32`
//! tuple interning (open addressing, linear probing).
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

const K: u64 = 0x9E37_79B9_7F4A_7C15;

#[inline]
fn mix(h: u64) -> u64 {
    let h = (h ^ (h >> 31)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let h = (h ^ (h >> 29)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 32)
}

/// FNV-style hash of bytes, finished with a 64-bit mixer.
pub(crate) fn hash_bytes(b: &[u8]) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    let mut ch = b.chunks_exact(8);
    for c in &mut ch {
        let w = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        h = (h ^ w).wrapping_mul(K).rotate_left(29);
    }
    for &x in ch.remainder() {
        h = (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01B3);
    }
    mix(h ^ b.len() as u64)
}

#[inline]
fn hash_words(w: &[u32]) -> u64 {
    let mut h: u64 = 0;
    for &x in w {
        h = (h.rotate_left(26) ^ x as u64).wrapping_mul(K);
    }
    mix(h)
}

fn capacity_for(n: usize) -> usize {
    (n.max(4) * 2).next_power_of_two()
}

/// Interns strings: the same text gets the same id, ids count from 0.
pub(crate) struct StrIntern {
    slots: Vec<u32>,
    pub(crate) items: Vec<String>,
}

impl StrIntern {
    pub(crate) fn new() -> Self {
        StrIntern {
            slots: vec![u32::MAX; 16],
            items: Vec::new(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }

    /// The id of `s`, adding it when new.
    pub(crate) fn id(&mut self, s: &str) -> u32 {
        if (self.items.len() + 1) * 2 > self.slots.len() {
            self.grow();
        }
        let mask = self.slots.len() - 1;
        let mut i = hash_bytes(s.as_bytes()) as usize & mask;
        loop {
            let v = self.slots[i];
            if v == u32::MAX {
                let id = self.items.len() as u32;
                self.slots[i] = id;
                self.items.push(String::from(s));
                return id;
            }
            if self.items[v as usize] == s {
                return v;
            }
            i = (i + 1) & mask;
        }
    }

    fn grow(&mut self) {
        let cap = capacity_for(self.items.len() + 1);
        let mask = cap - 1;
        let mut slots = vec![u32::MAX; cap];
        for (id, s) in self.items.iter().enumerate() {
            let mut i = hash_bytes(s.as_bytes()) as usize & mask;
            while slots[i] != u32::MAX {
                i = (i + 1) & mask;
            }
            slots[i] = id as u32;
        }
        self.slots = slots;
    }
}

/// Interns tuples of `width` words; ids count from 0 and the tuples are kept
/// flat in `keys` (tuple `i` is `keys[i*width..(i+1)*width]`).
pub(crate) struct TupleMap {
    width: usize,
    slots: Vec<u32>,
    hashes: Vec<u32>,
    pub(crate) keys: Vec<u32>,
    len: usize,
}

impl TupleMap {
    pub(crate) fn with_capacity(width: usize, n: usize) -> Self {
        let cap = capacity_for(n);
        TupleMap {
            width,
            slots: vec![u32::MAX; cap],
            hashes: Vec::with_capacity(n),
            keys: Vec::with_capacity(n * width),
            len: 0,
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// The id of tuple `t` (`t.len() == width`) and whether it is new.
    #[inline]
    pub(crate) fn id(&mut self, t: &[u32]) -> (u32, bool) {
        if (self.len + 1) * 2 > self.slots.len() {
            self.grow();
        }
        let h = hash_words(t);
        let tag = (h >> 32) as u32;
        let mask = self.slots.len() - 1;
        let mut i = h as usize & mask;
        let w = self.width;
        loop {
            let v = self.slots[i];
            if v == u32::MAX {
                let id = self.len as u32;
                self.slots[i] = id;
                self.hashes.push(tag);
                self.keys.extend_from_slice(t);
                self.len += 1;
                return (id, true);
            }
            let vi = v as usize;
            if self.hashes[vi] == tag && &self.keys[vi * w..vi * w + w] == t {
                return (v, false);
            }
            i = (i + 1) & mask;
        }
    }

    /// The id of tuple `t` if present.
    #[cfg(test)]
    pub(crate) fn get(&self, t: &[u32]) -> Option<u32> {
        let h = hash_words(t);
        let tag = (h >> 32) as u32;
        let mask = self.slots.len() - 1;
        let mut i = h as usize & mask;
        let w = self.width;
        loop {
            let v = self.slots[i];
            if v == u32::MAX {
                return None;
            }
            let vi = v as usize;
            if self.hashes[vi] == tag && &self.keys[vi * w..vi * w + w] == t {
                return Some(v);
            }
            i = (i + 1) & mask;
        }
    }

    fn grow(&mut self) {
        let cap = capacity_for(self.len + 1);
        let mask = cap - 1;
        let mut slots = vec![u32::MAX; cap];
        let w = self.width;
        for id in 0..self.len {
            let h = hash_words(&self.keys[id * w..id * w + w]);
            let mut i = h as usize & mask;
            while slots[i] != u32::MAX {
                i = (i + 1) & mask;
            }
            slots[i] = id as u32;
        }
        self.slots = slots;
    }
}

/// Interns `u64` keys other than `u64::MAX`; ids count from 0. Key and id
/// share a slot so that a probe touches one cache line.
pub(crate) struct U64Map {
    slots: Vec<(u64, u32)>,
    len: usize,
}

impl U64Map {
    pub(crate) fn with_capacity(n: usize) -> Self {
        U64Map {
            slots: vec![(u64::MAX, 0); capacity_for(n)],
            len: 0,
        }
    }

    /// The id of `k` and whether it is new.
    #[inline]
    pub(crate) fn id(&mut self, k: u64) -> (u32, bool) {
        if (self.len + 1) * 2 > self.slots.len() {
            self.grow();
        }
        let mask = self.slots.len() - 1;
        let mut i = mix(k) as usize & mask;
        loop {
            let (key, v) = self.slots[i];
            if key == k {
                return (v, false);
            }
            if key == u64::MAX {
                let id = self.len as u32;
                self.slots[i] = (k, id);
                self.len += 1;
                return (id, true);
            }
            i = (i + 1) & mask;
        }
    }

    fn grow(&mut self) {
        let cap = capacity_for(self.len + 1);
        let mask = cap - 1;
        let mut slots = vec![(u64::MAX, 0u32); cap];
        for &(k, v) in &self.slots {
            if k == u64::MAX {
                continue;
            }
            let mut i = mix(k) as usize & mask;
            while slots[i].0 != u64::MAX {
                i = (i + 1) & mask;
            }
            slots[i] = (k, v);
        }
        self.slots = slots;
    }
}

/// A set of `u64` values (for distinct (class, value) pairs).
pub(crate) struct U64Set {
    slots: Vec<u64>,
    len: usize,
}

impl U64Set {
    pub(crate) fn with_capacity(n: usize) -> Self {
        U64Set {
            slots: vec![u64::MAX; capacity_for(n)],
            len: 0,
        }
    }

    /// Adds `x` (not `u64::MAX`); true when it was new.
    #[inline]
    pub(crate) fn insert(&mut self, x: u64) -> bool {
        if (self.len + 1) * 2 > self.slots.len() {
            let old = core::mem::take(&mut self.slots);
            self.slots = vec![u64::MAX; capacity_for(self.len + 1)];
            self.len = 0;
            for v in old {
                if v != u64::MAX {
                    self.insert(v);
                }
            }
        }
        let mask = self.slots.len() - 1;
        let mut i = mix(x) as usize & mask;
        loop {
            let v = self.slots[i];
            if v == u64::MAX {
                self.slots[i] = x;
                self.len += 1;
                return true;
            }
            if v == x {
                return false;
            }
            i = (i + 1) & mask;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interning() {
        let mut s = StrIntern::new();
        let ids: Vec<u32> = (0..1000)
            .map(|i| s.id(&alloc::format!("v{}", i % 300)))
            .collect();
        assert_eq!(s.len(), 300);
        assert_eq!(ids[0], ids[300]);
        let mut t = TupleMap::with_capacity(3, 1);
        for i in 0..5000u32 {
            let (id, new) = t.id(&[i % 97, i % 13, 7]);
            assert_eq!(new, i < 97 * 13);
            assert_eq!(t.get(&[i % 97, i % 13, 7]), Some(id));
        }
        assert_eq!(t.len(), 97 * 13);
        assert_eq!(t.get(&[1, 2, 8]), None);
        let mut m = U64Map::with_capacity(1);
        for i in 0..5000u64 {
            let (id, new) = m.id(i % 777 * 1_000_003);
            assert_eq!(new, i < 777);
            assert_eq!(id as u64, i % 777);
        }
        let mut u = U64Set::with_capacity(1);
        assert!((0..1000u64).all(|i| u.insert(i * 7)));
        assert!(!(0..1000u64).any(|i| u.insert(i * 7)));
    }
}
