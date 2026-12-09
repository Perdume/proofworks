//! `mn_filter(kind, src, dst, w, h, k)`: medianet on a contiguous `w x h` image, `Method::Auto`.
//! kind 0 = u8, 1 = u16, 2 = f32, 3 = i16, 4 = u32, 5 = i32, 6 = f64. Returns 0 on success.
use medianet::{KernelSize, Method, Pixel, median_filter_strided};

fn run<T: Pixel>(src: *const T, dst: *mut T, w: usize, h: usize, k: usize) -> i32 {
    // SAFETY: the caller (interleaved.py) passes C-contiguous numpy arrays of w * h elements
    // of the matching type that do not overlap.
    let (s, d) = unsafe { (std::slice::from_raw_parts(src, w * h), std::slice::from_raw_parts_mut(dst, w * h)) };
    let Some(size) = KernelSize::from_side(k) else { return 2 };
    match median_filter_strided(s, w, d, w, w, h, size, Method::Auto) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// # Safety
/// `src` and `dst` must point to `w * h` non-overlapping elements of the type `kind` names.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mn_filter(kind: u32, src: *const u8, dst: *mut u8, w: usize, h: usize, k: usize) -> i32 {
    match kind {
        0 => run::<u8>(src, dst, w, h, k),
        1 => run::<u16>(src.cast(), dst.cast(), w, h, k),
        2 => run::<f32>(src.cast(), dst.cast(), w, h, k),
        3 => run::<i16>(src.cast(), dst.cast(), w, h, k),
        4 => run::<u32>(src.cast(), dst.cast(), w, h, k),
        5 => run::<i32>(src.cast(), dst.cast(), w, h, k),
        6 => run::<f64>(src.cast(), dst.cast(), w, h, k),
        _ => 3,
    }
}

/// Code path medianet picks under the current `MEDIANET_ISA` (0 portable, 1 avx2, 2 avx512bw).
#[unsafe(no_mangle)]
pub extern "C" fn mn_isa() -> u32 {
    match medianet::selected_isa() {
        "avx512bw" => 2,
        "avx2" => 1,
        _ => 0,
    }
}
