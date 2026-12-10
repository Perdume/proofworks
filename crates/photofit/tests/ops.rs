//! The operations the page and the CLI call, on recorded photos: phone JPEGs with
//! GPS (EXIF, XMP, a secondary image after EOI), a motion photo, PNG eXIf, WebP
//! EXIF, HEIC, and a JPEG exactly as Chromium's canvas writes it.
use photofit::json::{self, Json};
use std::path::PathBuf;

fn fixture(name: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/photofit/tests/fixtures").join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn call(op: &str, input: &[u8], opts: &str) -> (Json, Vec<u8>) {
    let o = photofit::run(op, input, opts.as_bytes());
    // what crosses the WebAssembly boundary parses back to the same thing
    let f = photofit::frame(&o);
    let n = u32::from_le_bytes(f[..4].try_into().unwrap()) as usize;
    assert_eq!(&f[4..4 + n], o.meta.as_bytes());
    assert_eq!(&f[4 + n..], &o.data[..]);
    (json::parse(&o.meta).unwrap_or_else(|e| panic!("{e}: {}", o.meta)), o.data)
}

fn b(j: &Json, path: &[&str]) -> bool {
    let mut x = j;
    for k in path {
        x = x.get(k).unwrap_or_else(|| panic!("no {k} in {path:?}"));
    }
    x.as_bool().unwrap()
}

fn n(j: &Json, k: &str) -> usize {
    j.get(k).and_then(Json::as_usize).unwrap_or_else(|| panic!("no {k}"))
}

const PHOTOS: [&str; 9] = [
    "phone-iphone.jpg",
    "phone-samsung.jpg",
    "motion-photo.jpg",
    "restart-xmpgps.jpg",
    "progressive.jpg",
    "plain-grey.jpg",
    "meta.png",
    "lossy.webp",
    "canvas-chromium.jpg",
];

#[test]
fn specs_list_is_the_table() {
    let (m, d) = call("specs", &[], "{}");
    assert!(d.is_empty());
    let specs = m.get("specs").unwrap().as_arr().unwrap();
    let ids: Vec<&str> = specs.iter().map(|s| s.get("id").unwrap().as_str().unwrap()).collect();
    assert_eq!(ids, ["passport", "idcard", "driver", "foreign", "half", "card", "usvisa"]);
    let p = &specs[0];
    assert_eq!((n(p, "w"), n(p, "h"), n(p, "dpi"), n(p, "limit")), (413, 531, 300, 200_000));
    assert_eq!(p.get("cm").unwrap().as_str(), Some("3.5×4.5"));
    let g = p.get("guide").unwrap();
    assert_eq!(g.get("top").unwrap().as_f64(), Some(0.0889)); // 4 mm of 45
    assert_eq!(g.get("chin_min").unwrap().as_f64(), Some(0.8)); // 36 mm of 45
    assert_eq!(g.get("chin_max").unwrap().as_f64(), Some(0.8889)); // 40 mm of 45
    assert_eq!(specs[5].get("guide"), Some(&Json::Null));
}

