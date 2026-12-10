//! Helpers shared by the tests: SHA-256, a seeded generator, listings and raw
//! field access for damaging files on purpose.
#![allow(dead_code)]

use cfbkit::{Cfb, Kind};

/// SHA-256 (FIPS 180-4), hex.
pub fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
        0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
        0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
        0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
        0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
        0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] =
        [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// A small seeded generator (xorshift64*).
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

/// A path as the CLI and the oracle print it: control characters, DEL and
/// backslash as `\xNN`.
pub fn show(path: &str) -> String {
    path.chars()
        .map(|c| {
            if (c as u32) < 0x20 || c == '\u{7f}' || c == '\\' { format!("\\x{:02x}", c as u32) } else { c.to_string() }
        })
        .collect()
}

/// Sorted `path<TAB>size<TAB>sha256` lines for streams and `path/<TAB>-<TAB>-`
/// for storages, the shape of `research/cfbkit/lo.py`'s listing.
pub fn listing(cfb: &Cfb) -> Vec<String> {
    let mut out = Vec::new();
    for (i, e) in cfb.entries().iter().enumerate() {
        let p = show(&cfb.path(i));
        match e.kind() {
            Kind::Root => {}
            Kind::Storage => out.push(format!("{p}/\t-\t-")),
            Kind::Stream => {
                let d = cfb.read_entry(i).expect("stream reads");
                assert_eq!(d.len() as u64, e.size());
                out.push(format!("{p}\t{}\t{}", d.len(), sha256(&d)));
            }
        }
    }
    out.sort();
    out
}

/// The same listing for a stream map that is about to be written.
pub fn listing_of(streams: &[(String, Vec<u8>)], storages: &[&str]) -> Vec<String> {
    let mut out: Vec<String> =
        streams.iter().map(|(p, d)| format!("{}\t{}\t{}", show(p), d.len(), sha256(d))).collect();
    let mut dirs = std::collections::BTreeSet::new();
    for (p, _) in streams {
        let parts: Vec<&str> = p.split('/').collect();
        for k in 1..parts.len() {
            dirs.insert(parts[..k].join("/"));
        }
    }
    for s in storages {
        let parts: Vec<&str> = s.split('/').collect();
        for k in 1..=parts.len() {
            dirs.insert(parts[..k].join("/"));
        }
    }
    out.extend(dirs.iter().map(|d| format!("{}/\t-\t-", show(d))));
    out.sort();
    out
}

pub fn u16at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
pub fn u32at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
pub fn set32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

/// Byte offsets of the parts of a file, found the plain way (for tests that
/// damage one field on purpose).
pub struct Map {
    pub ssz: usize,
    pub fat: Vec<u32>,
    pub fat_secs: Vec<u32>,
    pub dir_secs: Vec<u32>,
}

impl Map {
    pub fn of(b: &[u8]) -> Map {
        let ssz = 1usize << u16at(b, 30);
        let nfat = u32at(b, 44) as usize;
        let mut fat_secs: Vec<u32> = (0..nfat.min(109)).map(|k| u32at(b, 76 + 4 * k)).collect();
        let mut d = u32at(b, 68);
        while fat_secs.len() < nfat {
            let o = (d as usize + 1) * ssz;
            for k in 0..ssz / 4 - 1 {
                if fat_secs.len() < nfat {
                    fat_secs.push(u32at(b, o + 4 * k));
                }
            }
            d = u32at(b, o + ssz - 4);
        }
        let mut fat = Vec::new();
        for &f in &fat_secs {
            let o = (f as usize + 1) * ssz;
            fat.extend((0..ssz / 4).map(|k| u32at(b, o + 4 * k)));
        }
        let mut dir_secs = Vec::new();
        let mut s = u32at(b, 48);
        while s < 0xFFFF_FFFA {
            dir_secs.push(s);
            s = fat[s as usize];
        }
        Map { ssz, fat, fat_secs, dir_secs }
    }
    /// Offset of the FAT entry for sector `s`.
    pub fn fat_entry(&self, s: u32) -> usize {
        let per = self.ssz / 4;
        (self.fat_secs[s as usize / per] as usize + 1) * self.ssz + 4 * (s as usize % per)
    }
    /// Offset of directory entry `id`.
    pub fn dir_entry(&self, id: usize) -> usize {
        let per = self.ssz / 128;
        (self.dir_secs[id / per] as usize + 1) * self.ssz + 128 * (id % per)
    }
    /// Directory id of the entry named `name`.
    pub fn id_of(&self, b: &[u8], name: &str) -> usize {
        let want: Vec<u16> = name.encode_utf16().collect();
        for id in 0..self.dir_secs.len() * self.ssz / 128 {
            let o = self.dir_entry(id);
            let n = (u16at(b, o + 64) as usize / 2).saturating_sub(1);
            let got: Vec<u16> = (0..n).map(|k| u16at(b, o + 2 * k)).collect();
            if got == want {
                return id;
            }
        }
        panic!("no entry {name}");
    }
}
