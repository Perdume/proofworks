//! Hostile input: truncated files, lying length fields, loops in EXIF, huge
//! counts. Nothing may panic, memory stays within a small multiple of the
//! input, and whenever strip succeeds its output keeps the image bytes, has no
//! location left and is a fixed point.
mod common;
use common::*;
use jpegmeta::{Kind, StripOptions, inspect, pixel_bytes, set_dpi, strip};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Counts live bytes and the peak since the last reset (tests in this file run one at a time
/// through a lock so the numbers belong to one call).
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
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// xorshift64*: fixed seed, so a failure names its iteration.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn mutate(r: &mut Rng, d: &mut Vec<u8>) {
    for _ in 0..1 + r.below(3) {
        let n = d.len();
        if n == 0 {
            return;
        }
        match r.below(8) {
            0 => {
                let i = r.below(n);
                d[i] ^= 1 << r.below(8);
            }
            1 => {
                let i = r.below(n);
                d[i] = r.next() as u8;
            }
            2 => d.truncate(r.below(n)),
            // a length field that lies: overwrite 2 or 4 bytes right after a marker / chunk start
            3 | 4 => {
                let starts: Vec<usize> =
                    (0..n.saturating_sub(4)).filter(|&i| d[i] == 0xFF && d[i + 1] != 0 && d[i + 1] != 0xFF).collect();
                let i = if starts.is_empty() { r.below(n) } else { starts[r.below(starts.len())] + 2 };
                let v = match r.below(4) {
                    0 => 0,
                    1 => 1,
                    2 => 0xFFFF,
                    _ => r.next() as u16,
                };
                if i + 2 <= n {
                    d[i..i + 2].copy_from_slice(&v.to_be_bytes());
                }
                if r.below(2) == 0 && i + 4 <= n {
                    d[i..i + 4].copy_from_slice(&(r.next() as u32).to_be_bytes());
                }
            }
            5 => {
                let i = r.below(n);
                let k = 1 + r.below(16);
                let ins: Vec<u8> = (0..k).map(|_| [0xFF, 0x00, 0xD8, 0xD9, 0xE1, r.next() as u8][r.below(6)]).collect();
                d.splice(i..i, ins);
            }
            6 => {
                let a = r.below(n);
                let b = (a + r.below(64)).min(n);
                let piece = d[a..b].to_vec();
                let at = r.below(d.len());
                d.splice(at..at, piece);
            }
            _ => {
                let a = r.below(n);
                let b = (a + 1 + r.below(32)).min(n);
                d.drain(a..b);
            }
        }
    }
}

