//! Exports for bench.mjs: `alloc`, `run`, `result_ptr`, `result_len`.
//!
//! `run(ptr, len, people)` takes a template file (.docx or .hwpx bytes), and
//! times what the page does: unzip the template, read it, fill it for
//! `people` people with each file zipped again (deflate), and one combined
//! file zipped. Result text: "open fill fill+zip combine+zip files_bytes
//! combined_bytes", times in ms.
#![allow(unsafe_code)]

use std::collections::BTreeMap;
use tplfill::{Images, Record, Template};

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    /// Milliseconds from the host (performance.now()).
    fn now_ms() -> f64;
}

static mut RESULT: Vec<u8> = Vec::new();

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut v = vec![0u8; len];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

fn input(ptr: *mut u8, len: usize) -> Vec<u8> {
    unsafe { Vec::from_raw_parts(ptr, len, len) }
}

fn set_result(s: String) {
    unsafe { RESULT = s.into_bytes() };
}

#[unsafe(no_mangle)]
pub extern "C" fn result_ptr() -> *const u8 {
    unsafe { (*std::ptr::addr_of!(RESULT)).as_ptr() }
}

#[unsafe(no_mangle)]
pub extern "C" fn result_len() -> usize {
    unsafe { (*std::ptr::addr_of!(RESULT)).len() }
}

fn now() -> f64 {
    unsafe { now_ms() }
}

/// The roster of the Rust gate (tests/common): XML specials, two-line
/// guardians, tabs and emoji in addresses.
fn person(i: usize) -> Record {
    let mut r = BTreeMap::new();
    let name = match i % 10 {
        3 => format!("O'Neil & <주>{i:03}"),
        7 => format!("\"김{i:03}\""),
        _ => format!("학생{i:03}"),
    };
    r.insert("이름".to_string(), name);
    r.insert("학년".to_string(), (i % 6 + 1).to_string());
    r.insert("반".to_string(), (i % 12 + 1).to_string());
    r.insert("번호".to_string(), (i % 35 + 1).to_string());
    let g = if i % 9 == 4 { format!("보호자{i:03}\n(조부모)") } else { format!("보호자{i:03}") };
    r.insert("보호자".to_string(), g);
    r.insert("연락처".to_string(), format!("010-{:04}-{:04}", 1000 + i, (i * 37) % 10000));
    r.insert("금액".to_string(), (i as u64 * 12345 + 1000).to_string());
    r.insert("생일".to_string(), format!("2012-{:02}-{:02}", i % 12 + 1, i % 28 + 1));
    let a = if i % 5 == 2 { format!("서울시\t강남구 {i}번지 🏫") } else { format!("부산시 해운대구 {i}번지") };
    r.insert("주소".to_string(), a);
    r
}

fn zip(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut w = zipkit::write::Writer::new();
    let deflate = zipkit::write::FileOptions::default();
    let stored = zipkit::write::FileOptions { method: zipkit::write::Method::Stored, ..Default::default() };
    for (n, d) in parts {
        let o = if n == "mimetype" { &stored } else { &deflate };
        let _ = w.add_file(n.as_bytes(), d, o);
    }
    w.finish(b"")
}

/// Returns the number of files written, or -1 when the template does not open.
#[unsafe(no_mangle)]
pub extern "C" fn run(ptr: *mut u8, len: usize, people: usize) -> i32 {
    let z = input(ptr, len);
    let t0 = now();
    let Ok(a) = zipkit::read::Archive::open(&z[..]) else { return -1 };
    let mut parts = Vec::new();
    for e in &a.entries {
        if e.name.ends_with(b"/") {
            continue;
        }
        let Ok(d) = a.extract(&z[..], e, 1 << 28) else { return -1 };
        parts.push((String::from_utf8_lossy(&e.name).into_owned(), d));
    }
    let Ok(t) = Template::open_any(parts) else { return -1 };
    let t_open = now() - t0;
    let recs: Vec<Record> = (0..people).map(person).collect();
    let none = Images::new();
    let t1 = now();
    let mut keep = 0usize;
    for r in &recs {
        let f = t.fill(r, &none);
        keep += f.parts.len();
    }
    let t_fill = now() - t1;
    let t2 = now();
    let mut bytes = 0usize;
    for r in &recs {
        let f = t.fill(r, &none);
        bytes += zip(&f.parts).len();
    }
    let t_fillzip = now() - t2;
    let t3 = now();
    let c = t.combine(&recs, &[]);
    let cz = zip(&c);
    let t_comb = now() - t3;
    set_result(format!("{t_open:.1} {t_fill:.1} {t_fillzip:.1} {t_comb:.1} {bytes} {} {keep}", cz.len()));
    people as i32
}
