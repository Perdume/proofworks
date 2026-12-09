//! 사진 정리 (photosort): name photos and videos by the moment they were
//! taken, sort them into year/month folders, find identical and near-identical
//! copies, and write the organised copies as a ZIP. The originals are only read.
//!
//! The product around two engines of this workspace: [`jpegmeta`] finds the
//! EXIF and XMP of a JPEG, PNG or WebP, and zipkit supplies CRC-32 and the
//! ZIP reader the tests check every archive with. Two stand-ins follow the
//! contracts of engines still in review: [`exif`] reads the capture time and
//! camera that `jpegmeta::inspect` is to report (requested from R2-11), and
//! [`sha256`] is drawproof's SHA-256 (R3-08).
//!
//! Operations shared by the command line and the WebAssembly module of the
//! offline web app ([`run`]; each takes bytes and a JSON options object and
//! returns a JSON metadata object and bytes, `[u32 LE: JSON length][JSON][bytes]`
//! across the WebAssembly boundary, see `wasm`):
//!
//! - `probe`: what a file is and when it was taken, from the byte ranges the
//!   page has read so far, or which range to read next ([`probe`]);
//! - `hash`: SHA-256 and CRC-32 of a file fed in chunks ([`Hasher`]);
//! - `dhash`: the rotation-aware difference hash of a 72×72 grey picture ([`dhash`]);
//! - `plan`: names, folders, identical and near-identical sets, and the
//!   `정리 목록.csv` list ([`plan`]);
//! - `zip`: the ZIP records around the copies ([`zipplan`]).
#![deny(unsafe_code)]

pub mod bmff;
pub mod dhash;
pub mod exif;
pub mod fname;
pub mod json;
pub mod plan;
pub mod probe;
pub mod sha256;
#[cfg(target_arch = "wasm32")]
pub mod wasm;
pub mod when;
pub mod zipplan;

use std::collections::BTreeMap;
use std::sync::Mutex;

use json::{Json, push_str};
use plan::{Folders, Item, Options, Plan, Why};
use probe::{Kind, Source, When};
use when::DateTime;

/// An operation's result: metadata (a JSON object) and the bytes it produced.
#[derive(Debug)]
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// Bytes produced (the list CSV for `plan`, ZIP records for `zip`).
    pub data: Vec<u8>,
}

fn error(code: &str, message: &str) -> Output {
    let mut m = String::from("{\"error\":");
    push_str(&mut m, code);
    m.push_str(",\"message\":");
    push_str(&mut m, message);
    m.push('}');
    Output {
        meta: m,
        data: Vec::new(),
    }
}

fn meta(m: String) -> Output {
    Output {
        meta: m,
        data: Vec::new(),
    }
}

/// SHA-256 and CRC-32 of one file, fed in chunks of any size.
#[derive(Clone, Debug, Default)]
pub struct Hasher {
    sha: sha256::Sha256,
    crc: zipkit::crc32::Crc32,
    len: u64,
}

impl Hasher {
    /// A fresh hasher.
    pub fn new() -> Self {
        Self::default()
    }
    /// Feed bytes.
    pub fn update(&mut self, d: &[u8]) {
        self.sha.update(d);
        self.crc.update(d);
        self.len += d.len() as u64;
    }
    /// `(sha256 hex, crc32, size)`.
    pub fn finish(self) -> (String, u32, u64) {
        (
            sha256::hex(&self.sha.finish()),
            self.crc.finalize(),
            self.len,
        )
    }
}

/// Hashers in progress for the `hash` operation, by the caller's id.
static HASHERS: Mutex<BTreeMap<u64, Hasher>> = Mutex::new(BTreeMap::new());

/// Run operation `op` on `input` with JSON `opts`.
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts)
        .map_err(|e| e.to_string())
        .and_then(json::parse)
    {
        Ok(o) => o,
        Err(e) => return error("options", &e),
    };
    match op {
        "probe" => op_probe(input, &o),
        "hash" => op_hash(input, &o),
        "dhash" => match dhash::hashes(input) {
            Some(h) => meta(format!(
                "{{\"dhash\":[\"{}\",\"{}\",\"{}\",\"{}\"]}}",
                dhash::hex(&h[0]),
                dhash::hex(&h[1]),
                dhash::hex(&h[2]),
                dhash::hex(&h[3])
            )),
            None => error(
                "dhash",
                &format!("expected {} grey bytes", dhash::SIDE * dhash::SIDE),
            ),
        },
        "plan" => match parse_plan(&o) {
            Ok((items, opts)) => {
                let p = plan::plan(&items, &opts);
                Output {
                    meta: plan_json(&items, &p),
                    data: plan::manifest(&items, &p).into_bytes(),
                }
            }
            Err(e) => error("plan", &e),
        },
        "zip" => match op_zip(input, &o) {
            Ok(out) => out,
            Err(e) => error("zip", &e),
        },
        _ => error("op", &format!("unknown operation '{op}'")),
    }
}