fn check(d: &[u8], ctx: &str) -> (bool, bool) {
    if let Ok(p) = jpegmeta::inspect_prefix(d) {
        let _ = p.to_json();
        if p.format.editable() {
            assert_eq!(
                p.segments.iter().map(|s| s.len).sum::<usize>(),
                d.len(),
                "{ctx}: prefix segments tile ({:?}, {:?})",
                p.format,
                p.segments.iter().map(|s| (s.id.name(), s.offset, s.len)).collect::<Vec<_>>()
            );
        }
    }
    let Ok(info) = inspect(d) else { return (false, false) };
    let _ = info.to_json();
    if let Some(r) = jpegmeta::thumbnail(d) {
        assert!(
            r.start < r.end && r.end <= d.len() && d[r.start..r.start + 2] == [0xFF, 0xD8],
            "{ctx}: thumbnail range {r:?}"
        );
        assert!(info.has_thumbnail, "{ctx}: a thumbnail range without has_thumbnail");
    }
    if info.format.editable() {
        assert_eq!(info.segments.iter().map(|s| s.len).sum::<usize>(), d.len(), "{ctx}: segments tile");
    }
    let mut stripped = false;
    if let Ok(out) = strip(d, &StripOptions::default()) {
        stripped = true;
        assert!(out.len() <= d.len(), "{ctx}: output grew");
        let after = inspect(&out).unwrap_or_else(|e| panic!("{ctx}: own output unreadable: {e}"));
        assert!(!after.has_gps, "{ctx}: location left");
        for k in [Kind::Exif, Kind::Xmp, Kind::Iptc, Kind::Comment, Kind::Trailer] {
            assert!(!after.has(k), "{ctx}: {k:?} left");
        }
        assert_eq!(pixel_bytes(&out).unwrap(), pixel_bytes(d).unwrap(), "{ctx}: image bytes changed");
        assert_eq!(strip(&out, &StripOptions::default()).unwrap(), out, "{ctx}: not a fixed point");
    }
    for o in [
        StripOptions::location_only(),
        StripOptions { exif: jpegmeta::ExifMode::OrientationOnly, ..StripOptions::default() },
    ] {
        if let Ok(out) = strip(d, &o) {
            assert!(out.len() <= d.len() + 64, "{ctx}");
            let after = inspect(&out).unwrap_or_else(|e| panic!("{ctx}: own output unreadable: {e}"));
            assert!(!after.has_gps, "{ctx}: {o:?} left location");
            assert_eq!(pixel_bytes(&out).unwrap(), pixel_bytes(d).unwrap(), "{ctx}");
        }
    }
    let mut dpi = false;
    if let Ok(out) = set_dpi(d, 300) {
        dpi = true;
        assert!(out.len() <= d.len() + 21, "{ctx}");
        let i = inspect(&out).unwrap_or_else(|e| panic!("{ctx}: dpi output unreadable: {e}"));
        let x = i.dpi.unwrap_or_else(|| panic!("{ctx}: dpi not readable after set_dpi"));
        assert!((x.x - 300.0).abs() < 0.001 && (x.y - 300.0).abs() < 0.001, "{ctx}: {x:?}");
        assert_eq!(pixel_bytes(&out).unwrap(), pixel_bytes(d).unwrap(), "{ctx}");
    }
    (stripped, dpi)
}

#[test]
fn mutated_fixtures() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let iters: usize = std::env::var("JPEGMETA_FUZZ").ok().and_then(|s| s.parse().ok()).unwrap_or(120_000);
    // every fixture, HEIC and AVIF included (their box walk is fuzzed through inspect)
    let fx: Vec<Vec<u8>> = facts().into_iter().map(|f| f.data).collect();
    let seed: u64 = std::env::var("JPEGMETA_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0x9E37_79B9_7F4A_7C15);
    let mut r = Rng(seed | 1);
    let (mut ok, mut stripped, mut dpi) = (0, 0, 0);
    for it in 0..iters {
        let mut d = fx[it % fx.len()].clone();
        mutate(&mut r, &mut d);
        let (s, p) = check(&d, &format!("iteration {it}"));
        ok += inspect(&d).is_ok() as usize;
        stripped += s as usize;
        dpi += p as usize;
    }
    println!(
        "robustness: seed {seed}, {iters} mutated files (bit flips, truncation, lying lengths, inserted markers) without a panic; {ok} still readable, {stripped} stripped and {dpi} given DPI with image bytes kept and no location left"
    );
}

#[test]
fn every_truncation() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut n = 0;
    for f in editable() {
        for cut in 0..f.data.len() {
            check(&f.data[..cut], &format!("{} cut at {cut}", f.name));
            n += 1;
        }
    }
    println!("robustness: {n} truncated prefixes of every fixture without a panic");
}

fn exif_jpeg(tiff: &[u8]) -> Vec<u8> {
    let base = jpegmeta::testdata::tiny_jpeg_with_gps();
    let i = inspect(&base).unwrap();
    let e = i.segments.iter().find(|s| s.kind == Kind::Exif).unwrap();
    let mut v = base[..e.offset].to_vec();
    v.extend_from_slice(&[0xFF, 0xE1]);
    v.extend_from_slice(&((tiff.len() + 8) as u16).to_be_bytes());
    v.extend_from_slice(b"Exif\0\0");
    v.extend_from_slice(tiff);
    v.extend_from_slice(&base[e.offset + e.len..]);
    v
}

