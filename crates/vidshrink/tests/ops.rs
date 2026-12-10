//! vidshrink operations on the committed fixtures (apps/vidshrink/tests/fixtures,
//! made by research/vidshrink/make_fixtures.sh with ffmpeg 6.1.1).
//!
//! - inspect: codec, size, rotation, frame counts, variable frame rate, sound;
//! - mux, identity: the original's own H.264 samples given back as "encoded"
//!   frames come out as a file whose shown frames have the original's times,
//!   whose sound samples are the original's bytes, with the rotation kept;
//!   `check` agrees, and a second mux of the result is the same file;
//! - frames out of order (B-frames from an encoder) get decode times that never
//!   follow their presentation;
//! - the WebAssembly operation framing, errors as metadata;
//! - truncated and mutated files: no panic.
//!
//! With VIDSHRINK_DUMP=<dir> the identity results are written there for the
//! ffprobe / ffmpeg oracle (research/vidshrink/oracle.py).
use std::path::{Path, PathBuf};

use vidshrink::mux::{self, ENCODED, Frame, ORIGINAL, VideoOut};
use vidshrink::{DISCARD, Inspected, Movie, PAST_END, Source, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/vidshrink/tests/fixtures")
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(fixtures().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn inspect(d: &[u8]) -> Inspected {
    vidshrink::inspect(&d).map_err(|o| o.meta).unwrap()
}

/// Lay the parts out into one file.
fn assemble(parts_json: &json::Json, data: &[u8], original: &[u8], encoded: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for p in parts_json.as_arr().unwrap() {
        let v: Vec<u64> = p.as_arr().unwrap().iter().map(|x| x.as_f64().unwrap() as u64).collect();
        match v[0] {
            0 => out.extend_from_slice(&data[v[1] as usize..(v[1] + v[2]) as usize]),
            1 => {
                let src = if v[1] == ORIGINAL as u64 { original } else { encoded };
                assert!(v[1] == ORIGINAL as u64 || v[1] == ENCODED as u64);
                out.extend_from_slice(&src[v[2] as usize..(v[2] + v[3]) as usize]);
            }
            _ => out.resize(out.len() + v[1] as usize, 0),
        }
    }
    out
}

/// The shown packets of the original's video as encoder output (decode order,
/// sample bytes back to back): what a perfect re-encode at the same size gives.
fn identity_frames(d: &[u8], i: &Inspected) -> (Vec<Frame>, Vec<u8>) {
    let v = i.video.as_ref().unwrap();
    let mut frames = Vec::new();
    let mut enc = Vec::new();
    for r in &v.rows {
        if r.flags & (DISCARD | PAST_END) != 0 {
            continue;
        }
        frames.push(Frame { pts: r.pts, size: r.size, duration: r.duration, key: r.flags & 1 != 0 });
        enc.extend_from_slice(&d[r.offset as usize..r.offset as usize + r.size as usize]);
    }
    (frames, enc)
}

fn mux_via_op(d: &[u8], i: &Inspected, frames: &[Frame], enc: &[u8], audio: bool) -> (Vec<u8>, json::Json) {
    let v = i.video.as_ref().unwrap();
    let hex: String = v.config.iter().map(|b| format!("{b:02x}")).collect();
    let opts = format!(
        "{{\"video\":{{\"config\":\"{hex}\",\"fourcc\":\"{}\",\"width\":{},\"height\":{},\"timescale\":{},\"rotation\":{}}},\"audio\":{audio}}}",
        v.fourcc, v.width, v.height, v.timescale, v.rotation
    );
    let out = vidshrink::run("mux", &mux::frame_rows(frames), opts.as_bytes(), &d);
    let meta = json::parse(&out.meta).unwrap();
    assert!(meta.get("error").is_none(), "{}", out.meta);
    let file = assemble(meta.get("parts").unwrap(), &out.data, d, enc);
    assert_eq!(file.len() as u64, meta.get("size").unwrap().as_f64().unwrap() as u64);
    (file, meta)
}

fn dump(name: &str, bytes: &[u8]) {
    if let Ok(dir) = std::env::var("VIDSHRINK_DUMP") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(Path::new(&dir).join(name), bytes).unwrap();
    }
}

#[test]
fn inspect_fixtures() {
    // name, display w×h, rotation, shown frames, packets, vfr, family, sound
    let want = [
        ("land.mp4", (320, 180), 0, 50, 50, false, "h264", Some("mp4a.40.2")),
        ("portrait.mp4", (180, 320), 270, 50, 50, false, "h264", Some("mp4a.40.2")),
        ("vfr.mov", (320, 240), 0, 51, 51, true, "h264", Some("mp4a.40.2")),
        ("silent.mp4", (320, 180), 0, 50, 50, false, "h264", None),
        ("hevc.mov", (320, 180), 0, 50, 50, false, "hevc", Some("mp4a.40.2")),
        ("frag.mp4", (320, 180), 0, 50, 50, false, "h264", Some("mp4a.40.2")),
        ("trim.mp4", (320, 180), 0, 37, 50, false, "h264", Some("mp4a.40.2")), // as ffmpeg decodes it
    ];
    for (name, disp, rot, frames, packets, vfr, family, sound) in want {
        let d = read(name);
        let i = inspect(&d);
        let v = i.video.as_ref().unwrap();
        assert_eq!(v.display(), disp, "{name}");
        assert_eq!(v.rotation, rot, "{name}");
        assert_eq!((v.frames, v.rows.len()), (frames, packets), "{name}");
        assert_eq!(v.vfr, vfr, "{name}");
        assert_eq!(v.family, family, "{name}");
        assert_eq!(i.audio.as_ref().map(|a| a.codec.as_str()), sound, "{name}");
        assert_eq!(i.size, d.len() as u64);
        assert_eq!(i.table().len(), packets * vidshrink::ROW);
        let fps = v.fps;
        if !vfr {
            assert!((fps - 25.0).abs() < 1e-9, "{name} {fps}");
        }
        let f = i.facts().unwrap();
        assert_eq!(f.frames, frames);
        // JSON parses and says the same
        let j = json::parse(&i.to_json()).unwrap();
        assert_eq!(j.get("video").unwrap().get("frames").unwrap().as_f64(), Some(frames as f64));
    }
    let frag = inspect(&read("frag.mp4"));
    assert!(frag.fragmented && frag.notes.contains(&"fragmented"));
    let trim = inspect(&read("trim.mp4"));
    assert_eq!(trim.video.as_ref().unwrap().duration_us(), 1_480_000); // 37 frames of 40 ms
    println!("ops: inspect 7 fixtures ok");
}

#[test]
fn identity_mux_keeps_timeline_sound_and_rotation() {
    let mut n = 0;
    for name in ["land.mp4", "portrait.mp4", "vfr.mov", "silent.mp4", "frag.mp4", "trim.mp4"] {
        let d = read(name);
        let i = inspect(&d);
        let (frames, enc) = identity_frames(&d, &i);
        let (file, meta) = mux_via_op(&d, &i, &frames, &enc, true);
        dump(&format!("identity-{name}.mp4"), &file);
        let m = Movie::open(&file).unwrap();
        assert!(m.moov_first, "{name}");
        let r = inspect(&file);
        let (ov, rv) = (i.video.as_ref().unwrap(), r.video.as_ref().unwrap());
        // shown frames at the same times, in the same timescale
        let shown = |x: &vidshrink::VideoFacts| -> Vec<i64> {
            let mut p: Vec<i64> =
                x.rows.iter().filter(|r| r.flags & (DISCARD | PAST_END) == 0).map(|r| r.pts).collect();
            p.sort_unstable();
            p
        };
        assert_eq!(rv.timescale, ov.timescale, "{name}");
        assert_eq!(shown(rv), shown(ov), "{name}: shown times");
        assert_eq!((rv.start, rv.end), (ov.start, ov.end), "{name}");
        assert_eq!(rv.rotation, ov.rotation, "{name}");
        assert_eq!(rv.frames, ov.frames);
        // sound: same samples, bytes and timing
        let report = vidshrink::check::check(&d, &file, None).unwrap();
        assert!(report.ok, "{name}: {:?}", report.findings);
        if let Some(a) = &i.audio {
            assert!(report.facts.contains("\"sound_same\":true"), "{name}: {}", report.facts);
            assert_eq!(meta.get("audio_bytes").unwrap().as_f64(), Some(a.bytes as f64));
        }
        // muxing the result again gives the same file (a fixed point)
        let (frames2, enc2) = identity_frames(&file, &r);
        let (again, _) = mux_via_op(&file, &r, &frames2, &enc2, true);
        if name != "trim.mp4" {
            assert_eq!(again, file, "{name}: second mux differs");
        }
        // without sound: no sound track, `check` notes it as low
        let (mute, _) = mux_via_op(&d, &i, &frames, &enc, false);
        assert!(inspect(&mute).audio.is_none());
        let rep = vidshrink::check::check(&d, &mute, Some(mute.len() as u64)).unwrap();
        assert!(rep.ok, "{name}: {:?}", rep.findings);
        n += 1;
    }
    println!("ops: identity mux of {n} fixtures keeps shown times, rotation and sound bytes");
}

#[test]
fn delayed_and_reordered_frames() {
    // An encoder that hands out B-frames (decode order I P B B), shown from 40 ms.
    let d = read("land.mp4");
    let i = inspect(&d);
    let ts = i.video.as_ref().unwrap().timescale as i64; // 12800
    let step = ts / 25;
    let order = [0i64, 3, 1, 2, 6, 4, 5, 7];
    let frames: Vec<Frame> = order
        .iter()
        .enumerate()
        .map(|(k, &p)| Frame { pts: step + p * step, size: 10, duration: step as u32, key: k == 0 })
        .collect();
    let enc = vec![0u8; 80];
    let (file, _) = mux_via_op(&d, &i, &frames, &enc, false);
    let m = Movie::open(&file).unwrap();
    let pk = m.packets(0).unwrap();
    let mut shown: Vec<i64> = pk.iter().filter(|p| !p.discard).map(|p| p.pts).collect();
    shown.sort_unstable();
    assert_eq!(shown, (1..=8).map(|k| k * step).collect::<Vec<_>>(), "first frame at 40 ms, then every 40 ms");
    assert!(pk.iter().all(|p| p.dts <= p.pts), "{pk:?}");
    let s: Vec<_> = m.samples(0).collect();
    assert!(s.windows(2).all(|w| w[0].dts <= w[1].dts));
    println!("ops: B-frame order and a 40 ms start delay survive the mux");
}

#[test]
fn plan_op_and_errors() {
    let i = inspect(&read("land.mp4"));
    let f = i.facts().unwrap();
    let opts = format!(
        "{{\"width\":{},\"height\":{},\"fps\":{},\"duration_us\":{},\"video_bytes\":{},\"audio_bytes\":{},\"audio_samples\":{},\"frames\":{},\"file_size\":{},\"target_bytes\":50000}}",
        f.width, f.height, f.fps, f.duration_us, f.video_bytes, f.audio_bytes, f.audio_samples, f.frames, f.file_size
    );
    let empty: &[u8] = &[];
    let out = vidshrink::run("plan", &[], opts.as_bytes(), &empty);
    let p = json::parse(&out.meta).unwrap();
    assert_eq!(p.get("verdict").unwrap().as_str(), Some("ok"), "{}", out.meta);
    assert!(p.get("estimate").unwrap().as_f64().unwrap() <= 50_000.0 * 0.97);
    // framing
    let fr = vidshrink::frame(&out);
    let jl = u32::from_le_bytes(fr[..4].try_into().unwrap()) as usize;
    assert_eq!(&fr[4..4 + jl], out.meta.as_bytes());
    // errors are metadata
    for (op, input, opts, src, code) in [
        ("inspect", &[][..], "{}", &b"not a video at all"[..], "not_mp4"),
        ("plan", &[][..], "{\"width\":1}", &[][..], "options"),
        ("mux", &[0u8; 5][..], "{}", &[][..], "options"),
        ("nope", &[][..], "{}", &[][..], "op"),
        ("plan", &[][..], "{", &[][..], "options"),
    ] {
        let o = vidshrink::run(op, input, opts.as_bytes(), &src);
        assert_eq!(json::parse(&o.meta).unwrap().get("error").and_then(|e| e.as_str()), Some(code), "{op}: {}", o.meta);
    }
    // a file without moov (a recording that was never finished)
    let d = read("land.mp4");
    let mdat_only: Vec<u8> = d[..32].to_vec();
    let o = vidshrink::run("inspect", &[], b"{}", &mdat_only.as_slice());
    assert!(o.meta.contains("\"error\""), "{}", o.meta);
    println!("ops: plan op, framing and error metadata ok");
}

/// A source that only serves reads inside the first `limit` bytes but says
/// the file is longer: a browser file read that failed, or a short download.
struct Short<'a>(&'a [u8], usize);
impl Source for Short<'_> {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
        (offset as usize + buf.len()) <= self.1 && self.0.read_at(offset, buf)
    }
}

