//! The shared cases (apps/stampcut/tests/cases.json): each fixture through the
//! pipeline gives exactly the committed expected PNG, whose IHDR size is the
//! millimetres at the DPI and whose pHYs is the DPI; the engine's mask scores
//! at least the recorded IoU against the true ink. `STAMPCUT_BLESS=1` rewrites
//! the expected PNGs (review the diff).
use stampcut::json::{self, Json};
use stampcut::{mm_to_px, png, run};

const APP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/stampcut/tests/");

fn cases() -> Json {
    json::parse(&std::fs::read_to_string(format!("{APP}cases.json")).unwrap()).unwrap()
}

fn with_size(opts: &Json, w: u32, h: u32) -> String {
    let mut o = match opts {
        Json::Obj(v) => v.clone(),
        _ => panic!("opts must be an object"),
    };
    o.push(("width".into(), Json::Num(w as f64)));
    o.push(("height".into(), Json::Num(h as f64)));
    let mut s = String::from("{");
    for (i, (k, v)) in o.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        json::push_str(&mut s, k);
        s.push(':');
        s.push_str(&match v {
            Json::Num(n) => format!("{n}"),
            Json::Bool(b) => b.to_string(),
            Json::Str(t) => {
                let mut q = String::new();
                json::push_str(&mut q, t);
                q
            }
            Json::Arr(a) => {
                format!("[{}]", a.iter().map(|x| format!("{}", x.as_f64().unwrap())).collect::<Vec<_>>().join(","))
            }
            _ => "null".into(),
        });
    }
    s.push('}');
    s
}

fn ihdr(p: &[u8]) -> (u32, u32) {
    (u32::from_be_bytes(p[16..20].try_into().unwrap()), u32::from_be_bytes(p[20..24].try_into().unwrap()))
}

fn phys(p: &[u8]) -> Option<(u32, u32, u8)> {
    let i = p.windows(4).position(|w| w == b"pHYs")?;
    let d = &p[i + 4..i + 13];
    Some((u32::from_be_bytes(d[0..4].try_into().unwrap()), u32::from_be_bytes(d[4..8].try_into().unwrap()), d[8]))
}

#[test]
fn expected_pngs() {
    let bless = std::env::var("STAMPCUT_BLESS").is_ok();
    let all = cases();
    let list = all.get("cases").unwrap().as_arr().unwrap();
    assert!(list.len() >= 6);
    for c in list {
        let name = c.get("name").unwrap().as_str().unwrap();
        let fixture = c.get("fixture").unwrap().as_str().unwrap();
        let opts = c.get("opts").unwrap();
        let img = png::decode(&std::fs::read(format!("{APP}fixtures/{fixture}")).unwrap()).unwrap();
        let r = run("export", &img.rgba, with_size(opts, img.width, img.height).as_bytes());
        assert!(!r.meta.contains("\"error\""), "{name}: {}", r.meta);
        // determinism
        assert_eq!(run("export", &img.rgba, with_size(opts, img.width, img.height).as_bytes()), r);
        let (w, h) = ihdr(&r.data);
        let dpi = opts.get("dpi").and_then(Json::as_f64).map(|d| d as u16);
        if let (Some(mm), Some(dpi)) = (opts.get("size_mm").and_then(Json::as_f64), dpi) {
            assert_eq!(w.max(h), mm_to_px(mm, dpi), "{name}: long side is {mm} mm at {dpi} DPI");
        }
        if let Some(dpi) = dpi {
            let ppm = (dpi as f64 / 0.0254).round() as u32;
            assert_eq!(phys(&r.data), Some((ppm, ppm, 1)), "{name}: pHYs");
            assert_eq!(png::dpi(&r.data).map(|d| d.round() as u16), Some(dpi));
        }
        let decoded = png::decode(&r.data).unwrap();
        assert_eq!((decoded.width, decoded.height), (w, h));
        let path = format!("{APP}expected/{name}.png");
        if bless {
            std::fs::create_dir_all(format!("{APP}expected")).unwrap();
            std::fs::write(&path, &r.data).unwrap();
        }
        let want = std::fs::read(&path).unwrap_or_else(|_| panic!("{path} missing: run with STAMPCUT_BLESS=1"));
        assert!(want == r.data, "{name}: output differs from {path}");
        println!("{name}: {w} x {h} px, {} B, {}", r.data.len(), r.meta);
    }
}

#[test]
fn iou_floors() {
    let all = cases();
    for c in all.get("iou").unwrap().as_arr().unwrap() {
        let fixture = c.get("fixture").unwrap().as_str().unwrap();
        let floor = c.get("floor").unwrap().as_f64().unwrap();
        let img = png::decode(&std::fs::read(format!("{APP}fixtures/{fixture}")).unwrap()).unwrap();
        let truth =
            png::decode(&std::fs::read(format!("{APP}fixtures/{}", fixture.replace(".png", ".truth.png"))).unwrap())
                .unwrap();
        let mut o = with_size(c.get("opts").unwrap(), img.width, img.height);
        o.insert_str(1, "\"trim\":false,");
        let r = run("preview", &img.rgba, o.as_bytes());
        assert!(!r.meta.contains("\"error\""), "{fixture}: {}", r.meta);
        let (mut i, mut u) = (0u64, 0u64);
        for (a, b) in r.data.chunks_exact(4).zip(truth.rgba.chunks_exact(4)) {
            let (p, q) = (a[3] >= 128, b[0] >= 128);
            i += (p && q) as u64;
            u += (p || q) as u64;
        }
        let iou = i as f64 / u as f64;
        println!("{fixture}: IoU {iou:.4} (floor {floor})");
        assert!(iou >= floor, "{fixture}: IoU {iou:.4} under {floor}");
    }
}
