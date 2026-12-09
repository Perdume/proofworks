//! Memory of `lint` and `lint_summary` on a large document, measured by a counting
//! allocator (alone in this test binary, so no other test's allocations are counted).
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use csvguard::{Profile, lint, lint_summary};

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
fn peak<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let base = NOW.load(Relaxed);
    PEAK.store(base, Relaxed);
    let out = f();
    (out, PEAK.load(Relaxed) - base)
}

#[test]
fn lint_summary_holds_one_reading_at_a_time() {
    // 4 MiB of one-byte fields: 2 M fields, each a separate String in every reading
    let src = "a,b,c,d,e,f,g,h\n".repeat(1 << 18).into_bytes();
    let (full, full_peak) = peak(|| {
        let r = lint(&src, Profile::default());
        r.disagreeing().count()
    });
    let (s, summary_peak) = peak(|| lint_summary(&src, Profile::default()));
    assert_eq!((full, s.rows, s.width, s.disagreeing().count()), (0, 1 << 18, 8, 0));
    let per_byte = |p: usize| p as f64 / src.len() as f64;
    println!(
        "memory: lint on 4 MiB of one-byte fields peaks at {:.0} MB ({:.0} B per input byte), \
         lint_summary at {:.0} MB ({:.0} B per input byte)",
        full_peak as f64 / 1e6,
        per_byte(full_peak),
        summary_peak as f64 / 1e6,
        per_byte(summary_peak)
    );
    assert!(summary_peak * 4 < full_peak, "{summary_peak} vs {full_peak}");
    assert!(per_byte(summary_peak) < 64.0, "{:.0} B per input byte", per_byte(summary_peak));
}
