//! Hostile input: every truncation of every fixture, random mutations of box
//! sizes and table fields, lying counts, offsets that point back into the
//! index or at each other. Nothing may panic or hang, and the heap stays
//! within a fixed multiple of the input.
mod common;
use common::*;
use mp4kit::{Limits, Movie, MuxOptions, Muxer, Part, Payload, SampleMeta};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let now = LIVE.fetch_add(l.size(), Relaxed) + l.size();
            PEAK.fetch_max(now, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        LIVE.fetch_sub(l.size(), Relaxed);
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, l, n) };
        if !q.is_null() {
            if n > l.size() {
                let now = LIVE.fetch_add(n - l.size(), Relaxed) + n - l.size();
                PEAK.fetch_max(now, Relaxed);
            } else {
                LIVE.fetch_sub(l.size() - n, Relaxed);
            }
        }
        q
    }
}

#[global_allocator]
static A: Counting = Counting;
static ONE: Mutex<()> = Mutex::new(());

/// Peak heap of one full pass is at most this many bytes per input byte,
/// plus a fixed 1 MiB.
const HEAP_PER_BYTE: usize = 160;

/// Open, walk samples, build the timeline, remux into memory. Returns the
/// peak heap above the starting point.
fn exercise(d: &[u8]) -> usize {
    let base = LIVE.load(Relaxed);
    PEAK.store(base, Relaxed);
    if let Ok(m) = Movie::open(&d) {
        let mut mux = Muxer::new(MuxOptions { timescale: m.timescale.max(1), ..MuxOptions::default() });
        for (ti, t) in m.tracks().iter().enumerate() {
            let n = m.samples(ti).count();
            assert!(n <= t.sample_count as usize);
            let _ = m.packets(ti);
            let _ = m.info_json();
            if let Ok(id) = mux.add_track(t) {
                for s in m.samples(ti) {
                    let meta = SampleMeta { dts: s.dts, cts: s.cts, duration: s.duration, key: s.key };
                    if mux.push(id, meta, Payload::Ref { source: 0, offset: s.offset, len: s.size }).is_err() {
                        break;
                    }
                }
            }
        }
        if let Ok(parts) = mux.finish() {
            // splice only what lies inside the input, like an app would after checking
            let mut out = 0usize;
            for p in &parts {
                match p {
                    Part::Bytes(b) => out += b.len(),
                    Part::Ref { offset, len, .. } => {
                        if offset.checked_add(*len).is_some_and(|e| e <= d.len() as u64) {
                            out += *len as usize;
                        }
                    }
                    Part::Zeros(_) => {}
                }
            }
            std::hint::black_box(out);
        }
    }
    PEAK.load(Relaxed).saturating_sub(base)
}

fn check_heap(peak: usize, len: usize, what: &str) {
    let cap = HEAP_PER_BYTE * len + (1 << 20);
    assert!(peak <= cap, "{what}: peak heap {peak} > {cap} for a {len}-byte input");
}

#[test]
fn every_truncation() {
    let _g = ONE.lock().unwrap();
    let mut n = 0;
    let mut opened = 0;
    for f in fixtures() {
        for len in 0..=f.data.len() {
            let d = &f.data[..len];
            check_heap(exercise(d), len, &f.name);
            n += 1;
            if Movie::open(&d).is_ok() {
                opened += 1;
            }
        }
    }
    println!("robustness: {n} truncated files ({opened} still open), no panic, heap within {HEAP_PER_BYTE}x + 1 MiB");
}

/// Offsets of box headers (walking containers) in `d`.
fn headers(d: &[u8]) -> Vec<usize> {
    const C: &[&[u8; 4]] =
        &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"edts", b"dinf", b"mvex", b"moof", b"traf", b"udta"];
    let mut out = Vec::new();
    let mut stack = vec![(0usize, d.len())];
    while let Some((mut p, end)) = stack.pop() {
        while p + 8 <= end {
            let s = u32::from_be_bytes(d[p..p + 4].try_into().unwrap()) as usize;
            if s < 8 || p + s > end {
                break;
            }
            out.push(p);
            let t: &[u8; 4] = d[p + 4..p + 8].try_into().unwrap();
            if C.contains(&t) {
                stack.push((p + 8, p + s));
            }
            if t == b"stsd" {
                stack.push((p + 16, p + s));
            }
            p += s;
        }
    }
    out
}

