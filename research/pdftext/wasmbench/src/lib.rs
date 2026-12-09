//! Exports for bench.mjs: `alloc`, `load`, `read_pages`, `result_ptr`, `result_len`.
#![allow(unsafe_code)]

use pdftext::{Options, PageInput, dump, page, plain};

static mut PAGES: Vec<PageInput> = Vec::new();
static mut RESULT: Vec<u8> = Vec::new();

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut v = vec![0u8; len];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

#[unsafe(no_mangle)]
pub extern "C" fn result_ptr() -> *const u8 {
    unsafe { (*std::ptr::addr_of!(RESULT)).as_ptr() }
}

#[unsafe(no_mangle)]
pub extern "C" fn result_len() -> usize {
    unsafe { (*std::ptr::addr_of!(RESULT)).len() }
}

/// Reads a dump and keeps its pages. Returns the page count, -1 if it is not a dump.
#[unsafe(no_mangle)]
pub extern "C" fn load(ptr: *mut u8, len: usize) -> i32 {
    let bytes = unsafe { Vec::from_raw_parts(ptr, len, len) };
    match dump::read(&bytes) {
        Ok(p) => {
            let n = p.len() as i32;
            unsafe { PAGES = p };
            n
        }
        Err(_) => -1,
    }
}

/// Reads the loaded pages `reps` times; returns the glyphs of one pass.
/// The result text is the plain text of the last pass (to compare with the
/// native CLI).
#[unsafe(no_mangle)]
pub extern "C" fn read_pages(reps: u32) -> u32 {
    let pages = unsafe { &*std::ptr::addr_of!(PAGES) };
    let o = Options::default();
    let mut glyphs = 0;
    let mut last = Vec::new();
    for _ in 0..reps {
        last = pages.iter().map(|p| page(p, &o)).collect::<Vec<_>>();
        glyphs = last.iter().map(|t| t.glyphs.len() as u32).sum();
    }
    unsafe { RESULT = plain(&last).into_bytes() };
    glyphs
}
