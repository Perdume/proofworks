//! Shared test helpers: the torture schema, a seeded RNG, a generator of
//! random message values (normalized: exactly the value space whose
//! canonical encodings the crate claims are unique), and a mutator.
#![allow(dead_code)]

use protocanon::schema::{Field, Presence, Schema, Type};
use protocanon::value::{MapKey, Msg, Slot, Val};
use std::collections::BTreeMap;

pub const TORTURE: &[u8] = include_bytes!("../data/torture.pb");

pub fn schema() -> Schema {
    protocanon::parse_descriptor_set(TORTURE).expect("torture.pb")
}

/// The message types the generators exercise (map entries excluded).
pub fn roots(s: &Schema) -> Vec<usize> {
    s.messages.iter().enumerate().filter(|(_, m)| !m.map_entry).map(|(i, _)| i).collect()
}

/// xorshift64*: deterministic, seedable, no dependencies.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }
}

const INTERESTING: &[u64] = &[
    0, 1, 2, 63, 64, 127, 128, 255, 300, 16383, 16384, 0x7fff_ffff, 0x8000_0000, 0xffff_ffff,
    0x1_0000_0000, 0x7fff_ffff_ffff_ffff, 0x8000_0000_0000_0000, u64::MAX, u64::MAX - 1,
];

fn raw64(r: &mut Rng) -> u64 {
    match r.below(4) {
        0 => INTERESTING[r.below(INTERESTING.len() as u64) as usize],
        1 => INTERESTING[r.below(INTERESTING.len() as u64) as usize].wrapping_neg(),
        2 => r.below(300),
        _ => r.next() >> r.below(64),
    }
}

fn float_bits(r: &mut Rng, double: bool) -> u64 {
    let specials32: &[u64] = &[0, 0x8000_0000, 0x3f80_0000, 0x7f80_0000, 0xff80_0000, 0x7fc0_0000, 0x7f80_0001, 0xffc0_0001, 1];
    let specials64: &[u64] = &[
        0, 0x8000_0000_0000_0000, 0x3ff0_0000_0000_0000, 0x7ff0_0000_0000_0000, 0x7ff8_0000_0000_0000,
        0x7ff0_0000_0000_0001, 0xfff8_0000_0000_0001, 1,
    ];
    let s = if double { specials64 } else { specials32 };
    if r.chance(1, 2) {
        s[r.below(s.len() as u64) as usize]
    } else if double {
        r.next()
    } else {
        r.next() as u32 as u64
    }
}

fn utf8_string(r: &mut Rng) -> Vec<u8> {
    let n = r.below(6);
    let mut s = String::new();
    for _ in 0..n {
        let c = match r.below(6) {
            0 => 'a',
            1 => char::from_u32(0x80 + r.below(0x780) as u32).unwrap_or('b'),
            2 => char::from_u32(0x800 + r.below(0xD000) as u32).unwrap_or('c'),
            3 => char::from_u32(0xE000 + r.below(0x2000) as u32).unwrap_or('d'),
            4 => char::from_u32(0x10000 + r.below(0xFFFFF) as u32).unwrap_or('e'),
            _ => (b' ' + r.below(95) as u8) as char,
        };
        s.push(c);
    }
    s.into_bytes()
}

/// A random value of a non-message field type, normalized.
pub fn scalar(s: &Schema, f: &Field, r: &mut Rng) -> Val {
    match f.ty {
        Type::String => Val::Bytes(utf8_string(r)),
        Type::Bytes => {
            let n = r.below(5);
            Val::Bytes((0..n).map(|_| r.next() as u8).collect())
        }
        Type::Bool => Val::Int(r.below(2)),
        Type::Float => Val::Int(float_bits(r, false)),
        Type::Double => Val::Int(float_bits(r, true)),
        Type::Int32 | Type::Sint32 | Type::Sfixed32 => Val::Int(raw64(r) as u32 as i32 as i64 as u64),
        Type::Uint32 | Type::Fixed32 => Val::Int(raw64(r) as u32 as u64),
        Type::Enum => {
            let e = s.enum_of(f);
            if e.closed || r.chance(3, 4) {
                Val::Int(e.values[r.below(e.values.len() as u64) as usize] as i64 as u64)
            } else {
                Val::Int(raw64(r) as u32 as i32 as i64 as u64)
            }
        }
        _ => Val::Int(raw64(r)),
    }
}

