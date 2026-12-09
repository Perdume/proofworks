//! Table sizes: one hour of video and audio, chunk offsets past 4 GiB, an
//! `mdat` over 4 GiB. Sample bytes are never materialised: the muxer gets
//! references, and the reader sees the head followed by a virtual tail.
mod common;
use common::Rng;
use mp4kit::{Kind, Movie, MuxOptions, Muxer, Part, Payload, SampleMeta, Source, TrackInfo};

/// The muxer head bytes, then `tail` bytes nobody reads.
struct Virtual {
    head: Vec<u8>,
    len: u64,
}

impl Source for Virtual {
    fn size(&self) -> u64 {
        self.len
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
        let end = offset + buf.len() as u64;
        if end > self.len {
            return false;
        }
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.head.get(offset as usize + i).copied().unwrap_or(0);
        }
        true
    }
}

fn head_of(parts: &[Part]) -> Vec<u8> {
    let mut h = Vec::new();
    for p in parts {
        match p {
            Part::Bytes(b) => h.extend_from_slice(b),
            _ => break,
        }
    }
    h
}

fn video_info() -> TrackInfo {
    let mut v = TrackInfo::new(Kind::Video, *b"avc1", vec![1, 0x64, 0, 0x1f, 0xff, 0xe0, 0], 12800);
    v.width = 1280;
    v.height = 720;
    v
}

fn audio_info() -> TrackInfo {
    let mut a = TrackInfo::new(Kind::Audio, *b"mp4a", vec![0x12, 0x10], 44100);
    a.sample_rate = 44100;
    a.channels = 2;
    a
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Pushed {
    dts: i64,
    cts: i64,
    size: u32,
    key: bool,
}

#[test]
fn one_hour_of_tables() {
    let t0 = std::time::Instant::now();
    let mut rng = Rng(0x5eed_1234_abcd_0001);
    let mut mux = Muxer::new(MuxOptions::default());
    let v = mux.add_track(&video_info()).unwrap();
    let a = mux.add_track(&audio_info()).unwrap();
    let mut pv = Vec::new();
    let mut pa = Vec::new();
    let mut src_off = 0u64;
    // 25 fps for an hour, GOP 250 with B-frame reordering (I P B B ...)
    for i in 0..90_000i64 {
        let key = i % 250 == 0;
        let reorder = if key { 1 } else { [2, 0, 0][(i % 3) as usize] };
        let p = Pushed { dts: i * 512, cts: i * 512 + reorder * 512, size: 50 + rng.below(4000) as u32, key };
        mux.push(
            v,
            SampleMeta { dts: p.dts, cts: p.cts, duration: 512, key },
            Payload::Ref { source: 0, offset: src_off, len: p.size },
        )
        .unwrap();
        src_off += p.size as u64;
        pv.push(p);
    }
    let n_audio = 3600 * 44100 / 1024 + 1;
    for i in 0..n_audio as i64 {
        let p = Pushed { dts: i * 1024, cts: i * 1024, size: 100 + rng.below(300) as u32, key: true };
        mux.push(
            a,
            SampleMeta { dts: p.dts, cts: p.cts, duration: 1024, key: true },
            Payload::Ref { source: 0, offset: src_off, len: p.size },
        )
        .unwrap();
        src_off += p.size as u64;
        pa.push(p);
    }
    let parts = mux.finish().unwrap();
    let total = mp4kit::parts_len(&parts);
    let head = head_of(&parts);
    let src = Virtual { head, len: total };
    let m = Movie::open(&src).unwrap();
    assert!(m.moov_first);
    for (ti, pushed) in [(0usize, &pv), (1, &pa)] {
        let got: Vec<Pushed> =
            m.samples(ti).map(|s| Pushed { dts: s.dts, cts: s.cts, size: s.size, key: s.key }).collect();
        assert_eq!(&got, pushed);
        // offsets: every sample inside the file, none overlapping
        let mut spans: Vec<(u64, u64)> = m.samples(ti).map(|s| (s.offset, s.offset + s.size as u64)).collect();
        spans.sort();
        assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0));
        assert!(spans.last().unwrap().1 <= total);
        let pk = m.packets(ti).unwrap();
        assert_eq!(pk.len(), pushed.len());
    }
    // the payload parts, in storage order, are exactly the pushed references
    let refs: u64 = parts.iter().map(|p| if let Part::Ref { len, .. } = p { *len } else { 0 }).sum();
    assert_eq!(refs, src_off);
    let samples = pv.len() + pa.len();
    println!(
        "large: one hour ({samples} samples, B-frames, 2 tracks) written and read back in {:.2} s, moov {} bytes",
        t0.elapsed().as_secs_f64(),
        src.head.len()
    );
}

