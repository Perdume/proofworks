//! Exhaustive check of the PB12 tower family for CA(32;4,13,2): B = PB12 rows
//! (row complements chosen by S, 12th column = S) + 4 free rows; [B,0; ~B,1]
//! is a CA(32;4,13,2) iff B has strength 3 (the fold-over of the PB12 part
//! already gives strength 4 on 12 columns). Prints the first B found.
#![allow(clippy::needless_range_loop)]
fn main() {
    let qr = [1usize, 3, 4, 5, 9];
    let gen0: Vec<u16> = (0..11).map(|j| (j == 0 || qr.contains(&j)) as u16).collect();
    let mut pb: Vec<u16> = (0..11).map(|i| (0..11).fold(0u16, |m, j| m | (gen0[(j + 11 - i) % 11] << j))).collect();
    pb.push(0);
    let triples: Vec<[usize; 3]> = {
        let mut v = Vec::new();
        for a in 0..12 {
            for b in a + 1..12 {
                for c in b + 1..12 {
                    v.push([a, b, c]);
                }
            }
        }
        v
    };
    let pat = |row: u16, tr: &[usize; 3]| -> usize { ((row >> tr[0] & 1) | (row >> tr[1] & 1) << 1 | (row >> tr[2] & 1) << 2) as usize };
    let full: u16 = (1 << 12) - 1;
    let mut found = 0;
    for s in 0u32..(1 << 12) {
        let rows: Vec<u16> = pb.iter().enumerate().map(|(i, &r)| if s >> i & 1 == 1 { (!r & 0x7ff) | 1 << 11 } else { r }).collect();
        // missing[t] = 8-bit mask of uncovered patterns of triple t
        let mut missing: Vec<u8> = triples
            .iter()
            .map(|tr| {
                let mut m = 0xffu8;
                for &r in &rows {
                    m &= !(1u8 << pat(r, tr));
                }
                m
            })
            .collect();
        if missing.iter().any(|m| m.count_ones() > 4) {
            continue;
        }
        let mut chosen = Vec::new();
        if dfs(&mut missing, 4, &triples, &pat, &mut chosen, full) {
            found += 1;
            println!("S={s:012b} free rows {:?}", chosen.iter().map(|r| format!("{r:012b}")).collect::<Vec<_>>());
            let mut all = rows.clone();
            all.extend(&chosen);
            for r in &all {
                let s: String = (0..12).map(|c| if r >> c & 1 == 1 { '1' } else { '0' }).collect();
                println!("B {s}");
            }
            break;
        }
    }
    println!("found {found}");
}

fn dfs(missing: &mut Vec<u8>, left: usize, triples: &[[usize; 3]], pat: &dyn Fn(u16, &[usize; 3]) -> usize, chosen: &mut Vec<u16>, full: u16) -> bool {
    let (ti, m) = match missing.iter().enumerate().max_by_key(|(_, m)| m.count_ones()) {
        Some((i, m)) => (i, *m),
        None => return true,
    };
    if m == 0 {
        return true;
    }
    if left == 0 || m.count_ones() as usize > left {
        return false;
    }
    let p = m.trailing_zeros() as usize;
    let tr = triples[ti];
    // rows with pattern p on triple tr
    for row in 0..=full {
        if pat(row, &tr) != p {
            continue;
        }
        let saved = missing.clone();
        let mut ok = true;
        for (i, t) in triples.iter().enumerate() {
            missing[i] &= !(1u8 << pat(row, t));
            if missing[i].count_ones() as usize > left - 1 {
                ok = false;
            }
        }
        if ok {
            chosen.push(row);
            if dfs(missing, left - 1, triples, pat, chosen, full) {
                return true;
            }
            chosen.pop();
        }
        *missing = saved;
    }
    false
}