fn is_default(v: &Val) -> bool {
    matches!(v, Val::Int(0)) || matches!(v, Val::Bytes(b) if b.is_empty())
}

/// A random message value of type `mi`, at most `depth` levels deep.
pub fn message(s: &Schema, mi: usize, r: &mut Rng, depth: u32) -> Msg {
    let desc = &s.messages[mi];
    let mut m = Msg::default();
    let mut oneof_used = vec![false; desc.oneofs.len()];
    let density = 1 + r.below(4);
    for f in &desc.fields {
        let required = f.presence == Presence::Required;
        if !required && !r.chance(density, 6) {
            continue;
        }
        if f.ty.is_message() && depth == 0 && !required {
            continue;
        }
        if let Some(o) = f.oneof {
            if oneof_used[o as usize] {
                continue;
            }
            oneof_used[o as usize] = true;
        }
        let one = |r: &mut Rng| -> Val {
            if f.ty.is_message() {
                Val::Msg(Box::new(message(s, f.target as usize, r, depth.saturating_sub(1))))
            } else {
                scalar(s, f, r)
            }
        };
        if f.map {
            let (kf, vf) = s.map_kv(f);
            let mut map = BTreeMap::new();
            for _ in 0..1 + r.below(3) {
                let k = scalar(s, kf, r);
                let v = if vf.ty.is_message() {
                    if depth == 0 { Val::Msg(Box::default()) } else { Val::Msg(Box::new(message(s, vf.target as usize, r, depth - 1))) }
                } else {
                    scalar(s, vf, r)
                };
                map.insert(MapKey::new(kf, &k), v);
            }
            m.fields.insert(f.number, Slot::Map(map));
        } else if f.repeated {
            let n = 1 + r.below(4);
            let vs: Vec<Val> = (0..n).map(|_| one(r)).collect();
            m.fields.insert(f.number, Slot::Many(vs));
        } else {
            let v = one(r);
            if f.presence == Presence::Implicit && is_default(&v) {
                continue;
            }
            m.fields.insert(f.number, Slot::One(v));
        }
    }
    m
}

/// Splits a message encoding into its top-level records (None if it does
/// not parse as a record sequence).
pub fn records(b: &[u8]) -> Option<Vec<std::ops::Range<usize>>> {
    use protocanon::wire::{self, read_varint};
    let mut out = Vec::new();
    let mut p = 0;
    while p < b.len() {
        let start = p;
        let t = read_varint(b, p).ok()?;
        p += t.len;
        let (num, wt) = (t.value >> 3, (t.value & 7) as u8);
        match wt {
            wire::VARINT => p += read_varint(b, p).ok()?.len,
            wire::I64 => p += 8,
            wire::I32 => p += 4,
            wire::LEN => {
                let n = read_varint(b, p).ok()?;
                p = p.checked_add(n.len)?.checked_add(usize::try_from(n.value).ok()?)?;
            }
            wire::SGROUP => {
                // find the matching end tag by scanning nested records
                let mut depth = 1;
                while depth > 0 {
                    let t = read_varint(b, p).ok()?;
                    p += t.len;
                    match (t.value & 7) as u8 {
                        wire::VARINT => p += read_varint(b, p).ok()?.len,
                        wire::I64 => p += 8,
                        wire::I32 => p += 4,
                        wire::LEN => {
                            let n = read_varint(b, p).ok()?;
                            p = p.checked_add(n.len)?.checked_add(usize::try_from(n.value).ok()?)?;
                        }
                        wire::SGROUP => depth += 1,
                        wire::EGROUP => depth -= 1,
                        _ => return None,
                    }
                    if p > b.len() {
                        return None;
                    }
                }
                let _ = num;
            }
            _ => return None,
        }
        if p > b.len() {
            return None;
        }
        out.push(start..p);
    }
    Some(out)
}