#[test]
fn chunk_offsets_past_4_gib_use_co64() {
    let gap = 4_500_000_000u64;
    let mut mux = Muxer::new(MuxOptions { gap, ..MuxOptions::default() });
    let v = mux.add_track(&video_info()).unwrap();
    for i in 0..100i64 {
        mux.push(
            v,
            SampleMeta { dts: i * 512, cts: i * 512, duration: 512, key: i % 25 == 0 },
            Payload::Ref { source: 0, offset: i as u64 * 1000, len: 1000 },
        )
        .unwrap();
    }
    let parts = mux.finish().unwrap();
    assert!(matches!(parts[1], Part::Zeros(n) if n + 16 == gap));
    let total = mp4kit::parts_len(&parts);
    let head = head_of(&parts[..1]);
    assert!(head.windows(4).any(|w| w == b"co64"), "no co64 box");
    assert!(!head.windows(4).any(|w| w == b"stco"));
    // Build the reader view without allocating 4.5 GB: a source that serves
    // the parts lazily.
    struct Lazy<'a>(&'a [Part], u64);
    impl Source for Lazy<'_> {
        fn size(&self) -> u64 {
            self.1
        }
        fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
            let mut at = 0u64;
            for b in buf.iter_mut() {
                *b = 0;
            }
            for p in self.0 {
                let len = match p {
                    Part::Bytes(b) => b.len() as u64,
                    Part::Ref { len, .. } => *len,
                    Part::Zeros(n) => *n,
                };
                if let Part::Bytes(b) = p {
                    for (i, x) in buf.iter_mut().enumerate() {
                        let o = offset + i as u64;
                        if o >= at && o < at + len {
                            *x = b[(o - at) as usize];
                        }
                    }
                }
                at += len;
            }
            offset + buf.len() as u64 <= self.1
        }
    }
    let m = Movie::open(&Lazy(&parts, total)).unwrap();
    let s: Vec<_> = m.samples(0).collect();
    assert_eq!(s.len(), 100);
    let data_start = total - 100_000;
    assert!(data_start > u32::MAX as u64);
    for (i, x) in s.iter().enumerate() {
        assert_eq!(x.offset, data_start + i as u64 * 1000);
    }
    println!("large: offsets past 4 GiB written as co64 and read back ({} byte file, nothing allocated)", total);
}

#[test]
fn mdat_over_4_gib_gets_a_64_bit_header() {
    let mut mux = Muxer::new(MuxOptions::default());
    let a = mux.add_track(&audio_info()).unwrap();
    // five 1 GiB "samples" (references only)
    for i in 0..5i64 {
        mux.push(
            a,
            SampleMeta { dts: i * 1024, cts: i * 1024, duration: 1024, key: true },
            Payload::Ref { source: 0, offset: (i as u64) << 30, len: 1 << 30 },
        )
        .unwrap();
    }
    let parts = mux.finish().unwrap();
    let head = head_of(&parts);
    let n = head.len();
    assert_eq!(&head[n - 12..n - 8], b"mdat");
    assert_eq!(u32::from_be_bytes(head[n - 16..n - 12].try_into().unwrap()), 1);
    assert_eq!(u64::from_be_bytes(head[n - 8..].try_into().unwrap()), (5u64 << 30) + 16);
    assert!(head.windows(4).any(|w| w == b"co64"));
    // the five references come back merged into one range
    assert!(matches!(parts.last(), Some(Part::Ref { offset: 0, len, .. }) if *len == 5 << 30));
    let m = Movie::open(&Virtual { head: head.clone(), len: mp4kit::parts_len(&parts) }).unwrap();
    let s: Vec<_> = m.samples(0).collect();
    assert_eq!(s.len(), 5);
    assert_eq!(s[4].offset, n as u64 + (4u64 << 30));
    println!("large: a 5 GiB mdat gets a 64-bit size and co64 offsets");
}
