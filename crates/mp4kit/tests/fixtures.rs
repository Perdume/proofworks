//! The recorded fixtures (ffmpeg 6.1.1 and Chromium MediaRecorder output)
//! against what ffprobe read from them, and the faststart remux of each.
mod common;
use common::*;
use mp4kit::{Kind, Movie, MuxOptions, Muxer, Payload, SampleMeta, TrackInfo};

#[test]
fn packets_equal_ffprobe() {
    let mut packets = 0;
    let fx = fixtures();
    for f in &fx {
        let m = Movie::open(&f.data).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        let got = rows(&m);
        assert_eq!(got.len(), f.streams.len(), "{}: stream count", f.name);
        for (s, (g, want)) in got.iter().zip(&f.streams).enumerate() {
            assert_eq!(g.len(), want.len(), "{} stream {s}: packet count", f.name);
            for (i, (a, b)) in g.iter().zip(want).enumerate() {
                assert_eq!(a, b, "{} stream {s} packet {i}", f.name);
            }
            packets += g.len();
        }
    }
    println!("fixtures: {} files, {packets} packets equal ffprobe (pos, size, pts, dts, key, discard)", fx.len());
}

#[test]
fn facts_equal_ffprobe() {
    let facts = facts();
    for f in &facts {
        let data = std::fs::read(dir().join(&f.name)).unwrap();
        let m = Movie::open(&data).unwrap();
        let t = m.track(f.stream).unwrap();
        let ctx = format!("{} stream {}", f.name, f.stream);
        match f.codec.as_str() {
            "h264" => {
                assert!(t.codec.starts_with("avc1.") || t.codec.starts_with("avc3."), "{ctx}: {}", t.codec);
                assert_eq!(u8::from_str_radix(&t.codec[9..11], 16).unwrap() as i32, f.level, "{ctx}: level");
                assert_eq!(t.codec_config[3] as i32, f.level, "{ctx}: avcC level");
            }
            "hevc" => {
                assert!(t.codec.starts_with("hvc1."), "{ctx}: {}", t.codec);
                assert!(t.codec.contains(&format!(".L{}", f.level)), "{ctx}: {}", t.codec);
            }
            "aac" => {
                assert_eq!(t.codec, "mp4a.40.2", "{ctx}");
                assert_eq!(t.sample_rate, f.rate, "{ctx}");
                assert_eq!(t.channels, f.channels, "{ctx}");
            }
            "opus" => {
                assert_eq!(t.codec, "opus", "{ctx}");
                assert_eq!(t.sample_rate, f.rate, "{ctx}");
                assert_eq!(t.channels, f.channels, "{ctx}");
            }
            c => panic!("{ctx}: unexpected codec {c}"),
        }
        if f.width > 0 {
            assert_eq!(t.kind, Kind::Video, "{ctx}");
            assert_eq!((t.width, t.height), (f.width, f.height), "{ctx}");
        } else {
            assert_eq!(t.kind, Kind::Audio, "{ctx}");
        }
        // ffprobe prints the counter-clockwise angle; TrackInfo has the clockwise turn
        assert_eq!(t.rotation as i32, (360 - f.rotation).rem_euclid(360), "{ctx}: rotation");
    }
    println!("fixtures: {} stream facts equal ffprobe (codec, level, size, rate, channels, rotation)", facts.len());
}

/// Remux every track of `m` with the bytes taken from the source.
fn remux(m: &Movie, data: &[u8]) -> Vec<u8> {
    let mut mux = Muxer::new(MuxOptions { timescale: m.timescale, ..MuxOptions::default() });
    for (ti, t) in m.tracks().iter().enumerate() {
        let id = mux.add_track(t).unwrap();
        for s in m.samples(ti) {
            let meta = SampleMeta { dts: s.dts, cts: s.cts, duration: s.duration, key: s.key };
            mux.push(id, meta, Payload::Ref { source: 0, offset: s.offset, len: s.size }).unwrap();
        }
    }
    assemble(&mux.finish().unwrap(), data)
}