/// `[u32 LE: JSON length][JSON][bytes]`, what crosses the WebAssembly boundary.
pub fn frame(out: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + out.meta.len() + out.data.len());
    v.extend_from_slice(&(out.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(out.meta.as_bytes());
    v.extend_from_slice(&out.data);
    v
}

fn num(o: &Json, k: &str) -> Option<f64> {
    o.get(k).and_then(Json::as_f64)
}

/// `probe`: `input` is the supplied pieces back to back; opts
/// `{size, name, pieces: [[offset, length], ...], mtime_ms?, zone?}`.
fn op_probe(input: &[u8], o: &Json) -> Output {
    let Some(size) = o.get("size").and_then(Json::as_usize) else {
        return error("probe", "size is required");
    };
    let name = o.get("name").and_then(Json::as_str).unwrap_or("");
    let mut pieces = Vec::new();
    let mut at = 0usize;
    match o.get("pieces").and_then(Json::as_arr) {
        Some(list) => {
            for p in list {
                let pair = p.as_arr().unwrap_or(&[]);
                let (Some(off), Some(len)) = (
                    pair.first().and_then(Json::as_usize),
                    pair.get(1).and_then(Json::as_usize),
                ) else {
                    return error("probe", "pieces are [offset, length] pairs");
                };
                let Some(b) = input.get(at..at + len) else {
                    return error("probe", "pieces longer than the input");
                };
                pieces.push((off as u64, b));
                at += len;
            }
        }
        None => pieces.push((0, input)),
    }
    let src = bmff::Src {
        size: size as u64,
        pieces,
    };
    match probe::probe(&src, name) {
        Err(bmff::Need(off, len)) => meta(format!("{{\"need\":[[{off},{len}]]}}")),
        Ok(f) => {
            let mtime = num(o, "mtime_ms").map(|m| m as i64);
            let zone = num(o, "zone")
                .unwrap_or(0.0)
                .clamp(-14.0 * 60.0, 14.0 * 60.0) as i16;
            let w = probe::decide(&f, name, mtime, zone);
            meta(probe::found_json(&f, w.as_ref(), &probe::out_ext(name, &f)))
        }
    }
}

fn op_hash(input: &[u8], o: &Json) -> Output {
    let id = num(o, "id").unwrap_or(0.0) as u64;
    let last = o.get("final").and_then(Json::as_bool).unwrap_or(true);
    let mut map = HASHERS.lock().unwrap_or_else(|e| e.into_inner());
    let h = map.entry(id).or_default();
    h.update(input);
    if !last {
        return meta(format!("{{\"id\":{id},\"size\":{}}}", h.len));
    }
    let (sha, crc, size) = map.remove(&id).unwrap().finish();
    meta(format!(
        "{{\"id\":{id},\"sha256\":\"{sha}\",\"crc32\":{crc},\"size\":{size}}}"
    ))
}

/// Parse a `When` object as [`When::to_json`] writes it.
pub fn parse_when(o: &Json) -> Option<When> {
    let at = DateTime::parse_display(o.get("at")?.as_str()?)?;
    let source = Source::parse(
        o.get("source")?.as_str()?,
        o.get("tag").and_then(Json::as_str),
    )?;
    let ms = num(o, "ms")
        .filter(|m| (0.0..1000.0).contains(m))
        .map(|m| m as u16);
    let offset = num(o, "offset")
        .filter(|m| m.abs() <= 14.0 * 60.0)
        .map(|m| m as i16);
    Some(When {
        at,
        ms,
        offset,
        source,
    })
}

/// Items and options of the `plan` operation.
pub fn parse_plan(o: &Json) -> Result<(Vec<Item>, Options), String> {
    let mut opts = Options::default();
    if let Some(f) = o.get("folders").and_then(Json::as_str) {
        opts.folders =
            Folders::parse(f).ok_or(format!("folders: '{f}' is not flat, year, month or day"))?;
    }
    if let Some(d) = o.get("identical").and_then(Json::as_str) {
        opts.one_of_identical = match d {
            "one" => true,
            "all" => false,
            _ => return Err(format!("identical: '{d}' is not one or all")),
        };
    }
    match o.get("near") {
        Some(Json::Null) => opts.near = None,
        Some(v) => {
            opts.near = Some(
                v.as_usize()
                    .filter(|n| *n <= 64)
                    .ok_or("near: 0..64 or null")? as u32,
            )
        }
        None => {}
    }
    let list = o
        .get("items")
        .and_then(Json::as_arr)
        .ok_or("items is required")?;
    let mut items = Vec::with_capacity(list.len());
    for (k, it) in list.iter().enumerate() {
        let path = it
            .get("path")
            .and_then(Json::as_str)
            .ok_or(format!("item {k}: path is required"))?;
        let kind = it
            .get("kind")
            .and_then(Json::as_str)
            .and_then(Kind::parse)
            .ok_or(format!("item {k}: kind"))?;
        let dhash = match it.get("dhash").and_then(Json::as_arr) {
            Some(a) if a.len() == 4 => {
                let mut h = [dhash::Bits::default(); 4];
                for (r, v) in a.iter().enumerate() {
                    h[r] = v
                        .as_str()
                        .and_then(dhash::parse_hex)
                        .ok_or(format!("item {k}: dhash"))?;
                }
                Some(h)
            }
            _ => None,
        };
        items.push(Item {
            path: path.to_string(),
            size: it.get("size").and_then(Json::as_usize).unwrap_or(0) as u64,
            sha256: it
                .get("sha256")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            kind,
            ext: it
                .get("ext")
                .and_then(Json::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| probe::extension(path)),
            when: it.get("when").and_then(parse_when),
            keep: it.get("keep").and_then(Json::as_bool),
            dhash,
            pixels: it.get("pixels").and_then(Json::as_usize).unwrap_or(0) as u64,
            camera: it.get("camera").and_then(Json::as_str).map(str::to_string),
        });
    }
    Ok((items, opts))
}

/// The plan as JSON: `{items: [{path, why, of?, identical?, near?, best?, paired?}], identical, near, counts}`.
pub fn plan_json(items: &[Item], p: &Plan) -> String {
    let mut s = String::from("{\"items\":[");
    for (i, x) in p.items.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"path\":");
        match &x.path {
            Some(v) => push_str(&mut s, v),
            None => s.push_str("null"),
        }
        s.push_str(",\"why\":");
        push_str(&mut s, x.why.name());
        if let Why::Identical(j) = x.why {
            s.push_str(&format!(",\"of\":{j}"));
        }
        if let Some(k) = x.identical {
            s.push_str(&format!(",\"identical\":{k}"));
        }
        if let Some(k) = x.near {
            s.push_str(&format!(",\"near\":{k},\"best\":{}", x.best));
        }
        if x.paired {
            s.push_str(",\"paired\":true");
        }
        s.push('}');
    }
    let sets = |v: &Vec<Vec<usize>>| {
        let inner: Vec<String> = v
            .iter()
            .map(|g| {
                format!(
                    "[{}]",
                    g.iter()
                        .map(|i| i.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                )
            })
            .collect();
        format!("[{}]", inner.join(","))
    };
    s.push_str("],\"identical\":");
    s.push_str(&sets(&p.identical));
    s.push_str(",\"near\":");
    s.push_str(&sets(&p.near));
    let copied = p.items.iter().filter(|x| x.path.is_some()).count();
    let identical = p
        .items
        .iter()
        .filter(|x| matches!(x.why, Why::Identical(_)))
        .count();
    let left = p.items.iter().filter(|x| x.why == Why::LeftOut).count();
    let other = p.items.iter().filter(|x| x.why == Why::NotMedia).count();
    let mut by_source: BTreeMap<&str, usize> = BTreeMap::new();
    for (it, x) in items.iter().zip(&p.items) {
        if x.path.is_some() {
            *by_source
                .entry(it.when.map_or("none", |w| w.source.name()))
                .or_default() += 1;
        }
    }
    let src: Vec<String> = by_source
        .iter()
        .map(|(k, v)| format!("\"{k}\":{v}"))
        .collect();
    s.push_str(&format!(
        ",\"counts\":{{\"copied\":{copied},\"identical\":{identical},\"left_out\":{left},\"not_media\":{other},\"by_source\":{{{}}}}}}}",
        src.join(",")
    ));
    s
}

