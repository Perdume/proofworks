//! WebAssembly exports for the offline page (the only module with unsafe
//! code: turning the host's pointer/length pairs into slices).
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the
//! result pointer, low 32 bits its length). A result is
//! `[u32 LE JSON length][JSON][binary]`; the caller frees it with `mem_free`.
//!
//! - `op_show(file, {"name"})`: [`crate::describe`], no binary part;
//! - `op_convert(file, {"name", "format"})`: `{"ok", "file", "bytes"}` and the
//!   converted file (`format`: hwpx, docx, md, txt, images), or `{"ok": false,
//!   "error", ...}`;
//! - `op_bundle(files, {"format"})`: many files in one zip; the input is
//!   `[u32 LE count]` then per file `[u32 LE name length][name][u32 LE length][bytes]`;
//!   `{"ok", "file", "bytes", "files": [{"name", "ok", "entry" | "error"}]}` and the zip.
#![allow(unsafe_code)]

use crate::{Format, json_str};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[unsafe(no_mangle)]
pub extern "C" fn mem_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let p = v.as_mut_ptr();
    core::mem::forget(v);
    p
}

/// # Safety
/// `ptr` and `len` must come from `mem_alloc` or an `op_*` result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mem_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: allocated with capacity `len` (mem_alloc or a boxed slice of `len`).
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len) });
    }
}

fn slice<'a>(p: *const u8, len: usize) -> &'a [u8] {
    if p.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: the host wrote `len` bytes at `p` (from mem_alloc).
    unsafe { core::slice::from_raw_parts(p, len) }
}

fn result(meta: &str, data: &[u8]) -> u64 {
    let mut v = Vec::with_capacity(4 + meta.len() + data.len());
    v.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    v.extend_from_slice(meta.as_bytes());
    v.extend_from_slice(data);
    let b = v.into_boxed_slice();
    let len = b.len();
    let p = alloc::boxed::Box::into_raw(b) as *mut u8;
    ((p as usize as u64) << 32) | len as u64
}

/// `name` and `format` from the options JSON.
fn opts(op: *const u8, ol: usize) -> (String, Option<Format>) {
    let text = slice(op, ol);
    let v = docxwrite::json::parse(text).unwrap_or(docxwrite::json::Value::Null);
    let s = |k: &str| match v.get(k) {
        Some(docxwrite::json::Value::String(s)) => Some(s.clone()),
        _ => None,
    };
    let name = s("name").unwrap_or_else(|| "문서.hwp".to_string());
    (name, s("format").and_then(|f| Format::from_name(&f)))
}

/// What the page shows: report and preview.
#[unsafe(no_mangle)]
pub extern "C" fn op_show(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let (name, _) = opts(op, ol);
    result(&crate::describe(&name, slice(ip, il)), &[])
}

/// One converted file.
#[unsafe(no_mangle)]
pub extern "C" fn op_convert(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let (name, f) = opts(op, ol);
    let Some(f) = f else {
        return result(
            "{\"ok\":false,\"error\":\"format: hwpx, docx, md, txt or images\"}",
            &[],
        );
    };
    match crate::open(slice(ip, il)) {
        Err(e) => result(
            &format!("{{\"ok\":false,{}}}", crate::report::error_fields(&e)),
            &[],
        ),
        Ok(o) => {
            let s = crate::stem(&name);
            let (bytes, _) = crate::convert(&o, &s, f);
            let meta = format!(
                "{{\"ok\":true,\"file\":{},\"bytes\":{}}}",
                json_str(&f.file_name(&s)),
                bytes.len()
            );
            result(&meta, &bytes)
        }
    }
}

fn u32at(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize)
}

/// Many files in one zip.
#[unsafe(no_mangle)]
pub extern "C" fn op_bundle(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let (_, f) = opts(op, ol);
    let Some(f) = f else {
        return result(
            "{\"ok\":false,\"error\":\"format: hwpx, docx, md, txt or images\"}",
            &[],
        );
    };
    let b = slice(ip, il);
    let mut inputs: Vec<(String, Vec<u8>)> = Vec::new();
    let mut at = 4;
    let n = u32at(b, 0).unwrap_or(0);
    for _ in 0..n {
        let Some(nl) = u32at(b, at) else { break };
        let Some(name) = b.get(at + 4..at + 4 + nl) else {
            break;
        };
        at += 4 + nl;
        let Some(dl) = u32at(b, at) else { break };
        let Some(data) = b.get(at + 4..at + 4 + dl) else {
            break;
        };
        at += 4 + dl;
        inputs.push((String::from_utf8_lossy(name).into_owned(), data.to_vec()));
    }
    let (zip, outcome) = crate::bundle(&inputs, f);
    let mut files = String::new();
    for (i, ((name, _), r)) in inputs.iter().zip(outcome.iter()).enumerate() {
        if i > 0 {
            files.push(',');
        }
        match r {
            Ok(entry) => files.push_str(&format!(
                "{{\"name\":{},\"ok\":true,\"entry\":{}}}",
                json_str(name),
                json_str(entry)
            )),
            Err(e) => files.push_str(&format!(
                "{{\"name\":{},\"ok\":false,{}}}",
                json_str(name),
                crate::report::error_fields(e)
            )),
        }
    }
    let any = outcome.iter().any(Result::is_ok);
    let meta = format!(
        "{{\"ok\":{any},\"file\":{},\"bytes\":{},\"files\":[{files}]}}",
        json_str(&format!(
            "한글 변환 {}개 ({}).zip",
            outcome.iter().filter(|r| r.is_ok()).count(),
            f.name()
        )),
        zip.len()
    );
    result(&meta, &zip)
}
