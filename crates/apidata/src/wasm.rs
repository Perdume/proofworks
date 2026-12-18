//! WebAssembly exports for the offline page, and the option parsing they share with the
//! command line (`apidata convert --opts`) and the tests.
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the result pointer,
//! low 32 bits its length). A result is `[u32 LE JSON length][JSON][binary]`; the caller
//! frees it with `mem_free`. Errors are `{"error": "..."}` with no binary part.
//!
//! - `op_load(files, opts)`: keeps the packed files ([`unpack`]) for the calls that follow
//!   and answers what `op_convert` with `dry` answers.
//! - `op_convert(files, opts)`: the summary JSON ([`crate::report::convert_json`]), then the
//!   file (none with `dry`). Reads `files` when it is not empty, else those of the last
//!   `op_load`, so the page sends the bytes once.
//!
//! Options (a JSON object, every member optional): `path` (where the records are, or null),
//! `arrays` (`index`, `join`, `explode`), `join` (the separator, default `;`), `drops` and
//! `as_text` (column names), `target` (`xlsx`, `csv`), `preview_rows` (default 50, at most
//! 1000), `dry` (summary only, no file).
#![allow(unsafe_code)]

use std::sync::Mutex;

use crate::json::{self, Json, Obj};
use crate::{Input, Settings, Target, convert, write};
use treeflat::Arrays;

/// Settings from a JSON object.
pub fn settings(j: &Json) -> Settings {
    let names = |k: &str| -> Vec<String> {
        j.get(k)
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(Json::as_str).map(String::from).collect())
            .unwrap_or_default()
    };
    let arrays = match j.get("arrays").and_then(Json::as_str) {
        Some("join") => {
            Arrays::Join(String::from(j.get("join").and_then(Json::as_str).filter(|s| !s.is_empty()).unwrap_or(";")))
        }
        Some("explode") => Arrays::Explode,
        _ => Arrays::Index,
    };
    Settings {
        path: j.get("path").and_then(Json::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from),
        arrays,
        drops: names("drops"),
        as_text: names("as_text"),
    }
}

/// Splits `[u32 LE name length][name][u32 LE data length][data]`… into files.
pub fn unpack(b: &[u8]) -> Option<Vec<(String, &[u8])>> {
    let mut files = Vec::new();
    let mut rest = b;
    let mut take = |n: usize| -> Option<&[u8]> {
        let (head, tail) = rest.split_at_checked(n)?;
        rest = tail;
        Some(head)
    };
    let u32le = |s: &[u8]| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
    let mut left = b.len();
    while left > 0 {
        let nl = u32le(take(4)?);
        let name = String::from_utf8(take(nl)?.to_vec()).ok()?;
        let dl = u32le(take(4)?);
        let data = take(dl)?;
        left -= 8 + nl + dl;
        files.push((name, data));
    }
    Some(files)
}

/// `op_convert` without the memory plumbing: the summary JSON and the file's bytes.
/// `names` go into the summary's `input`.
pub fn convert_json(files: &[(String, &[u8])], names: &[String], opts: &str) -> Result<(String, Vec<u8>), String> {
    if files.is_empty() {
        return Err(String::from("바꿀 파일이 없어요"));
    }
    let j = json::parse(opts).unwrap_or(Json::Null);
    let inputs: Vec<Input> = files.iter().map(|(n, b)| Input { name: n, bytes: b }).collect();
    let c = convert(&inputs, &settings(&j));
    let target = j.get("target").and_then(Json::as_str).and_then(Target::from_code).unwrap_or_default();
    let dry = j.get("dry").and_then(Json::as_bool).unwrap_or(false);
    let out = if dry {
        crate::Output {
            target,
            filename: crate::output_name(&c.pages, target),
            mime: target.mime(),
            ..Default::default()
        }
    } else {
        write(&c, target)
    };
    let preview = j.get("preview_rows").and_then(Json::as_usize).unwrap_or(50).min(1000);
    Ok((crate::report::convert_json(names, &c, &out, preview, dry), out.bytes))
}