/// `zip`: opts `{members: [{name, size, crc32, at?, unix?}], list_name?}`; `input`
/// is the list CSV (added as the last member when not empty). Returns the
/// records back to back (`data`) and their lengths (`meta.headers`, `meta.tail`).
fn op_zip(input: &[u8], o: &Json) -> Result<Output, String> {
    let list = o
        .get("members")
        .and_then(Json::as_arr)
        .ok_or("members is required")?;
    let mut z = zipplan::ZipPlan::new();
    let mut data = Vec::new();
    let mut lens = Vec::with_capacity(list.len());
    for (k, m) in list.iter().enumerate() {
        let name = m
            .get("name")
            .and_then(Json::as_str)
            .ok_or(format!("member {k}: name"))?;
        let size = m
            .get("size")
            .and_then(Json::as_usize)
            .ok_or(format!("member {k}: size"))? as u64;
        let crc = num(m, "crc32")
            .filter(|c| *c >= 0.0 && *c <= u32::MAX as f64)
            .ok_or(format!("member {k}: crc32"))? as u32;
        let local = m
            .get("at")
            .and_then(Json::as_str)
            .and_then(DateTime::parse_display);
        let unix = num(m, "unix").map(|u| u as i64);
        let h = z.add(&zipplan::Member {
            name: name.to_string(),
            size,
            crc,
            local,
            unix,
        })?;
        lens.push(h.len());
        data.extend(h);
    }
    let list_name = o
        .get("list_name")
        .and_then(Json::as_str)
        .unwrap_or("정리 목록.csv");
    let mut list_len = 0;
    if !input.is_empty() {
        let at = o
            .get("list_at")
            .and_then(Json::as_str)
            .and_then(DateTime::parse_display);
        let rec = z.add_inline(list_name, input, at, num(o, "list_unix").map(|u| u as i64))?;
        list_len = rec.len();
        data.extend(rec);
    }
    let tail = z.finish();
    let total: u64 = list
        .iter()
        .filter_map(|m| m.get("size").and_then(Json::as_usize))
        .map(|s| s as u64)
        .sum::<u64>()
        + data.len() as u64
        + tail.len() as u64;
    let tail_len = tail.len();
    data.extend(tail);
    let hl: Vec<String> = lens.iter().map(|l| l.to_string()).collect();
    Ok(Output {
        meta: format!(
            "{{\"headers\":[{}],\"list\":{list_len},\"tail\":{tail_len},\"total\":{total}}}",
            hl.join(",")
        ),
        data,
    })
}

