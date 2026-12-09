//! Hostile input: every truncation of every fixture, seeded random mutations,
//! and hand-made traps (cycles in the page tree, in references, in `/Prev`,
//! in forms; lying lengths; huge counts; deep nesting; a deflate bomb in an
//! object stream). Nothing may panic or hang, and memory stays within a
//! small multiple of the input.
//!
//! PDFPAGES_FUZZ sets the number of mutated files (default 6,000),
//! PDFPAGES_SEED the seed.
use pdfpages::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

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

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| {
            let p = e.ok()?.path();
            if p.extension()? != "pdf" {
                return None;
            }
            Some((
                p.file_name()?.to_string_lossy().into_owned(),
                std::fs::read(&p).ok()?,
            ))
        })
        .collect();
    v.sort();
    v
}

/// Everything a caller may do with a file. Returns whether it opened.
fn exercise(b: &[u8]) -> bool {
    let _ = revisions(b);
    let _ = encryption(b);
    let Ok(d) = Doc::open(b) else { return false };
    let n = d.page_count();
    for i in 0..n.min(50) {
        let _ = d.page_info(i);
        let _ = d.page_dict(i);
        let _ = d.page_contents(i);
    }
    let ims = d.images();
    for im in ims.iter().take(8) {
        let _ = d.stream_decoded(im.obj);
    }
    for num in d.object_numbers().take(200).collect::<Vec<_>>() {
        if let Some(o) = d.get(num) {
            let _ = d.resolve(o);
        }
    }
    let picks: Vec<_> = (0..n.min(50)).map(|p| (0, p, 90)).collect();
    let docs = [d];
    if let Ok(out) = assemble(&docs, &picks) {
        let again = Doc::open(&out).expect("our own output must open");
        assert_eq!(again.page_count(), picks.len());
    }
    let reps: Vec<Replacement> = ims
        .iter()
        .take(2)
        .map(|i| (i.obj, Dict::new(), vec![1, 2, 3]))
        .collect();
    if let Ok(out) = docs[0].assemble_with_replacements(&reps) {
        Doc::open(&out).expect("our own output must open");
    }
    true
}

/// Runs `f` on `b`, measuring the heap peak above what was live before.
fn peak_of(b: &[u8], f: impl Fn(&[u8]) -> bool) -> (bool, usize) {
    let base = LIVE.load(Relaxed);
    PEAK.store(base, Relaxed);
    let ok = f(b);
    (ok, PEAK.load(Relaxed) - base)
}