/// One random mutation of `b` (structure-aware when the bytes split into
/// records, byte-level otherwise).
pub fn mutate(b: &[u8], r: &mut Rng) -> Vec<u8> {
    let mut v = b.to_vec();
    let recs = records(b);
    match r.below(12) {
        0 if !v.is_empty() => {
            let i = r.below(v.len() as u64) as usize;
            v[i] = r.next() as u8;
        }
        1 if !v.is_empty() => {
            let i = r.below(v.len() as u64) as usize;
            v[i] ^= 1 << r.below(8);
        }
        2 => {
            let i = r.below(v.len() as u64 + 1) as usize;
            v.insert(i, [0x00, 0x80, 0x01, 0x7f, 0xff, 0x08, 0x0a, 0x12][r.below(8) as usize]);
        }
        3 if !v.is_empty() => {
            let i = r.below(v.len() as u64) as usize;
            v.remove(i);
        }
        4 if !v.is_empty() => {
            let n = r.below(v.len() as u64 + 1) as usize;
            v.truncate(n);
        }
        5 => {
            // duplicate a record
            if let Some(rs) = recs.filter(|rs| !rs.is_empty()) {
                let x = rs[r.below(rs.len() as u64) as usize].clone();
                let at = rs[r.below(rs.len() as u64) as usize].end;
                let chunk = b[x].to_vec();
                v.splice(at..at, chunk);
            }
        }
        6 => {
            // swap two records
            if let Some(rs) = recs.filter(|rs| rs.len() >= 2) {
                let i = r.below(rs.len() as u64 - 1) as usize;
                let (a, c) = (rs[i].clone(), rs[i + 1].clone());
                let mut out = b[..a.start].to_vec();
                out.extend_from_slice(&b[c.clone()]);
                out.extend_from_slice(&b[a]);
                out.extend_from_slice(&b[c.end..]);
                v = out;
            }
        }
        7 if !v.is_empty() => {
            // make the varint at a random byte one byte longer
            let i = r.below(v.len() as u64) as usize;
            let mut j = i;
            while j < v.len() && v[j] & 0x80 != 0 {
                j += 1;
            }
            if j < v.len() {
                v[j] |= 0x80;
                v.insert(j + 1, 0x00);
            }
        }
        8 => {
            // append a random small record
            let num = [1u64, 2, 5, 13, 17, 31, 51, 53, 61, 99, 19000, 536870911][r.below(12) as usize];
            let wt = r.below(6);
            let mut rec = Vec::new();
            protocanon::wire::put_varint(&mut rec, (num << 3) | wt);
            match wt {
                0 => protocanon::wire::put_varint(&mut rec, raw64(r)),
                1 => rec.extend_from_slice(&r.next().to_le_bytes()),
                2 => {
                    let n = r.below(4) as usize;
                    rec.push(n as u8);
                    for _ in 0..n {
                        rec.push(r.next() as u8);
                    }
                }
                3 => protocanon::wire::put_varint(&mut rec, (num << 3) | 4),
                5 => rec.extend_from_slice(&(r.next() as u32).to_le_bytes()),
                _ => {}
            }
            let at = match &recs {
                Some(rs) if !rs.is_empty() => rs[r.below(rs.len() as u64) as usize].end,
                _ => v.len(),
            };
            v.splice(at..at, rec);
        }
        9 => {
            // delete a record
            if let Some(rs) = recs.filter(|rs| !rs.is_empty()) {
                let x = rs[r.below(rs.len() as u64) as usize].clone();
                v.drain(x);
            }
        }
        10 if !v.is_empty() => {
            let i = r.below(v.len() as u64) as usize;
            v[i] = [0x00, 0x01, 0x7f, 0x80, 0xff, 0x02, 0x10][r.below(7) as usize];
        }
        _ => {
            // concatenate with itself (merge semantics)
            let c = v.clone();
            v.extend_from_slice(&c);
        }
    }
    v
}

/// The differential's generated inputs: `examples/gen SEED COUNT ROUNDS`
/// prints exactly these, as "TYPE HEX" lines.
pub fn gen_inputs(s: &Schema, seed: u64, count: u64, rounds: u64) -> Vec<(usize, Vec<u8>)> {
    let roots = roots(s);
    let mut r = Rng::new(seed);
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count {
        let mi = roots[(i % roots.len() as u64) as usize];
        let v = message(s, mi, &mut r, 3);
        let mut b = protocanon::encode(s, mi, &v);
        for _ in 0..rounds {
            b = mutate(&b, &mut r);
        }
        out.push((mi, b));
    }
    out
}

pub fn from_hex(h: &str) -> Vec<u8> {
    (0..h.len() / 2).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).expect("hex")).collect()
}

/// The 64-bit FNV-1a hash diff.py records values by.
pub fn fnv64(s: &str) -> String {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for &x in s.as_bytes() {
        h = (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01B3);
    }
    format!("{h:016x}")
}
