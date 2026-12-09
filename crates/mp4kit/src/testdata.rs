//! Tiny files built in memory for doc tests and unit tests.

use crate::{Kind, MuxOptions, Muxer, Part, Payload, SampleMeta, TrackInfo};
use alloc::vec;
use alloc::vec::Vec;

/// A 3-frame H.264 track (High profile, level 1.0; the frame bytes are
/// placeholders, not decodable) and 4 AAC packets, muxed by this crate.
pub fn tiny_mp4() -> Vec<u8> {
    let avcc = vec![1, 0x64, 0x00, 0x0a, 0xff, 0xe0, 0x00];
    let mut v = TrackInfo::new(Kind::Video, *b"avc1", avcc, 12800);
    v.width = 64;
    v.height = 48;
    let mut a = TrackInfo::new(Kind::Audio, *b"mp4a", vec![0x12, 0x10], 44100);
    a.sample_rate = 44100;
    a.channels = 2;
    let mut m = Muxer::new(MuxOptions::default());
    let vi = m.add_track(&v).unwrap();
    let ai = m.add_track(&a).unwrap();
    for i in 0..3i64 {
        let meta = SampleMeta { dts: i * 512, cts: i * 512, duration: 512, key: i == 0 };
        m.push(vi, meta, Payload::Bytes(vec![0x65 + i as u8; 20 + i as usize])).unwrap();
    }
    for i in 0..4i64 {
        let meta = SampleMeta { dts: i * 1024, cts: i * 1024, duration: 1024, key: true };
        m.push(ai, meta, Payload::Bytes(vec![0x21; 9])).unwrap();
    }
    let mut out = Vec::new();
    for p in m.finish().unwrap() {
        if let Part::Bytes(b) = p {
            out.extend_from_slice(&b);
        }
    }
    out
}