const NASTY: [u32; 12] = [0, 1, 7, 8, 9, 0x7f, 0xffff, 0x7fff_ffff, 0x8000_0000, 0xffff_fffe, 0xffff_ffff, 0x10000];

fn mutate(rng: &mut Rng, d: &mut Vec<u8>, hdrs: &[usize]) {
    for _ in 0..1 + rng.below(6) {
        match rng.below(6) {
            0 => {
                let i = rng.below(d.len() as u64) as usize;
                d[i] = rng.step() as u8;
            }
            1 | 2 => {
                // a box size or a field right after a box header
                let h = hdrs[rng.below(hdrs.len() as u64) as usize];
                let at = h + 4 * rng.below(8) as usize;
                if at + 4 <= d.len() {
                    let v = if rng.below(2) == 0 { NASTY[rng.below(12) as usize] } else { rng.step() as u32 };
                    d[at..at + 4].copy_from_slice(&v.to_be_bytes());
                }
            }
            3 => {
                // a table entry deeper inside a box
                let h = hdrs[rng.below(hdrs.len() as u64) as usize];
                let at = h + 8 + 4 * rng.below(32) as usize;
                if at + 4 <= d.len() {
                    d[at..at + 4].copy_from_slice(&NASTY[rng.below(12) as usize].to_be_bytes());
                }
            }
            4 => {
                let n = rng.below(d.len() as u64) as usize;
                d.truncate(n.max(1));
            }
            _ => {
                // copy a span over another (duplicated boxes, crossed tables)
                let a = rng.below(d.len() as u64) as usize;
                let b = rng.below(d.len() as u64) as usize;
                let n = (rng.below(64) as usize).min(d.len() - a.max(b));
                let s = d[a..a + n].to_vec();
                d[b..b + n].copy_from_slice(&s);
            }
        }
        if d.is_empty() {
            d.push(0);
        }
    }
}