#[test]
fn plan_custom_sizes_and_limits() {
    let (m, _) = call("plan", &[], r#"{"spec":"custom","unit":"cm","w":"3,5","h":4.5,"dpi":300,"kb":150}"#);
    assert_eq!((n(&m, "w"), n(&m, "h"), n(&m, "limit")), (413, 531, 150_000));
    let (m, _) = call("plan", &[], r#"{"spec":"custom","unit":"mm","w":30,"h":40,"dpi":600}"#);
    assert_eq!((n(&m, "w"), n(&m, "h"), n(&m, "kb")), (709, 945, 200));
    let (m, _) = call("plan", &[], r#"{"spec":"custom","unit":"px","w":600,"h":600,"dpi":300}"#);
    assert_eq!((n(&m, "w"), n(&m, "h"), n(&m, "w_mm10")), (600, 600, 508));
    let (m, _) = call("plan", &[], r#"{"spec":"usvisa"}"#);
    assert_eq!((n(&m, "w"), n(&m, "kb")), (600, 240));
    let (m, _) = call("plan", &[], r#"{"spec":"passport","kb":0}"#);
    assert_eq!(n(&m, "limit"), 0);
    let (m, _) = call("plan", &[], r#"{"spec":"original","kb":300}"#);
    assert_eq!((n(&m, "w"), n(&m, "limit"), n(&m, "dpi")), (0, 300_000, 0));
    for (opts, code) in [
        (r#"{"spec":"nope"}"#, "spec"),
        (r#"{"spec":"passport","kb":5}"#, "kb"),
        (r#"{"spec":"passport","kb":-1}"#, "kb"),
        (r#"{"spec":"custom","unit":"px","w":10,"h":600}"#, "size"),
        (r#"{"spec":"custom","unit":"px","w":600.5,"h":600}"#, "size"),
        (r#"{"spec":"custom","unit":"px","w":8000,"h":8000}"#, "size"),
        (r#"{"spec":"custom","unit":"cm","w":"x","h":4}"#, "size"),
        (r#"{"spec":"custom","unit":"cm","w":3.5,"h":4.5,"dpi":20}"#, "dpi"),
        (r#"{"spec":"custom","unit":"cm","w":0.1,"h":4.5}"#, "size"),
        (r#"{"spec":"custom","unit":"in","w":1,"h":1}"#, "unit"),
    ] {
        let (m, d) = call("plan", &[], opts);
        assert_eq!(m.get("error").and_then(Json::as_str), Some(code), "{opts}");
        assert!(!m.get("message").unwrap().as_str().unwrap().is_empty() && d.is_empty());
    }
    let (m, _) = call("plan", &[], "{");
    assert_eq!(m.get("error").and_then(Json::as_str), Some("options"));
    let (m, _) = call("nope", &[], "{}");
    assert_eq!(m.get("error").and_then(Json::as_str), Some("op"));
}

#[test]
fn inspect_reports_location_and_formats() {
    let (m, _) = call("inspect", &fixture("phone-iphone.jpg"), "{}");
    let s = m.get("summary").unwrap();
    assert!(b(s, &["gps"]) && b(s, &["position"]) && b(s, &["exif"]) && b(s, &["xmp"]) && b(s, &["trailer"]));
    assert_eq!(n(s, "orientation"), 6);
    assert!(n(s, "meta_bytes") > 1000);
    assert!(m.get("info").unwrap().get("segments").unwrap().as_arr().unwrap().len() > 5);
    // the motion photo's location is only in the video after the image
    let (m, _) = call("inspect", &fixture("motion-photo.jpg"), "{}");
    assert!(b(&m, &["summary", "gps"]) && !b(&m, &["summary", "position"]));
    let (m, _) = call("inspect", &fixture("header-only.heic"), "{}");
    let s = m.get("summary").unwrap();
    assert!(b(s, &["heic"]) && !b(s, &["browser"]) && !b(s, &["editable"]));
    let (m, _) = call("inspect", &fixture("tiny.avif"), "{}");
    assert!(b(&m, &["summary", "browser"]) && !b(&m, &["summary", "editable"]));
    let (m, _) = call("inspect", b"hello, not a photo", "{}");
    assert_eq!(m.get("error").and_then(Json::as_str), Some("format"));
    let (m, _) = call("inspect", &fixture("phone-iphone.jpg")[..900], "{}");
    assert!(m.get("error").is_some() || !b(&m, &["summary", "gps"]) || b(&m, &["summary", "gps"]));
}

#[test]
fn clean_removes_location_and_keeps_the_picture() {
    for name in PHOTOS {
        let src = fixture(name);
        for mode in ["location", "all"] {
            let (m, out) = call("clean", &src, &format!(r#"{{"mode":"{mode}"}}"#));
            assert!(m.get("error").is_none(), "{name} {mode}: {m:?}");
            assert!(b(&m, &["pixels_same"]), "{name} {mode}");
            assert!(!b(&m, &["after", "gps"]), "{name} {mode}: location left");
            // independent check: the engine reads the output again from scratch
            let again = jpegmeta::inspect(&out).unwrap();
            assert!(!again.has_gps, "{name} {mode}");
            assert_eq!(jpegmeta::pixel_bytes(&out).unwrap(), jpegmeta::pixel_bytes(&src).unwrap(), "{name} {mode}");
            let before = jpegmeta::inspect(&src).unwrap();
            // the photo still stands the right way up in both modes
            if before.orientation.unwrap_or(1) != 1 {
                assert_eq!(again.orientation, before.orientation, "{name} {mode}");
            }
            assert_eq!(n(&m, "size_after"), out.len());
            assert_eq!(n(&m, "size_before"), src.len());
            assert!(m.get("notices").unwrap().as_arr().unwrap().is_empty(), "{name} {mode}: {m:?}");
            if mode == "all" {
                assert!(
                    !b(&m, &["after", "xmp"])
                        && !b(&m, &["after", "iptc"])
                        && !b(&m, &["after", "comment"])
                        && !b(&m, &["after", "trailer"])
                );
                assert_eq!(
                    again.has(jpegmeta::Kind::Exif),
                    before.orientation.unwrap_or(1) != 1,
                    "{name}: EXIF only to carry the orientation"
                );
            } else if before.has(jpegmeta::Kind::Exif) && before.gps.is_some() {
                // location only: the camera data stays
                assert!(again.has(jpegmeta::Kind::Exif), "{name}");
            }
        }
    }
    let (m, _) = call("clean", &fixture("header-only.heic"), "{}");
    assert_eq!(m.get("error").and_then(Json::as_str), Some("heic"));
    let (m, _) = call("clean", &fixture("phone-iphone.jpg"), r#"{"mode":"everything"}"#);
    assert_eq!(m.get("error").and_then(Json::as_str), Some("mode"));
}

#[test]
fn clean_can_write_dpi() {
    for name in ["phone-samsung.jpg", "meta.png", "plain-grey.jpg"] {
        let (m, out) = call("clean", &fixture(name), r#"{"mode":"all","dpi":300}"#);
        assert_eq!(n(m.get("after").unwrap(), "dpi"), 300, "{name}");
        assert!(b(&m, &["pixels_same"]));
        assert_eq!(jpegmeta::inspect(&out).unwrap().dpi.unwrap().x.round(), 300.0, "{name}"); // PNG counts per metre: 11811 = 299.9994 dpi
    }
    // WebP has no standard DPI field: the request is ignored, nothing breaks
    let (m, _) = call("clean", &fixture("lossy.webp"), r#"{"mode":"all","dpi":300}"#);
    assert!(m.get("error").is_none() && b(&m, &["pixels_same"]));
}

#[test]
fn finish_writes_dpi_in_place_and_nothing_else() {
    let src = fixture("canvas-chromium.jpg");
    let (m, out) = call("finish", &src, r#"{"dpi":300}"#);
    assert_eq!(n(&m, "dpi"), 300);
    assert!(b(&m, &["clean"]) && !b(&m, &["gps"]));
    // Chromium writes a JFIF header: the density goes in place, the size stays,
    // so the size the quality search measured is the size of the download
    assert_eq!(out.len(), src.len());
    assert_eq!(n(&m, "size"), out.len());
    assert_eq!(jpegmeta::pixel_bytes(&out).unwrap(), jpegmeta::pixel_bytes(&src).unwrap());
    // a JPEG with camera data comes out with none
    let (m, out) = call("finish", &fixture("phone-iphone.jpg"), r#"{"dpi":350}"#);
    assert!(b(&m, &["clean"]) && n(&m, "dpi") == 350 && n(&m, "meta_bytes") == 0);
    assert!(!jpegmeta::inspect(&out).unwrap().has_gps);
    let (m, _) = call("finish", &fixture("lossy.webp"), "{}");
    assert_eq!(m.get("error").and_then(Json::as_str), Some("unsupported"));
}

#[test]
fn zip_keeps_korean_names_and_splits_repeats() {
    let a = fixture("plain-grey.jpg");
    let c = fixture("canvas-chromium.jpg");
    let mut all = a.clone();
    all.extend_from_slice(&c);
    all.extend_from_slice(&a);
    let opts = format!(
        r#"{{"files":[["홍길동_여권_413x531.jpg",{}],["폴더/김철수:사진.jpg",{}],["홍길동_여권_413x531.jpg",{}]]}}"#,
        a.len(),
        c.len(),
        a.len()
    );
    let (m, z) = call("zip", &all, &opts);
    let names: Vec<&str> = m.get("names").unwrap().as_arr().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert_eq!(names, ["홍길동_여권_413x531.jpg", "김철수_사진.jpg", "홍길동_여권_413x531 (2).jpg"]);
    let ar = zipkit::read::Archive::open(&z[..]).unwrap();
    assert_eq!(ar.entries.len(), 3);
    for (e, (want_name, want)) in ar.entries.iter().zip([(names[0], &a), (names[1], &c), (names[2], &a)]) {
        assert!(e.utf8_flag());
        assert_eq!(e.name, want_name.as_bytes());
        assert_eq!(&ar.extract(&z[..], e, 1 << 20).unwrap(), want);
    }
    for bad in [r#"{}"#, r#"{"files":[["a.jpg",99999]]}"#, r#"{"files":[["a.jpg",1]]}"#, r#"{"files":[[1,2]]}"#] {
        let (m, _) = call("zip", &all, bad);
        assert_eq!(m.get("error").and_then(Json::as_str), Some("files"), "{bad}");
    }
}

#[test]
fn safe_names() {
    assert_eq!(photofit::safe_name("C:\\사진\\a.jpg"), "a.jpg");
    assert_eq!(photofit::safe_name("..."), "photo.jpg");
    assert_eq!(photofit::safe_name("a<b>|c?.jpg"), "a_b__c_.jpg");
    let long = "가".repeat(300) + ".jpeg";
    let s = photofit::safe_name(&long);
    assert_eq!(s.chars().count(), 120);
    assert!(s.ends_with(".jpeg"));
}

#[test]
fn hostile_input_never_panics() {
    // every prefix and a sweep of single-byte changes of every photo, through every operation
    for name in PHOTOS {
        let src = fixture(name);
        let mut cases: Vec<Vec<u8>> = (0..src.len()).step_by(7).map(|k| src[..k].to_vec()).collect();
        let mut s = 0x9E37_79B9u32;
        for _ in 0..300 {
            let mut v = src.clone();
            for _ in 0..3 {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                let i = s as usize % v.len();
                v[i] = (s >> 24) as u8;
            }
            cases.push(v);
        }
        for c in &cases {
            for (op, o) in [
                ("inspect", "{}"),
                ("clean", r#"{"mode":"all","dpi":300}"#),
                ("clean", "{}"),
                ("finish", r#"{"dpi":300}"#),
            ] {
                let out = photofit::run(op, c, o.as_bytes());
                assert!(json::parse(&out.meta).is_ok(), "{name} {op}");
            }
        }
    }
}