/// The ZIP member for a planned copy: name, the capture time for its dates.
pub fn member(path: &str, size: u64, crc: u32, when: Option<&When>, zone: i16) -> zipplan::Member {
    zipplan::Member {
        name: path.to_string(),
        size,
        crc,
        local: when.map(|w| w.at),
        unix: when.map(|w| w.at.to_unix() - w.offset.unwrap_or(zone) as i64 * 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_in_chunks_equals_one_shot() {
        let d: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let one = run("hash", &d, br#"{"id":7}"#).meta;
        for (k, c) in d.chunks(30_000).enumerate() {
            let last = (k + 1) * 30_000 >= d.len();
            let r = run(
                "hash",
                c,
                format!("{{\"id\":9,\"final\":{last}}}").as_bytes(),
            );
            if last {
                assert_eq!(r.meta.replace("\"id\":9", "\"id\":7"), one);
            }
        }
        assert!(one.contains(&format!("\"crc32\":{}", zipkit::crc32::crc32(&d))));
        assert!(one.contains(&sha256::hex(&sha256::sha256(&d))));
    }

    #[test]
    fn errors_are_metadata() {
        assert!(run("nope", b"", b"{}").meta.contains("\"error\":\"op\""));
        assert!(
            run("probe", b"", b"{")
                .meta
                .contains("\"error\":\"options\"")
        );
        assert!(run("probe", b"", b"{}").meta.contains("size is required"));
        assert!(run("dhash", b"abc", b"{}").meta.contains("5184"));
        assert!(
            run("plan", b"", br#"{"items":[{"path":"a"}]}"#)
                .meta
                .contains("kind")
        );
        assert!(
            run(
                "zip",
                b"",
                br#"{"members":[{"name":"","size":1,"crc32":0}]}"#
            )
            .meta
            .contains("error")
        );
    }

    #[test]
    fn probe_asks_for_ranges() {
        let mut head = vec![0u8; 64];
        head[..8].copy_from_slice(&[0, 0, 0, 64, b'm', b'd', b'a', b't']);
        let r = run("probe", &head, br#"{"size":100000,"name":"a.mov"}"#);
        assert_eq!(r.meta, r#"{"need":[[64,8]]}"#);
    }
}
