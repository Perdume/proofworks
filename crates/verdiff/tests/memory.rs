//! Memory of the PEP 440 entry points on one long number, measured by a counting
//! allocator (alone in this test binary, so no other test's allocations are counted).
//!
//! `pep440::parse` and `pep440::accepts` follow `packaging`'s regular expression, which
//! has one alternative for every length of a run of digits. Kept in vectors, those
//! alternatives took up to 97 bytes per byte of input (100 MB for a version of 1 MiB),
//! and the time per byte then depended on whether the allocator could reuse that
//! memory or had to map it fresh: the linear-time test in tests/robustness.rs failed
//! on twice the input at sizes that differed from one machine to the next. The
//! alternatives are made one at a time now, and what is left is the input copied once
//! and the numbers it returns.
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use verdiff::{hazards, pep440};

struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let n = NOW.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(n, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        if new > l.size() {
            let n = NOW.fetch_add(new - l.size(), Relaxed) + new - l.size();
            PEAK.fetch_max(n, Relaxed);
        } else {
            NOW.fetch_sub(l.size() - new, Relaxed);
        }
        unsafe { System.realloc(p, l, new) }
    }
}

#[global_allocator]
static A: Counting = Counting;

/// Bytes allocated at the peak of `f`, above what was allocated before it.
fn peak(f: impl FnOnce()) -> usize {
    let base = NOW.load(Relaxed);
    PEAK.store(base, Relaxed);
    f();
    PEAK.load(Relaxed) - base
}

/// `n` digits without a leading zero.
fn digits(n: usize) -> String {
    (0..n).map(|i| (b'1' + (i % 9) as u8) as char).collect()
}

#[test]
fn long_numbers_take_a_few_bytes_per_input_byte() {
    let n = 1 << 20;
    let inputs = [
        ("1.2.3-DIGITS", format!("1.2.3-{}", digits(n - 6))),
        ("1.2.3aD.postD.devD", format!("1.2.3a{0}.post{0}.dev{0}", digits(n / 3 - 4))),
    ];
    let mut report = Vec::new();
    for (shape, s) in &inputs {
        let works: [(&str, Box<dyn Fn()>); 3] = [
            ("pep440::parse", Box::new(|| drop(black_box(pep440::parse(s).unwrap())))),
            ("pep440::accepts", Box::new(|| assert!(black_box(pep440::accepts(s))))),
            ("hazards", Box::new(|| drop(black_box(hazards(s))))),
        ];
        for (what, work) in works {
            let per_byte = peak(work) as f64 / s.len() as f64;
            // The input copied once (lowercased) and the numbers returned are 2 or 3
            // bytes per byte; hazards holds a SemVer and a PEP 440 reading at once.
            assert!(per_byte < 8.0, "{what} on {shape} ({} KiB): {per_byte:.1} bytes per input byte", s.len() >> 10);
            report.push(format!("{what} on {shape} {per_byte:.1}"));
        }
    }
    println!("memory: peak bytes per input byte on 1 MiB: {}", report.join(", "));
}
