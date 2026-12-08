//! Obviously-correct reference filter: gather the window with replicated borders, sort,
//! take the middle. Used by the differential tests and the CLI's `check` command.

use crate::filter::KernelSize;
use crate::pixel::Pixel;
use alloc::vec::Vec;

/// Reference median filter on a contiguous `width x height` image.
pub fn median_filter_ref<T: Pixel>(src: &[T], dst: &mut [T], width: usize, height: usize, size: KernelSize) {
    assert!(width > 0 && height > 0 && src.len() >= width * height && dst.len() >= width * height);
    let k = size.side() as isize;
    let r = k / 2;
    let mut win: Vec<T> = Vec::with_capacity((k * k) as usize);
    for y in 0..height as isize {
        for x in 0..width as isize {
            win.clear();
            for dy in -r..=r {
                let sy = (y + dy).clamp(0, height as isize - 1) as usize;
                for dx in -r..=r {
                    let sx = (x + dx).clamp(0, width as isize - 1) as usize;
                    win.push(src[sy * width + sx]);
                }
            }
            win.sort_unstable_by(T::total_cmp);
            dst[y as usize * width + x as usize] = win[win.len() / 2];
        }
    }
}
