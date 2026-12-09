#![allow(dead_code)]
//! Shared test helpers: a seeded generator of table pairs with the situations that break
//! naive comparisons (duplicate and blank keys, reordered, renamed, added and dropped
//! columns, moved rows, values equal only after normalization).

use tablediff::{Normalize, Table};

/// SplitMix64.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
    pub fn chance(&mut self, p: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }
    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}

pub fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

pub fn table(header: &[&str], rows: &[&[&str]]) -> Table {
    Table::new(s(header), rows.iter().map(|r| s(r)).collect())
}

pub const HEADERS: &[&str] =
    &["사번", "이름", "부서", "연락처", "금액(원)", "비고", "수량", "단가", "날짜", "코드", "Name", "e-mail", ""];
pub const VALUES: &[&str] = &[
    "",
    " ",
    "a",
    "A",
    " a",
    "a ",
    "a  b",
    "a b",
    "1,000",
    "1000",
    "1000.0",
    "+1000",
    "-0",
    "0",
    "007",
    "7",
    "1.50",
    "1.5",
    "가",
    "나",
    "Ａｂ",
    "ab",
    "x\ty",
    "\u{3000}",
    "다,라",
    "\"q\"",
    "줄\n바꿈",
    "12,34",
    "\\",
    "Ä",
    "ä",
    "v1",
    "v2",
    "v3",
];

fn variant(rng: &mut Rng, v: &str) -> String {
    match rng.below(6) {
        0 => format!(" {v}  "),
        1 => v.to_uppercase(),
        2 => v
            .chars()
            .map(|c| if ('!'..='~').contains(&c) { char::from_u32(c as u32 + 0xFEE0).unwrap() } else { c })
            .collect(),
        3 => format!("{v}*"),
        4 => rng.pick(VALUES).to_string(),
        _ => format!("{v} "),
    }
}

pub struct Pair {
    pub a: Table,
    pub b: Table,
    pub key: Vec<usize>,
    pub norm: Normalize,
}

/// A random old table and a new version of it. `big` allows up to a few hundred rows.
pub fn pair(rng: &mut Rng, big: bool) -> Pair {
    let w = 1 + rng.below(6);
    let n = *rng.pick(if big { &[0, 50, 120, 300][..] } else { &[0, 1, 2, 3, 5, 8, 13, 21, 40][..] });
    let mut pool: Vec<&str> = HEADERS.to_vec();
    rng.shuffle(&mut pool);
    let mut ha: Vec<String> = pool[..w].iter().map(|x| x.to_string()).collect();
    if w > 2 && rng.chance(0.1) {
        ha[w - 1] = ha[0].clone();
    }
    let mut key = vec![rng.below(w)];
    if w > 1 && rng.chance(0.25) {
        let k2 = (key[0] + 1 + rng.below(w - 1)) % w;
        key.push(k2);
        key.sort();
    }
    let span = 1 + (n as f64 * *rng.pick(&[0.5, 1.0, 1.5, 3.0])) as usize;
    let kval = |rng: &mut Rng| -> String {
        if rng.chance(0.05) {
            return rng.pick(&["", " ", "\u{3000}"]).to_string();
        }
        let v = format!("K{}", rng.below(span));
        if rng.chance(0.1) { variant(rng, &v) } else { v }
    };
    let row = |rng: &mut Rng| -> Vec<String> {
        (0..w).map(|c| if key.contains(&c) { kval(rng) } else { rng.pick(VALUES).to_string() }).collect()
    };
    let ra: Vec<Vec<String>> = (0..n).map(|_| row(rng)).collect();
    let (p_del, p_chg) = (*rng.pick(&[0.0, 0.05, 0.2]), *rng.pick(&[0.0, 0.05, 0.2, 0.5]));
    let mut rb: Vec<Vec<String>> = Vec::new();
    for r in &ra {
        if rng.chance(p_del) {
            continue;
        }
        let mut r = r.clone();
        for c in r.iter_mut() {
            if rng.chance(p_chg) {
                *c = variant(rng, c);
            }
        }
        rb.push(r);
    }
    for _ in 0..*rng.pick(&[0, 0, 1, 3, n / 3 + 1]) {
        let at = rng.below(rb.len() + 1);
        let r = row(rng);
        rb.insert(at, r);
    }
    for _ in 0..*rng.pick(&[0, 0, 1, 3]) {
        if rb.len() > 1 {
            let (i, j) = (rng.below(rb.len()), rng.below(rb.len()));
            rb.swap(i, j);
        }
    }
    // Columns of b.
    let mut cols: Vec<usize> = (0..w).collect();
    if rng.chance(0.2) {
        let droppable: Vec<usize> =
            (0..w).filter(|c| !key.contains(c) && ha.iter().filter(|h| **h == ha[*c]).count() == 1).collect();
        if !droppable.is_empty() {
            let d = *rng.pick(&droppable);
            cols.retain(|&c| c != d);
        }
    }
    let mut hb: Vec<String> = cols.iter().map(|&c| ha[c].clone()).collect();
    let mut rb: Vec<Vec<String>> = rb.iter().map(|r| cols.iter().map(|&c| r[c].clone()).collect()).collect();
    if rng.chance(0.2) {
        let i = rng.below(hb.len());
        if !hb[i].is_empty() && ha.iter().filter(|h| **h == hb[i]).count() == 1 {
            hb[i] = match rng.below(3) {
                0 => format!("{} ", hb[i]),
                1 => hb[i].to_uppercase(),
                _ => format!(" {}", hb[i]),
            };
        }
    }
    if rng.chance(0.2) {
        let extra: Vec<&str> =
            HEADERS.iter().copied().filter(|h| !h.is_empty() && !hb.iter().chain(&ha).any(|x| x == h)).collect();
        if let Some(name) = extra.first() {
            let at = rng.below(hb.len() + 1);
            hb.insert(at, name.to_string());
            for r in rb.iter_mut() {
                r.insert(at, rng.pick(VALUES).to_string());
            }
        }
    }
    if rng.chance(0.5) {
        let mut perm: Vec<usize> = (0..hb.len()).collect();
        rng.shuffle(&mut perm);
        hb = perm.iter().map(|&i| hb[i].clone()).collect();
        rb = rb.iter().map(|r| perm.iter().map(|&i| r[i].clone()).collect()).collect();
    }
    let norm = Normalize {
        spaces: rng.chance(0.4),
        ignore_case: rng.chance(0.4),
        numbers: rng.chance(0.4),
        width: rng.chance(0.4),
    };
    Pair { a: Table::new(ha, ra), b: Table::new(hb, rb), key, norm }
}
