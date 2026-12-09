//! WebAssembly exports for the offline app (the only module with unsafe
//! code: turning the host's pointer/length pairs into slices).
//!
//! `mem_alloc(len) -> ptr`, `mem_free(ptr, len)`, and per operation
//! `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (high 32 bits the
//! result pointer, low 32 bits its length). A result is
//! `[u32 LE JSON length][JSON][binary]`; the caller frees it with `mem_free`.
//! Errors are `{"error": "...", "code": "...", "file": i}` with no binary part.
//!
//! - `op_info(pdf, {})`: the page list (no binary)
//! - `op_merge(files, {picks, names})`: the merged PDF
//! - `op_split(files, {picks, split, n | ranges, base, mtime})`: a ZIP of PDFs
//! - `op_plan(-, {count, split, n | ranges, base})`: the parts a split would make (no binary)
//! - `op_select(-, {count, ranges})`: the card positions a page list selects (no binary)
//!
//! `files` is repeated `[u32 LE length][bytes]`.
#![allow(unsafe_code)]

use crate::{
    Error, all_pages, info, json, merge, merged_name, part_names, select, split, split_parts,
    zip_parts,
};

#[unsafe(no_mangle)]
pub extern "C" fn mem_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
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
    unsafe { std::slice::from_raw_parts(p, len) }
}

fn result(meta: &str, data: &[u8]) -> u64 {
    let mut v = Vec::with_capacity(4 + meta.len() + data.len());
    v.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    v.extend_from_slice(meta.as_bytes());
    v.extend_from_slice(data);
    let b = v.into_boxed_slice();
    let len = b.len();
    let p = Box::into_raw(b) as *mut u8;
    ((p as usize as u64) << 32) | len as u64
}

fn unpack(b: &[u8]) -> Result<Vec<&[u8]>, Error> {
    let mut out = Vec::new();
    let mut p = 0usize;
    while p < b.len() {
        let n = b
            .get(p..p + 4)
            .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize)
            .ok_or_else(|| Error::Usage("bad file list".into()))?;
        p += 4;
        out.push(
            b.get(p..p + n)
                .ok_or_else(|| Error::Usage("bad file list".into()))?,
        );
        p += n;
    }
    Ok(out)
}

fn opts(p: *const u8, len: usize) -> Result<json::Options, Error> {
    json::options(
        std::str::from_utf8(slice(p, len))
            .map_err(|_| Error::Usage("options are not UTF-8".into()))?,
    )
}

/// Read one PDF's pages.
#[unsafe(no_mangle)]
pub extern "C" fn op_info(ip: *const u8, il: usize, _op: *const u8, _ol: usize) -> u64 {
    match info(slice(ip, il)) {
        Ok(i) => result(&json::info(&i), &[]),
        Err(e) => result(&json::pdf_error(&e, 0), &[]),
    }
}

/// Merge the cards into one PDF.
#[unsafe(no_mangle)]
pub extern "C" fn op_merge(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let run = || -> Result<(String, Vec<u8>), Error> {
        let files = unpack(slice(ip, il))?;
        let o = opts(op, ol)?;
        let picks = match o.picks {
            Some(p) => p,
            None => all_pages(&files)?,
        };
        let pdf = merge(&files, &picks)?;
        let names: Vec<&str> = o.names.iter().map(String::as_str).collect();
        Ok((
            json::merged(picks.len(), pdf.len(), &merged_name(&names, &picks)),
            pdf,
        ))
    };
    match run() {
        Ok((m, d)) => result(&m, &d),
        Err(e) => result(&json::error(&e), &[]),
    }
}

/// Split the cards into parts, zipped.
#[unsafe(no_mangle)]
pub extern "C" fn op_split(ip: *const u8, il: usize, op: *const u8, ol: usize) -> u64 {
    let run = || -> Result<(String, Vec<u8>), Error> {
        let files = unpack(slice(ip, il))?;
        let o = opts(op, ol)?;
        let picks = match o.picks {
            Some(p) => p,
            None => all_pages(&files)?,
        };
        let how = o
            .split
            .ok_or_else(|| Error::Usage("no split mode".into()))?;
        let parts = split(&files, &picks, &how, o.base.as_deref().unwrap_or("문서"))?;
        let zip = zip_parts(&parts, o.mtime);
        Ok((json::parts(&parts, zip.len()), zip))
    };
    match run() {
        Ok((m, d)) => result(&m, &d),
        Err(e) => result(&json::error(&e), &[]),
    }
}

/// The parts a split would make, with their names; no PDFs are written.
#[unsafe(no_mangle)]
pub extern "C" fn op_plan(_ip: *const u8, _il: usize, op: *const u8, ol: usize) -> u64 {
    let run = || -> Result<String, Error> {
        let o = opts(op, ol)?;
        let how = o
            .split
            .ok_or_else(|| Error::Usage("no split mode".into()))?;
        let parts = split_parts(o.count.unwrap_or(0), &how)?;
        Ok(json::plan(
            &part_names(o.base.as_deref().unwrap_or("문서"), &parts),
            &parts,
        ))
    };
    match run() {
        Ok(m) => result(&m, &[]),
        Err(e) => result(&json::error(&e), &[]),
    }
}

/// The card positions a page list such as `1-3, 5, 8-` selects.
#[unsafe(no_mangle)]
pub extern "C" fn op_select(_ip: *const u8, _il: usize, op: *const u8, ol: usize) -> u64 {
    let run = || -> Result<String, Error> {
        let o = opts(op, ol)?;
        let n = o.count.unwrap_or(0);
        Ok(json::positions(&select(
            o.ranges.as_deref().unwrap_or(""),
            n,
        )?))
    };
    match run() {
        Ok(m) => result(&m, &[]),
        Err(e) => result(&json::error(&e), &[]),
    }
}