#[test]
fn remux_keeps_every_sample_and_timestamp() {
    let fx = fixtures();
    for f in &fx {
        let m = Movie::open(&f.data).unwrap();
        let out = remux(&m, &f.data);
        assert_eq!(top_level(&out), ["ftyp", "moov", "mdat"], "{}", f.name);
        let r = Movie::open(&out).unwrap();
        assert!(r.moov_first && !r.fragmented);
        assert_eq!(r.tracks().len(), m.tracks().len());
        for ti in 0..m.tracks().len() {
            let (a, b) = (m.track(ti).unwrap(), r.track(ti).unwrap());
            let ctx = format!("{} track {ti}", f.name);
            assert_eq!(
                (&a.codec, &a.codec_config, a.width, a.height),
                (&b.codec, &b.codec_config, b.width, b.height),
                "{ctx}"
            );
            assert_eq!(
                (a.matrix, a.rotation, a.language, a.sample_rate, a.channels),
                (b.matrix, b.rotation, b.language, b.sample_rate, b.channels),
                "{ctx}"
            );
            let sa: Vec<_> = m.samples(ti).collect();
            let sb: Vec<_> = r.samples(ti).collect();
            assert_eq!(sa.len(), sb.len(), "{ctx}");
            let d0 = sa[0].dts;
            for (i, (x, y)) in sa.iter().zip(&sb).enumerate() {
                assert_eq!((x.size, x.dts - d0, x.cts - d0, x.key), (y.size, y.dts, y.cts, y.key), "{ctx}");
                // a fragment's sample may end before the next fragment starts; the
                // progressive table runs each sample to the next decoding time
                let dur = sa.get(i + 1).map_or(x.duration, |n| (n.dts - x.dts) as u32);
                assert_eq!(y.duration, dur, "{ctx}");
                let (xo, yo) = (x.offset as usize, y.offset as usize);
                assert_eq!(&f.data[xo..xo + x.size as usize], &out[yo..yo + y.size as usize], "{ctx}: sample bytes");
            }
            // the presentation timeline survives the trip
            let pa = m.packets(ti).unwrap();
            let pb = r.packets(ti).unwrap();
            assert_eq!(pa.len(), pb.len(), "{ctx}");
            for (x, y) in pa.iter().zip(&pb) {
                let flags = if m.fragmented { (x.key, false) } else { (x.key, x.discard) };
                let flags_b = if m.fragmented { (y.key, false) } else { (y.key, y.discard) };
                assert_eq!((x.size, x.pts, x.dts, flags), (y.size, y.pts, y.dts, flags_b), "{ctx}");
            }
        }
        // a second remux changes nothing
        assert_eq!(remux(&r, &out), out, "{}: remux is not a fixed point", f.name);
        dump(&format!("{}.remux.mp4", f.name), &out);
    }
    println!(
        "fixtures: {} files remuxed (faststart), samples, bytes and timelines kept, remux a fixed point",
        fx.len()
    );
}

#[test]
fn new_h264_track_like_webcodecs() {
    // A video track built the way an app hands over WebCodecs output:
    // microsecond timestamps, the avcC from decoderConfig.description, owned bytes.
    let f = fixtures().into_iter().find(|f| f.name == "h264-nob-aac.mp4").unwrap();
    let m = Movie::open(&f.data).unwrap();
    let src = m.track(0).unwrap();
    let mut v = TrackInfo::new(Kind::Video, *b"avc1", src.codec_config.clone(), 1_000_000);
    v.width = src.width;
    v.height = src.height;
    let v = v.with_rotation(90);
    assert_eq!(v.codec, src.codec);
    let mut mux = Muxer::new(MuxOptions::default());
    let vid = mux.add_track(&v).unwrap();
    let aid = mux.add_track(m.track(1).unwrap()).unwrap();
    for s in m.samples(0) {
        let us = s.dts * 1_000_000 / src.timescale as i64;
        let meta = SampleMeta { dts: us, cts: us, duration: 40_000, key: s.key };
        let bytes = f.data[s.offset as usize..(s.offset + s.size as u64) as usize].to_vec();
        mux.push(vid, meta, Payload::Bytes(bytes)).unwrap();
    }
    for s in m.samples(1) {
        let meta = SampleMeta { dts: s.dts, cts: s.cts, duration: s.duration, key: s.key };
        mux.push(aid, meta, Payload::Ref { source: 0, offset: s.offset, len: s.size }).unwrap();
    }
    let out = assemble(&mux.finish().unwrap(), &f.data);
    let r = Movie::open(&out).unwrap();
    let t = r.track(0).unwrap();
    assert_eq!(
        (t.codec.as_str(), t.width, t.height, t.rotation, t.timescale),
        (src.codec.as_str(), 64, 48, 90, 1_000_000)
    );
    assert_eq!(r.samples(0).count(), m.samples(0).count());
    assert_eq!(r.track(1).unwrap().edits, m.track(1).unwrap().edits);
    dump("webcodecs-like.mp4", &out);
    println!(
        "fixtures: H.264 track from a configuration record (µs timescale, rotation 90) plus copied AAC written and read back"
    );
}