static FILES: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());

fn run(input: &[u8], opts: &str, keep: bool) -> Result<(String, Vec<u8>), String> {
    if input.is_empty() {
        let g = FILES.lock().map_err(|_| String::from("내부 오류"))?;
        if g.is_empty() {
            return Err(String::from("먼저 파일을 넣어 주세요"));
        }
        let files: Vec<(String, &[u8])> = g.iter().map(|(n, b)| (n.clone(), b.as_slice())).collect();
        let names: Vec<String> = g.iter().map(|(n, _)| n.clone()).collect();
        return convert_json(&files, &names, opts);
    }
    let files = unpack(input).ok_or("파일 목록을 읽을 수 없어요")?;
    let names: Vec<String> = files.iter().map(|(n, _)| n.clone()).collect();
    let r = convert_json(&files, &names, opts);
    if keep && r.is_ok() {
        if let Ok(mut g) = FILES.lock() {
            *g = files.iter().map(|(n, b)| (n.clone(), b.to_vec())).collect();
        }
    }
    r
}

#[unsafe(no_mangle)]
pub extern "C" fn mem_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` and `len` must come from `mem_alloc(len)` or be an `op_*` result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mem_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: allocated as a Vec<u8> with capacity `len.max(1)` (mem_alloc) or a boxed
        // slice of exactly `len` bytes (result), both with alignment 1.
        drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
    }
}

fn slice<'a>(p: *const u8, len: usize) -> &'a [u8] {
    if p.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: the host wrote `len` bytes at `p`, a buffer from mem_alloc.
    unsafe { std::slice::from_raw_parts(p, len) }
}

fn result(meta: &str, data: &[u8]) -> u64 {
    let mut v = Vec::with_capacity(4 + meta.len() + data.len());
    v.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    v.extend_from_slice(meta.as_bytes());
    v.extend_from_slice(data);
    // keep capacity == len so mem_free(ptr, len) frees it exactly
    let b = v.into_boxed_slice();
    let len = b.len();
    let p = Box::into_raw(b) as *mut u8;
    ((p as usize as u64) << 32) | len as u64
}

fn opts<'a>(p: *const u8, len: usize) -> &'a str {
    std::str::from_utf8(slice(p, len)).unwrap_or("{}")
}

fn answer(r: Result<(String, Vec<u8>), String>) -> u64 {
    match r {
        Ok((meta, bytes)) => result(&meta, &bytes),
        Err(e) => result(&Obj::new().str("error", &e).end(), &[]),
    }
}

/// Keep the packed files; the summary of a dry conversion with `opts`.
#[unsafe(no_mangle)]
pub extern "C" fn op_load(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    if il == 0 {
        return answer(Err(String::from("바꿀 파일이 없어요")));
    }
    let o = opts(op, ol);
    let j = json::parse(o).unwrap_or(Json::Null);
    // a load never writes a file
    let dry = match j {
        Json::Object(mut m) => {
            m.insert(String::from("dry"), Json::Bool(true));
            json_of(&Json::Object(m))
        }
        _ => String::from("{\"dry\":true}"),
    };
    answer(run(slice(ip, il), &dry, true))
}

/// Convert and write: the summary JSON, then the file.
#[unsafe(no_mangle)]
pub extern "C" fn op_convert(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    answer(run(slice(ip, il), opts(op, ol), false))
}

/// `j` written back as JSON (option objects only: strings, numbers, booleans, arrays).
fn json_of(j: &Json) -> String {
    match j {
        Json::Null => String::from("null"),
        Json::Bool(b) => String::from(if *b { "true" } else { "false" }),
        Json::Number(n) => format!("{n}"),
        Json::String(s) => json::string(s),
        Json::Array(a) => json::array(a.iter().map(json_of)),
        Json::Object(m) => {
            let mut o = Obj::new();
            for (k, v) in m {
                o = o.raw(k, &json_of(v));
            }
            o.end()
        }
    }
}
