//! The exported call convention, driven the way the page's JavaScript drives it.

use csvfix::json::{self, Json};
use csvfix::wasm::{mem_alloc, mem_free, op_analyze, op_convert};

fn call(op: extern "C" fn(*const u8, usize, *const u8, usize) -> u64, input: &[u8], opts: &str) -> (Json, Vec<u8>) {
    let put = |b: &[u8]| {
        let p = mem_alloc(b.len());
        // SAFETY: mem_alloc returned at least b.len() writable bytes
        unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len()) };
        p
    };
    let ip = put(input);
    let op_ = put(opts.as_bytes());
    let r = op(ip, input.len(), op_, opts.len());
    // SAFETY: both came from mem_alloc with these lengths
    unsafe {
        mem_free(ip, input.len());
        mem_free(op_, opts.len());
    }
    let (ptr, len) = ((r >> 32) as usize as *mut u8, (r & 0xffff_ffff) as usize);
    // SAFETY: the result buffer is `len` bytes at `ptr`
    let buf = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
    // SAFETY: a result is freed with its own length
    unsafe { mem_free(ptr, len) };
    let jl = u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize;
    let meta = json::parse(std::str::from_utf8(&buf[4..4 + jl]).unwrap()).expect("meta is JSON");
    (meta, buf[4 + jl..].to_vec())
}

fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (n, d) in files {
        out.extend_from_slice(&(n.len() as u32).to_le_bytes());
        out.extend_from_slice(n.as_bytes());
        out.extend_from_slice(&(d.len() as u32).to_le_bytes());
        out.extend_from_slice(d);
    }
    out
}

#[cfg(target_pointer_width = "64")]
#[test]
fn analyze_and_convert_through_the_exports() {
    // (pointers above 4 GiB would not fit the u64 packing on a 64-bit host: the convention is
    // for wasm32, and on this host the test only runs if the heap is low enough)
    let probe = mem_alloc(1);
    // SAFETY: allocated just above
    unsafe { mem_free(probe, 1) };
    if probe as usize > u32::MAX as usize {
        eprintln!("heap above 4 GiB on this host; the wasm32 run (apps/csvfix/tests) covers the ABI");
        return;
    }
    let csv = "이름,전화번호\n김,01012345678\n".as_bytes();
    let (meta, data) = call(op_analyze, csv, r#"{"name":"a.csv"}"#);
    assert!(data.is_empty());
    assert_eq!(meta.get("excel_open").and_then(Json::as_str), Some("garbled"));
    assert_eq!(meta.get("harmful").and_then(Json::as_usize), Some(1));
    let (meta, data) = call(op_convert, &pack(&[("a.csv", csv)]), r#"{"target":"excel-csv"}"#);
    assert_eq!(meta.get("filename").and_then(Json::as_str), Some("a (엑셀용).csv"));
    assert!(data.starts_with(b"\xEF\xBB\xBF"));
    let (meta, data) = call(op_convert, b"\x05\x00\x00\x00ab", "{}");
    assert!(meta.get("error").is_some() && data.is_empty());
}

#[test]
fn json_entry_points_match_the_library() {
    let csv = "a,b\n007,2\n".as_bytes();
    let j = csvfix::wasm::analyze_json(csv, r#"{"name":"x.csv","text_columns":[1],"preview_rows":1}"#);
    let v = json::parse(&j).unwrap();
    let cols = v.get("columns").unwrap().as_array().unwrap();
    assert_eq!(cols[0].get("text").and_then(Json::as_bool), Some(false));
    assert_eq!(cols[1].get("reason").and_then(Json::as_str), Some("chosen"));
    assert_eq!(v.get("preview").unwrap().as_array().unwrap().len(), 1);
    let (meta, bytes) =
        csvfix::wasm::convert_json(&pack(&[("x.csv", csv)]), r#"{"files":[{"header":false}]}"#).unwrap();
    let lib = csvfix::convert(
        &[("x.csv", csv, csvfix::FileOptions { header: Some(false), ..Default::default() })],
        &csvfix::Settings::default(),
    );
    assert_eq!(bytes, lib.bytes);
    assert!(meta.contains("\"filename\":\"x.xlsx\""));
    assert!(csvfix::wasm::unpack(b"\x01\x00\x00\x00a\x09\x00\x00\x00short").is_none());
    assert_eq!(csvfix::wasm::unpack(b"").unwrap().len(), 0);
    assert!(csvfix::wasm::unpack(b"\0\0\0\0\0\0\0\0\x01").is_none());
    assert_eq!(csvfix::wasm::unpack(b"\0\0\0\0\0\0\0\0").unwrap().len(), 1);
}
