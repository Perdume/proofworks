//! Shared by the integration tests: recorded fixtures, ffprobe tables, and a
//! way to turn muxer parts back into bytes.
#![allow(dead_code)]
use mp4kit::{Movie, Part};
use std::path::PathBuf;

/// tests/data/fixtures, or MP4KIT_FIXTURES (verify-full points it at fixtures rebuilt by today's ffmpeg).
pub fn dir() -> PathBuf {
    match std::env::var_os("MP4KIT_FIXTURES") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/fixtures"),
    }
}

/// Where tests leave files for the live ffprobe / ffmpeg oracle (MP4KIT_DUMP), if set.
pub fn dump(name: &str, bytes: &[u8]) {
    if let Some(d) = std::env::var_os("MP4KIT_DUMP") {
        let d = PathBuf::from(d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(name), bytes).unwrap();
    }
}

/// One `ffprobe -show_packets` row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub stream: usize,
    pub pts: i64,
    pub dts: i64,
    pub size: u32,
    pub pos: u64,
    pub key: bool,
    pub discard: bool,
}

pub struct Fixture {
    pub name: String,
    pub data: Vec<u8>,
    /// ffprobe's packets, grouped per stream in demuxer order.
    pub streams: Vec<Vec<Row>>,
}

pub fn fixtures() -> Vec<Fixture> {
    let mut names: Vec<String> = std::fs::read_dir(dir())
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .filter(|n| (n.ends_with(".mp4") || n.ends_with(".mov")) && n != "long.mp4")
        .collect();
    names.sort();
    assert!(names.len() >= 10, "fixtures missing in {:?}", dir());
    names
        .into_iter()
        .map(|n| {
            let data = std::fs::read(dir().join(&n)).unwrap();
            let stem = n.rsplit_once('.').unwrap().0;
            let tsv = std::fs::read_to_string(dir().join(format!("{stem}.packets"))).unwrap();
            let mut streams: Vec<Vec<Row>> = Vec::new();
            for l in tsv.lines().filter(|l| !l.is_empty()) {
                let c: Vec<&str> = l.split(',').collect();
                let r = Row {
                    stream: c[0].parse().unwrap(),
                    pts: c[1].parse().unwrap(),
                    dts: c[2].parse().unwrap(),
                    size: c[3].parse().unwrap(),
                    pos: c[4].parse().unwrap(),
                    key: c[5].starts_with('K'),
                    discard: c[5].as_bytes().get(1) == Some(&b'D'),
                };
                if streams.len() <= r.stream {
                    streams.resize(r.stream + 1, Vec::new());
                }
                streams[r.stream].push(r);
            }
            Fixture { name: n, data, streams }
        })
        .collect()
}

/// The engine's packets in the same shape as ffprobe's.
pub fn rows(m: &Movie) -> Vec<Vec<Row>> {
    (0..m.tracks().len())
        .map(|ti| {
            m.packets(ti)
                .unwrap()
                .into_iter()
                .map(|p| Row {
                    stream: ti,
                    pts: p.pts,
                    dts: p.dts,
                    size: p.size,
                    pos: p.offset,
                    key: p.key,
                    discard: p.discard,
                })
                .collect()
        })
        .collect()
}

/// Concatenate muxer parts, taking `Ref` bytes from `src` (source 0).
pub fn assemble(parts: &[Part], src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(mp4kit::parts_len(parts) as usize);
    for p in parts {
        match p {
            Part::Bytes(b) => out.extend_from_slice(b),
            Part::Ref { source, offset, len } => {
                assert_eq!(*source, 0);
                out.extend_from_slice(&src[*offset as usize..(*offset + *len) as usize]);
            }
            Part::Zeros(n) => out.resize(out.len() + *n as usize, 0),
        }
    }
    out
}

/// Top-level box types in order.
pub fn top_level(d: &[u8]) -> Vec<String> {
    let mut v = Vec::new();
    let mut p = 0usize;
    while p + 8 <= d.len() {
        let mut s = u32::from_be_bytes(d[p..p + 4].try_into().unwrap()) as u64;
        if s == 1 {
            s = u64::from_be_bytes(d[p + 8..p + 16].try_into().unwrap());
        }
        v.push(String::from_utf8_lossy(&d[p + 4..p + 8]).into_owned());
        if s < 8 {
            break;
        }
        p += s as usize;
    }
    v
}

/// One row of facts.tsv: what ffprobe says about a stream.
#[derive(Debug)]
pub struct Fact {
    pub name: String,
    pub stream: usize,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub rate: u32,
    pub channels: u16,
    pub rotation: i32,
    pub level: i32,
}

pub fn facts() -> Vec<Fact> {
    std::fs::read_to_string(dir().join("facts.tsv"))
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            Fact {
                name: c[0].into(),
                stream: c[1].parse().unwrap(),
                codec: c[2].into(),
                width: c[3].parse().unwrap(),
                height: c[4].parse().unwrap(),
                rate: c[5].parse().unwrap(),
                channels: c[6].parse().unwrap(),
                rotation: c[7].parse().unwrap(),
                level: c[8].parse().unwrap(),
            }
        })
        .collect()
}

/// Deterministic xorshift for the mutation tests.
pub struct Rng(pub u64);
impl Rng {
    pub fn step(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.step() % n }
    }
}