#[test]
fn mutated() {
    let _g = ONE.lock().unwrap();
    let rounds: u64 = std::env::var("MP4KIT_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(40_000);
    let seed: u64 = std::env::var("MP4KIT_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0x9e37_79b9_7f4a_7c15);
    let fx = fixtures();
    let hdrs: Vec<Vec<usize>> = fx.iter().map(|f| headers(&f.data)).collect();
    let mut rng = Rng(seed | 1);
    let mut opened = 0u64;
    let mut worst = 0f64;
    for _ in 0..rounds {
        let k = rng.below(fx.len() as u64) as usize;
        let mut d = fx[k].data.clone();
        mutate(&mut rng, &mut d, &hdrs[k]);
        let peak = exercise(&d);
        check_heap(peak, d.len(), &fx[k].name);
        worst = worst.max(peak as f64 / d.len() as f64);
        if Movie::open(&d).is_ok() {
            opened += 1;
        }
    }
    println!(
        "robustness: {rounds} mutated files (seed {seed}, {opened} opened), no panic, worst heap {worst:.1} bytes per input byte"
    );
}

/// Patch the first box of type `t` (searching containers) at payload offset `at`.
fn patch(d: &mut [u8], t: &[u8; 4], at: usize, v: &[u8]) -> bool {
    for h in headers(d) {
        if &d[h + 4..h + 8] == t {
            d[h + 8 + at..h + 8 + at + v.len()].copy_from_slice(v);
            return true;
        }
    }
    false
}

#[test]
fn lying_counts_and_circular_offsets() {
    let _g = ONE.lock().unwrap();
    let fx = fixtures();
    let prog = fx.iter().find(|f| f.name == "h264-bframes-aac.mp4").unwrap();
    let frag = fx.iter().find(|f| f.name == "frag.mp4").unwrap();
    let mut cases: Vec<(&str, Vec<u8>)> = Vec::new();
    let ff = 0xffff_ffffu32.to_be_bytes();
    let mut d = prog.data.clone();
    assert!(patch(&mut d, b"stsz", 4, &1u32.to_be_bytes()) && patch(&mut d, b"stsz", 8, &ff));
    cases.push(("stsz: constant size, 4 billion samples", d));
    let mut d = prog.data.clone();
    let near_cap = (d.len() as u32 - 200).to_be_bytes();
    assert!(patch(&mut d, b"stsz", 4, &1u32.to_be_bytes()) && patch(&mut d, b"stsz", 8, &near_cap));
    assert!(patch(&mut d, b"stsc", 12, &0x7fff_ffffu32.to_be_bytes()));
    cases.push(("stsz + stsc: as many samples as the file has bytes", d));
    let mut d = prog.data.clone();
    assert!(patch(&mut d, b"stsc", 12, &0x7fff_ffffu32.to_be_bytes()));
    cases.push(("stsc: 2 billion samples per chunk", d));
    let mut d = prog.data.clone();
    assert!(patch(&mut d, b"stts", 4, &ff) && patch(&mut d, b"ctts", 4, &ff));
    cases.push(("stts / ctts: counts past the box", d));
    let mut d = prog.data.clone();
    assert!(patch(&mut d, b"elst", 4, &ff));
    cases.push(("elst: 4 billion entries", d));
    let mut d = prog.data.clone();
    assert!(patch(&mut d, b"elst", 8, &ff) && patch(&mut d, b"elst", 12, &0x7fff_fff0u32.to_be_bytes()));
    cases.push(("elst: edit far past the media", d));
    let mut d = frag.data.clone();
    assert!(patch(&mut d, b"trun", 4, &ff));
    cases.push(("trun: 4 billion samples", d));
    let mut d = frag.data.clone();
    assert!(patch(&mut d, b"tfdt", 4, &[0x80, 0, 0, 0, 0, 0, 0, 0]));
    cases.push(("tfdt: decode time at i64::MIN", d));
    // every chunk offset pointing at the start of the file, then at the moov itself
    for (what, target) in [("stco: all chunks at offset 0", 0u32), ("stco: chunks inside the moov", 0)] {
        let mut d = prog.data.clone();
        let moov = headers(&d).into_iter().find(|&h| &d[h + 4..h + 8] == b"moov").unwrap() as u32;
        let target = if what.contains("moov") { moov } else { target };
        for h in headers(&d) {
            if &d[h + 4..h + 8] == b"stco" {
                let n = u32::from_be_bytes(d[h + 12..h + 16].try_into().unwrap()) as usize;
                for i in 0..n {
                    let at = h + 16 + 4 * i;
                    d[at..at + 4].copy_from_slice(&target.to_be_bytes());
                }
            }
        }
        cases.push((what, d));
    }
    // an edit list that plays the whole track 50 times over 100,000 one-byte samples
    {
        let mut v = mp4kit::TrackInfo::new(mp4kit::Kind::Video, *b"avc1", vec![1, 0x42, 0, 0x1e, 0xff, 0xe0, 0], 1000);
        v.width = 16;
        v.height = 16;
        v.edits = vec![mp4kit::Edit { duration: 100_000, media_time: 0, rate: 0x10000 }; 50];
        v.edit_timescale = 1000;
        let mut mux = Muxer::new(MuxOptions::default());
        let id = mux.add_track(&v).unwrap();
        for i in 0..100_000i64 {
            let meta = SampleMeta { dts: i, cts: i, duration: 1, key: i % 100 == 0 };
            mux.push(id, meta, Payload::Bytes(vec![i as u8])).unwrap();
        }
        let d = assemble(&mux.finish().unwrap(), &[]);
        let m = Movie::open(&d).unwrap();
        assert_eq!(m.packets(0).unwrap_err(), mp4kit::Error::Limit("edit list"));
        cases.push(("elst: 50 repeats of 100,000 samples", d));
    }
    for (what, d) in &cases {
        let t0 = std::time::Instant::now();
        let peak = exercise(d);
        check_heap(peak, d.len(), what);
        println!("  peak {:.1} bytes per input byte", peak as f64 / d.len() as f64);
        assert!(t0.elapsed().as_secs_f64() < 5.0, "{what}: too slow");
        let state = match Movie::open(d) {
            Ok(m) => format!("opened, {} samples", (0..m.tracks().len()).map(|i| m.samples(i).count()).sum::<usize>()),
            Err(e) => format!("rejected: {e}"),
        };
        println!("  {what}: {state}");
    }
    // the caps themselves
    let tight = Limits { max_samples: 10, ..Limits::default() };
    assert_eq!(Movie::open_with(&prog.data, tight).unwrap_err(), mp4kit::Error::Limit("samples"));
    let tight = Limits { max_moov: 100, ..Limits::default() };
    assert_eq!(Movie::open_with(&prog.data, tight).unwrap_err(), mp4kit::Error::Limit("moov size"));
    println!(
        "robustness: {} hand-made lies (counts, edits, offsets into the index) handled, caps enforced",
        cases.len()
    );
}
