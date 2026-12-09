//! Exports for bench.mjs: `alloc`, `run`, `result_ptr`, `result_len`.
#![allow(unsafe_code)]

use kanon::{Column, Data, Hierarchy, Role, SearchOptions};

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

fn role(name: &str) -> Role {
    let edu = ["무학", "초졸", "중졸", "고졸", "대졸", "대학원"];
    match name {
        "번호" => Role::Identifier,
        "나이" => Role::Quasi(Hierarchy::Age { top: None }),
        "성별" | "혼인" => Role::Quasi(Hierarchy::Keep),
        "주소" => Role::Quasi(Hierarchy::Region),
        "진료일" => Role::Quasi(Hierarchy::Date),
        "직업" => Role::Quasi(Hierarchy::Occupation),
        "학력" => Role::Quasi(Hierarchy::Custom(vec![
            edu.iter()
                .enumerate()
                .map(|(i, e)| {
                    (
                        e.to_string(),
                        if i < 2 {
                            "중졸 미만"
                        } else {
                            "중졸 이상"
                        }
                        .to_string(),
                    )
                })
                .collect(),
        ])),
        "우편번호" => Role::Quasi(Hierarchy::Postcode),
        "진단" => Role::Sensitive,
        _ => Role::Other,
    }
}

/// CSV (gen.py's columns) -> search with k, l (0 = none), 1% suppression.
/// Result text: "rows nodes evaluated minimal". Returns 0, or 1 on a bad CSV.
#[unsafe(no_mangle)]
pub extern "C" fn run(ptr: *mut u8, len: usize, k: u32, l: u32) -> u32 {
    let bytes = unsafe { Vec::from_raw_parts(ptr, len, len) };
    let Ok(text) = String::from_utf8(bytes) else {
        return 1;
    };
    let Ok(recs) = kanon::csv::read(&text) else {
        return 1;
    };
    let cols: Vec<Column> = recs[0]
        .iter()
        .enumerate()
        .map(|(i, h)| Column {
            name: h.clone(),
            role: role(h),
            values: recs[1..].iter().map(|r| r[i].clone()).collect(),
        })
        .collect();
    drop(recs);
    let mut d = Data::new(&cols);
    let o = SearchOptions {
        k: k as usize,
        l: (l > 0).then_some(l as usize),
        suppress_limit: 0.01,
        max_levels: vec![],
        weights: vec![],
    };
    let Ok((c, s)) = d.search(&o) else { return 1 };
    let out = format!("{} {} {} {}", d.rows(), s.nodes, s.evaluated, c.len());
    unsafe { RESULT = out.into_bytes() };
    0
}
