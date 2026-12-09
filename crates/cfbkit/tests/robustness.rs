//! Robustness: mutated and random files never panic, never read past what the
//! file holds, and what still opens can be listed, read and written again.
//! CFBKIT_FUZZ sets the number of mutated files (default 20,000).

mod common;
use cfbkit::{Cfb, Kind, write};
use common::*;
use std::time::Instant;

fn seeds() -> Vec<Vec<u8>> {
    let mut r = Rng(11);
    let mut out = vec![
        write(&[("A", r.bytes(5000)), ("b", r.bytes(100)), ("S/T", r.bytes(30)), ("S/U/V", r.bytes(9000))]).unwrap(),
        write(&(0..40).map(|i| (format!("s{i}"), r.bytes(i * 61))).collect::<Vec<_>>()).unwrap(),
        write(&[("Only", r.bytes(64))]).unwrap(),
    ];
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut names: Vec<_> = std::fs::read_dir(&data).unwrap().flatten().map(|e| e.path()).collect();
    names.sort();
    for p in names {
        if p.extension().is_some_and(|x| x != "tsv" && x != "md") {
            out.push(std::fs::read(p).unwrap());
        }
    }
    out
}

/// Everything a caller may do with a file; panics only on a broken promise.
fn exercise(f: &[u8]) -> bool {
    let Ok(cfb) = Cfb::open(f) else { return false };
    let mut total = 0u64;
    for (i, e) in cfb.entries().iter().enumerate() {
        let p = cfb.path(i);
        assert_eq!(cfb.find(&p).map(|j| cfb.path(j)), Some(p.clone()));
        if e.kind() == Kind::Stream {
            if let Ok(d) = cfb.read_entry(i) {
                assert_eq!(d.len() as u64, e.size());
                total += d.len() as u64;
            } else {
                assert!(e.damage().is_some());
            }
        }
    }
    // Every byte read comes from the file (a mini sector is used once, a sector once).
    assert!(total <= f.len() as u64 * 2, "read {total} bytes from a {}-byte file", f.len());
    let _ = cfb.streams().count();
    if let Ok(again) = cfbkit::rewrite(f) {
        let a = Cfb::open(&again).expect("rewritten file opens");
        assert_eq!(listing(&a), listing(&cfb), "rewrite keeps the map");
    }
    true
}

#[test]
fn mutations() {
    let n: usize = std::env::var("CFBKIT_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
    let seeds = seeds();
    let mut r = Rng(0x5eed);
    let t = Instant::now();
    let mut opened = 0;
    for k in 0..n {
        let mut f = seeds[k % seeds.len()].clone();
        let len = f.len();
        match r.below(6) {
            0 => {
                for _ in 0..1 + r.below(8) {
                    let i = r.below(len as u64) as usize;
                    f[i] ^= 1 << r.below(8);
                }
            }
            1 => {
                // A random 32-bit value in the header, a directory entry or a FAT entry.
                let region = [512usize, len.min(8192), len][r.below(3) as usize];
                let i = (r.below((region - 4) as u64) as usize) & !3;
                let (a, b) = (r.next() as u32, r.below(64) as u32);
                let v = [0u32, 1, 0xFFFF_FFFE, 0xFFFF_FFFF, 0xFFFF_FFFA, 0x7FFF_FFFF, a, b];
                set32(&mut f, i, v[r.below(8) as usize]);
            }
            2 => f.truncate(r.below(len as u64) as usize),
            3 => {
                let i = r.below(len as u64) as usize;
                let n = (r.below(600) as usize).min(len - i);
                let junk = r.bytes(n);
                f[i..i + n].copy_from_slice(&junk);
            }
            4 => {
                let k = r.below(3000) as usize;
                let extra = r.bytes(k);
                f.extend_from_slice(&extra);
            }
            _ => {
                // Size, start and sibling fields of directory entries.
                let m = Map::of(&seeds[k % seeds.len()]);
                let id = r.below((m.dir_secs.len() * m.ssz / 128) as u64) as usize;
                let o = m.dir_entry(id) + [64, 66, 68, 72, 76, 116, 120, 124][r.below(8) as usize];
                let (a, b) = (r.below(100) as u32, r.next() as u32);
                let v = [0u32, 1, 2, 0xFFFF_FFFF, 0xFFFF_FFFE, a, b][r.below(7) as usize];
                if o + 4 <= f.len() {
                    set32(&mut f, o, v);
                }
            }
        }
        opened += exercise(&f) as usize;
    }
    // Random files with a valid signature and header shape.
    for _ in 0..n / 4 {
        let k = 512 + r.below(6000) as usize;
        let mut f = r.bytes(k);
        f[..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
        f[30] = 9;
        f[31] = 0;
        f[32] = 6;
        f[33] = 0;
        set32(&mut f, 44, r.below(3) as u32);
        set32(&mut f, 76, r.below(10) as u32);
        set32(&mut f, 48, r.below(10) as u32);
        exercise(&f);
    }
    println!(
        "robustness: {n} mutated files ({opened} still open) and {} random headers without a panic in {:.1} s",
        n / 4,
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn linear_time() {
    // A flat storage of 30,000 streams and a degenerate sibling list (a chain).
    let mut r = Rng(12);
    let streams: Vec<(String, Vec<u8>)> = (0..30_000).map(|i| (format!("s{i}"), r.bytes(i % 70))).collect();
    let f = write(&streams).unwrap();
    let t = Instant::now();
    let cfb = Cfb::open(&f).unwrap();
    for (p, _) in cfb.streams() {
        cfb.read(&p).unwrap();
    }
    let flat = t.elapsed().as_secs_f64();
    assert!(flat < 5.0, "30,000 streams took {flat:.2} s");
    // Turn the balanced tree into one long right-leaning chain.
    let mut g = f.clone();
    let m = Map::of(&g);
    let ids: Vec<usize> = {
        let mut v: Vec<(String, usize)> = (1..=30_000)
            .map(|id| {
                let o = m.dir_entry(id);
                let n = (u16at(&g, o + 64) as usize / 2) - 1;
                (String::from_utf16(&(0..n).map(|k| u16at(&g, o + 2 * k)).collect::<Vec<_>>()).unwrap(), id)
            })
            .collect();
        v.sort_by(|a, b| cfbkit::compare_names(&a.0, &b.0));
        v.into_iter().map(|x| x.1).collect()
    };
    set32(&mut g, m.dir_entry(0) + 76, ids[0] as u32);
    for (k, &id) in ids.iter().enumerate() {
        set32(&mut g, m.dir_entry(id) + 68, u32::MAX);
        set32(&mut g, m.dir_entry(id) + 72, ids.get(k + 1).map_or(u32::MAX, |&x| x as u32));
    }
    let t = Instant::now();
    let cfb = Cfb::open(&g).unwrap();
    assert_eq!(cfb.streams().count(), 30_000);
    let chain = t.elapsed().as_secs_f64();
    assert!(chain < 5.0, "a 30,000-long sibling chain took {chain:.2} s");
    println!("linear time: 30,000 streams opened and read in {flat:.2} s; a 30,000-long sibling chain in {chain:.2} s");
}