#[test]
fn hostile_shapes() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // IFD0 whose next pointer is itself; GPS pointer to IFD0; IFD with 65535 entries claimed
    let mut t = b"II*\0\x08\0\0\0".to_vec();
    t.extend_from_slice(&2u16.to_le_bytes());
    t.extend_from_slice(&[0x25, 0x88, 4, 0, 1, 0, 0, 0, 8, 0, 0, 0]); // GPS -> 8 (IFD0 itself)
    t.extend_from_slice(&[0x69, 0x87, 4, 0, 1, 0, 0, 0, 8, 0, 0, 0]); // EXIF -> 8
    t.extend_from_slice(&8u32.to_le_bytes()); // next -> 8
    let d = exif_jpeg(&t);
    check(&d, "EXIF loops");
    let out = strip(&d, &StripOptions::location_only()).unwrap();
    assert!(!inspect(&out).unwrap().has_gps);
    let mut t = b"MM\0*\0\0\0\x08\xFF\xFF".to_vec();
    t.extend_from_slice(&[0u8; 40]);
    check(&exif_jpeg(&t), "IFD count 65535");
    // GPS entry with a count that overflows the size
    let mut t = b"II*\0\x08\0\0\0".to_vec();
    t.extend_from_slice(&1u16.to_le_bytes());
    t.extend_from_slice(&[0x25, 0x88, 4, 0, 1, 0, 0, 0, 26, 0, 0, 0]);
    t.extend_from_slice(&0u32.to_le_bytes());
    t.extend_from_slice(&1u16.to_le_bytes());
    t.extend_from_slice(&[2, 0, 5, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]);
    t.extend_from_slice(&0u32.to_le_bytes());
    check(&exif_jpeg(&t), "GPS count overflow");

    // a trailer full of fake SOI markers, and a 1 MB file of empty comments (segment cap)
    let mut d = jpegmeta::testdata::tiny_jpeg_with_gps();
    for _ in 0..100_000 {
        d.extend_from_slice(b"\xFF\xD8\xFF\xD8");
    }
    let t0 = std::time::Instant::now();
    check(&d, "fake SOIs after EOI");
    assert!(t0.elapsed().as_secs() < 5);
    let base = jpegmeta::testdata::tiny_jpeg_with_gps();
    let mut d = base[..2].to_vec();
    for _ in 0..(1 << 18) {
        d.extend_from_slice(&[0xFF, 0xFE, 0x00, 0x02]);
    }
    d.extend_from_slice(&base[2..]);
    assert_eq!(inspect(&d).unwrap_err(), jpegmeta::Error::TooManySegments);

    // PNG chunk length 0x7FFFFFFF, WebP RIFF size beyond the file, chunk size beyond RIFF
    let png = [&b"\x89PNG\r\n\x1a\n"[..], b"\x7F\xFF\xFF\xFFIHDR"].concat();
    assert!(inspect(&png).is_err());
    let webp = [&b"RIFF\xFF\xFF\xFF\x7FWEBPVP8X\x0A\0\0\0"[..], &[0u8; 10]].concat();
    check(&webp, "RIFF size beyond file");
    let webp = [&b"RIFF\x20\0\0\0WEBPEXIF\xF0\xFF\xFF\xFF"[..], &[0u8; 16]].concat();
    assert!(inspect(&webp).is_err());
    println!(
        "robustness: EXIF loops, 65535-entry IFDs, overflowing counts, 400 KB of fake SOIs, 262,144 segments, lying PNG/WebP sizes handled"
    );
}

#[test]
fn memory_stays_bounded() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut worst = 0f64;
    for f in editable() {
        for big in [false, true] {
            // the fixture, and the fixture with 4 MB of trailer
            let mut d = f.data.clone();
            if big {
                d.extend(std::iter::repeat_n(0x5Au8, 4 << 20));
            }
            let base = LIVE.load(Relaxed);
            PEAK.store(base, Relaxed);
            let i = inspect(&d);
            let _ = strip(&d, &StripOptions::default());
            let _ = strip(&d, &StripOptions::location_only());
            let _ = set_dpi(&d, 300);
            drop(i);
            let peak = PEAK.load(Relaxed) - base;
            if big {
                worst = worst.max(peak as f64 / d.len() as f64);
            }
            assert!(
                peak <= 2 * d.len() + (1 << 20),
                "{} (+{big}): peak {peak} bytes for {} input bytes",
                f.name,
                d.len()
            );
        }
    }
    println!("robustness: peak heap at most 2x input + 1 MiB (4 MB inputs: worst {worst:.2}x the input)");
}