#[test]
fn truncations_and_mutations() {
    let _g = LOCK.lock().unwrap();
    let fx = fixtures();
    let t0 = Instant::now();
    let mut cuts = 0;
    let mut opened = 0;
    let mut worst = 0f64;
    for (name, b) in &fx {
        let step = (b.len() / 300).max(1);
        let mut k = 0;
        while k < b.len() {
            let (ok, peak) = peak_of(&b[..k], exercise);
            opened += ok as usize;
            worst = worst.max(peak as f64 / (k + 4096) as f64);
            assert!(
                peak <= 24 * k + (2 << 20),
                "{name} cut at {k}: peak heap {peak}"
            );
            cuts += 1;
            k += step;
        }
    }
    let n: usize = std::env::var("PDFPAGES_FUZZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(6000);
    let seed: u64 = std::env::var("PDFPAGES_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0x5eed_f9df);
    let mut r = Rng(seed | 1);
    let mut mopened = 0;
    for it in 0..n {
        let (name, b) = &fx[r.below(fx.len())];
        let mut m = b.clone();
        for _ in 0..1 + r.below(8) {
            if m.is_empty() {
                break;
            }
            let at = r.below(m.len());
            match r.below(6) {
                0 => m[at] = r.next() as u8,
                1 => m[at] = b"0123456789 /<>[]()RdobjstreamendxrefPrev"[r.below(40)],
                2 => {
                    m.remove(at);
                }
                3 => m.insert(at, r.next() as u8),
                4 => {
                    // a digit run becomes a huge number
                    m.splice(at..at, b"99999999999".iter().copied());
                }
                _ => {
                    let len = r.below(64).min(m.len() - at);
                    let src = r.below(m.len() - len + 1);
                    let chunk: Vec<u8> = m[src..src + len].to_vec();
                    m.splice(at..at, chunk);
                }
            }
        }
        if let Ok(dir) = std::env::var("PDFPAGES_DUMP") {
            let _ = std::fs::write(format!("{dir}/mutation-{it}.pdf"), &m);
        }
        let (ok, peak) = peak_of(&m, exercise);
        mopened += ok as usize;
        assert!(
            peak <= 24 * m.len() + (2 << 20),
            "mutation {it} of {name} (seed {seed}): peak heap {peak}"
        );
    }
    println!(
        "robustness: {cuts} truncations ({opened} still open) and {n} mutations ({mopened} open) of {} fixtures, no panic, peak heap <= {:.1}x input + 4 KiB, {:.1} s",
        fx.len(),
        worst,
        t0.elapsed().as_secs_f64()
    );
}

/// A classic file from `(num, body)` objects with a correct table.
fn file(objs: &[(u32, &[u8])], trailer: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offs = Vec::new();
    for (n, body) in objs {
        offs.push((*n, out.len()));
        out.extend_from_slice(format!("{n} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let size = objs.iter().map(|o| o.0).max().unwrap_or(0) + 1;
    let x = out.len();
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for n in 1..size {
        match offs.iter().find(|o| o.0 == n) {
            Some(o) => out.extend_from_slice(format!("{:010} 00000 n \n", o.1).as_bytes()),
            None => out.extend_from_slice(b"0000000000 65535 f \n"),
        }
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} {trailer} >>\nstartxref\n{x}\n%%EOF\n").as_bytes(),
    );
    out
}

/// A raw DEFLATE stream that inflates to `n` zero bytes (fixed Huffman, one
/// literal then length-258 matches): about 1 byte in for 170 out.
fn bomb(n: usize) -> Vec<u8> {
    let mut bits: Vec<bool> = Vec::new();
    let put = |bits: &mut Vec<bool>, v: u32, k: u32, msb: bool| {
        for i in 0..k {
            let b = if msb {
                (v >> (k - 1 - i)) & 1
            } else {
                (v >> i) & 1
            };
            bits.push(b == 1);
        }
    };
    put(&mut bits, 1, 1, false); // last block
    put(&mut bits, 1, 2, false); // fixed Huffman
    put(&mut bits, 0x30, 8, true); // literal 0
    let mut out = 1;
    while out + 258 <= n {
        put(&mut bits, 0xC5, 8, true); // length 258: symbol 285
        put(&mut bits, 0, 5, true); // distance 1: code 0
        out += 258;
    }
    put(&mut bits, 0, 7, true); // end of block
    let mut v = vec![0x78, 0x9c];
    for ch in bits.chunks(8) {
        v.push(
            ch.iter()
                .enumerate()
                .fold(0u8, |a, (i, &b)| a | (b as u8) << i),
        );
    }
    v
}

#[test]
fn traps() {
    let _g = LOCK.lock().unwrap();
    let page = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R >>";
    let content = b"<< /Length 9 >>\nstream\n0 0 m S Q\nendstream";
    let deep = format!("{}1{}", "[".repeat(100_000), "]".repeat(100_000));
    let long_chain: Vec<(u32, Vec<u8>)> = (10..2000)
        .map(|n| (n, format!("{} 0 R", n + 1).into_bytes()))
        .collect();
    let mut chain_objs: Vec<(u32, &[u8])> = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
        (
            2,
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 /Rotate 10 0 R >>",
        ),
        (3, page),
        (4, content),
    ];
    chain_objs.extend(long_chain.iter().map(|(n, b)| (*n, b.as_slice())));
    let cases: Vec<(&str, Vec<u8>)> = vec![
        (
            "page tree cycle",
            file(
                &[
                    (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
                    (2, b"<< /Type /Pages /Kids [3 0 R 2 0 R 5 0 R] /Count 3 >>"),
                    (3, page),
                    (4, content),
                    (5, b"<< /Type /Pages /Kids [2 0 R 5 0 R 3 0 R] /Count 999999999 >>"),
                ],
                "/Root 1 0 R",
            ),
        ),
        (
            "reference loop",
            file(
                &[
                    (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
                    (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox 5 0 R /Resources 6 0 R >>"),
                    (3, b"<< /Type /Page /Parent 2 0 R /Contents [4 0 R 4 0 R 7 0 R] /Annots 5 0 R >>"),
                    (4, content),
                    (5, b"6 0 R"),
                    (6, b"5 0 R"),
                    (7, b"7 0 R"),
                ],
                "/Root 1 0 R",
            ),
        ),
        ("long reference chain", file(&chain_objs, "/Root 1 0 R")),
        (
            "self-referencing length",
            file(
                &[
                    (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
                    (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
                    (3, page),
                    (4, b"<< /Length 4 0 R /Filter [/FlateDecode /LZWDecode /ASCII85Decode] >>\nstream\nxx\nendstream"),
                ],
                "/Root 1 0 R",
            ),
        ),
        (
            "lying length",
            file(
                &[
                    (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
                    (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
                    (3, page),
                    (4, b"<< /Length 999999999999 >>\nstream\nBT ET\nendstream"),
                ],
                "/Root 1 0 R",
            ),
        ),
        (
            "deep nesting",
            file(
                &[
                    (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
                    (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
                    (3, page),
                    (4, content),
                    (5, deep.as_bytes()),
                ],
                "/Root 1 0 R /Info 5 0 R",
            ),
        ),
        (
            "forms drawing each other",
            file(
                &[
                    (1, b"<< /Type /Catalog /Pages 2 0 R >>"),
                    (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
                    (3, b"<< /Type /Page /Parent 2 0 R /Resources << /XObject << /A 5 0 R /B 6 0 R >> >> /Contents 4 0 R >>"),
                    (4, b"<< /Length 23 >>\nstream\n/A Do /B Do /A Do /B Do\nendstream"),
                    (5, b"<< /Type /XObject /Subtype /Form /Resources << /XObject << /A 5 0 R /B 6 0 R >> >> /Length 59 >>\nstream\n/A Do /B Do /A Do /B Do /A Do /B Do /A Do /B Do /A Do /B Do\nendstream"),
                    (6, b"<< /Type /XObject /Subtype /Form /Resources << /XObject << /A 5 0 R /B 6 0 R >> >> /Length 59 >>\nstream\n/B Do /A Do /B Do /A Do /B Do /A Do /B Do /A Do /B Do /A Do\nendstream"),
                ],
                "/Root 1 0 R",
            ),
        ),
        (
            "huge xref counts",
            b"%PDF-1.4\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\nxref\n0 999999999\n0000000000 65535 f \ntrailer << /Size 999999999 /Root 1 0 R /Prev 0 >>\nstartxref\n58\n%%EOF\n".to_vec(),
        ),
        (
            "xref stream with huge widths and index",
            b"%PDF-1.5\n1 0 obj << /Type /XRef /W [8 8 8] /Index [0 4294967295 7 99999999999] /Size 99999999999 /Length 3 >>\nstream\nabc\nendstream\nendobj\nstartxref\n9\n%%EOF\n".to_vec(),
        ),
        (
            "prev loop",
            b"%PDF-1.4\nxref\n0 1\n0000000000 65535 f \ntrailer << /Size 1 /Prev 9 >>\nstartxref\n9\n%%EOF\n".to_vec(),
        ),
        (
            "named destination tree cycle",
            file(
                &[
                    (1, b"<< /Type /Catalog /Pages 2 0 R /Names << /Dests 5 0 R >> >>"),
                    (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
                    (3, b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Annots [<< /Subtype /Link /Dest (x) >> << /Subtype /Link /A << /S /GoTo /D (y) >> >>] >>"),
                    (4, content),
                    (5, b"<< /Kids [5 0 R 6 0 R] >>"),
                    (6, b"<< /Kids [5 0 R] /Names [(x) 6 0 R (y) [3 0 R /Fit]] >>"),
                ],
                "/Root 1 0 R",
            ),
        ),
    ];
    let mut n = 0;
    for (what, b) in &cases {
        let t = Instant::now();
        let (_, peak) = peak_of(b, exercise);
        assert!(t.elapsed().as_secs_f64() < 5.0, "{what}: too slow");
        assert!(peak < 64 << 20, "{what}: peak heap {peak}");
        n += 1;
    }
    // the cycles above still give their real pages
    let d = Doc::open(&cases[0].1).unwrap();
    assert_eq!(d.page_count(), 1);
    // an object stream that inflates past the limit is refused, not allocated
    let z = bomb(300 << 20);
    let mut b = b"%PDF-1.5\n".to_vec();
    let at = b.len();
    b.extend_from_slice(
        format!(
            "5 0 obj << /Type /ObjStm /N 2 /First 8 /Filter /FlateDecode /Length {} >>\nstream\n",
            z.len()
        )
        .as_bytes(),
    );
    b.extend_from_slice(&z);
    b.extend_from_slice(b"\nendstream\nendobj\n");
    let x = b.len();
    b.extend_from_slice(format!("xref\n0 6\n0000000000 65535 f \n0000000000 65535 f \n0000000000 65535 f \n0000000000 65535 f \n0000000000 65535 f \n{at:010} 00000 n \ntrailer << /Size 6 /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n").as_bytes());
    let t = Instant::now();
    let (ok, peak) = peak_of(&b, |b| Doc::open(b).is_ok());
    assert!(!ok);
    assert!(peak < 200 << 20, "bomb: peak heap {peak}");
    println!(
        "traps: {n} hand-made traps (page-tree, reference, /Prev, form and name-tree cycles, lying lengths, huge counts, 100,000-deep nesting) without a panic; a 300 MiB deflate bomb refused at the 64 MiB object-stream limit ({} MiB peak, {:.2} s)",
        peak >> 20,
        t.elapsed().as_secs_f64()
    );
}