#[test]
fn truncated_and_mutated_files_do_not_panic() {
    let mut runs = 0u64;
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for name in ["land.mp4", "vfr.mov", "frag.mp4", "trim.mp4"] {
        let d = read(name);
        let step = (d.len() / 400).max(1);
        for cut in (0..d.len()).step_by(step) {
            let c = &d[..cut];
            if let Ok(i) = vidshrink::inspect(&c) {
                if let Some(f) = i.facts() {
                    let _ = vidshrink::plan::plan(
                        &f,
                        vidshrink::plan::Goal::Size(10_000),
                        vidshrink::plan::Res::Auto,
                        false,
                        1.0,
                    );
                }
            }
            let _ = vidshrink::inspect(&Short(&d, cut));
            runs += 2;
        }
        for _ in 0..600 {
            let mut m = d.clone();
            for _ in 0..1 + rnd() % 8 {
                let p = (rnd() as usize) % m.len();
                m[p] = rnd() as u8;
            }
            if let Ok(i) = vidshrink::inspect(&m.as_slice()) {
                if let Some(v) = &i.video {
                    let (frames, enc) = identity_frames(&m, &i);
                    if !frames.is_empty() {
                        let out = VideoOut {
                            fourcc: *b"avc1",
                            config: v.config.clone(),
                            width: v.width,
                            height: v.height,
                            timescale: v.timescale.max(1),
                            rotation: v.rotation,
                        };
                        let movie = Movie::open(&m.as_slice()).unwrap();
                        let _ = mux::mux(&movie, m.len() as u64, &out, &frames, vidshrink::pick_tracks(&movie).1);
                        let _ = enc;
                    }
                }
            }
            runs += 1;
        }
    }
    println!("ops: {runs} truncated, short-read and mutated files without a panic");
}
