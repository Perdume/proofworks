//! `run` hashes everything `inkmask::extract` returns, the same way as
//! `crates/inkmask/tests/common::digest`, inside WebAssembly.
#![no_std]
extern crate alloc;
use alloc::vec::Vec;
use inkmask::{Ink, Options, extract};

#[global_allocator]
static ALLOC: Bump = Bump;

/// A bump allocator over `memory.grow`: the check runs a few hundred cases
/// and exits, so nothing is freed.
struct Bump;
static mut NEXT: usize = 0;
static mut END: usize = 0;

unsafe impl core::alloc::GlobalAlloc for Bump {
    unsafe fn alloc(&self, l: core::alloc::Layout) -> *mut u8 {
        unsafe {
            let start = (NEXT + l.align() - 1) & !(l.align() - 1);
            let end = start + l.size();
            if end > END {
                let pages = (end - END).div_ceil(65536);
                let old = core::arch::wasm32::memory_grow(0, pages);
                if old == usize::MAX {
                    return core::ptr::null_mut();
                }
                if END == 0 {
                    NEXT = old * 65536;
                    END = NEXT;
                    return self.alloc(l);
                }
                END += pages * 65536;
            }
            NEXT = end;
            start as *mut u8
        }
    }
    unsafe fn dealloc(&self, _: *mut u8, _: core::alloc::Layout) {}
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}

#[unsafe(no_mangle)]
pub extern "C" fn mem_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let p = v.as_mut_ptr();
    core::mem::forget(v);
    p
}

fn fnv(h: &mut u64, data: &[u8]) {
    for &b in data {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// `ink`: 0 auto, 1 red, 2 blue, 3 black, 4 the colour `ink_rgb` (0xRRGGBB);
/// `threshold`, `min_speck`, `recolor`: -1 for none. Returns the digest, 0 on error.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn run(
    ptr: *const u8,
    len: usize,
    w: u32,
    h: u32,
    ink: u32,
    ink_rgb: u32,
    threshold: i32,
    softness: u32,
    flatten: u32,
    min_speck: i32,
    recolor: i32,
) -> u64 {
    let rgba = unsafe { core::slice::from_raw_parts(ptr, len) };
    let rgb = |v: u32| [(v >> 16) as u8, (v >> 8) as u8, v as u8];
    let opts = Options {
        ink: match ink {
            0 => Ink::Auto,
            1 => Ink::Red,
            2 => Ink::Blue,
            3 => Ink::Black,
            _ => Ink::Rgb(rgb(ink_rgb)),
        },
        threshold: (threshold >= 0).then_some(threshold as u8),
        softness: softness as u8,
        flatten: flatten != 0,
        min_speck: (min_speck >= 0).then_some(min_speck as u32),
        recolor: (recolor >= 0).then(|| rgb(recolor as u32)),
    };
    let Ok(o) = extract(w, h, rgba, &opts) else { return 0 };
    let mut d = 0xcbf2_9ce4_8422_2325u64;
    fnv(&mut d, &o.rgba);
    fnv(&mut d, &o.ink);
    fnv(&mut d, &o.paper);
    fnv(&mut d, &[o.threshold, o.auto_threshold]);
    match o.bbox {
        Some((x, y, bw, bh)) => {
            for v in [x, y, bw, bh] {
                fnv(&mut d, &v.to_le_bytes());
            }
        }
        None => fnv(&mut d, &[0xff; 16]),
    }
    fnv(&mut d, &o.ink_pixels.to_le_bytes());
    d
}
