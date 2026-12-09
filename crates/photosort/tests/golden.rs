//! The fixture album (apps/photosort/tests/fixtures/album, made by
//! research/photosort/make_fixtures.py) against apps/photosort/tests/golden.json:
//! every file's capture time and its source, every new name and folder under
//! each case's options, the identical and similar sets, and the ZIP of the
//! default case read back with zipkit. The web app's Node test holds the
//! WebAssembly build to the same file, and its browser test the page.
//!
//! `PHOTOSORT_BLESS=1 cargo test -p photosort --test golden` rewrites the
//! expectations in golden.json (review the diff).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use photosort::bmff::{Need, Src};
use photosort::json::{self, Json};
use photosort::plan::{self, Item};
use photosort::probe::{self, When};

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/photosort/tests")
}

/// `album/...` paths and bytes, in path order.
fn album() -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, rel: &str, out: &mut Vec<(String, Vec<u8>)>) {
        let mut e: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap())
            .collect();
        e.sort_by_key(|e| e.file_name());
        for e in e {
            let name = e.file_name().to_string_lossy().into_owned();
            let r = format!("{rel}/{name}");
            if e.file_type().unwrap().is_dir() {
                walk(&e.path(), &r, out);
            } else {
                out.push((r, std::fs::read(e.path()).unwrap()));
            }
        }
    }
    let mut v = Vec::new();
    walk(&tests_dir().join("fixtures/album"), "album", &mut v);
    v
}

fn golden() -> Json {
    json::parse(&std::fs::read_to_string(tests_dir().join("golden.json")).unwrap()).unwrap()
}

/// Probe the way the page does: the first `head` bytes, then each range asked for.
fn probe_by_ranges(d: &[u8], name: &str, head: usize) -> (probe::Found, usize) {
    let mut have: Vec<(u64, Vec<u8>)> = vec![(0, d[..head.min(d.len())].to_vec())];
    for round in 1..=16 {
        let src = Src {
            size: d.len() as u64,
            pieces: have.iter().map(|(o, b)| (*o, b.as_slice())).collect(),
        };
        match probe::probe(&src, name) {
            Ok(f) => return (f, round),
            Err(Need(o, l)) => have.push((o, d[o as usize..(o + l) as usize].to_vec())),
        }
    }
    panic!("{name}: more than 16 rounds")
}

fn mtime(g: &Json, path: &str) -> i64 {
    g.get("mtime_ms")
        .and_then(|m| m.get(path))
        .or_else(|| g.get("default_mtime_ms"))
        .and_then(Json::as_f64)
        .unwrap() as i64
}

struct Scanned {
    items: Vec<Item>,
    crc: Vec<u32>,
    whens: Vec<Option<When>>,
}

fn scan(g: &Json) -> Scanned {
    let zone = g.get("zone").and_then(Json::as_f64).unwrap() as i16;
    let mut items = Vec::new();
    let mut crc = Vec::new();
    let mut whens = Vec::new();
    for (path, d) in album() {
        let whole = probe::probe_all(&d, &path);
        let (ranged, _) = probe_by_ranges(&d, &path, 512);
        assert_eq!(
            whole, ranged,
            "{path}: reading by ranges differs from reading the whole file"
        );
        let when = probe::decide(&whole, &path, Some(mtime(g, &path)), zone);
        let thumb = tests_dir().join("thumbs").join(format!(
            "{}.gray",
            path["album/".len()..].replace('/', "__")
        ));
        let dhash = std::fs::read(&thumb)
            .ok()
            .map(|t| photosort::dhash::hashes(&t).unwrap());
        let mut h = photosort::Hasher::new();
        h.update(&d);
        let (sha, c, size) = h.finish();
        items.push(Item {
            path: path.clone(),
            size,
            sha256: sha,
            kind: whole.kind,
            ext: probe::out_ext(&path, &whole),
            when,
            keep: None,
            dhash,
            pixels: whole.width as u64 * whole.height as u64,
            camera: probe::camera_text(
                whole.camera.make.as_ref().or(whole.video.make.as_ref()),
                whole.camera.model.as_ref().or(whole.video.model.as_ref()),
            ),
        });
        crc.push(c);
        whens.push(when);
    }
    Scanned { items, crc, whens }
}

/// The ZIP of the default plan, built the way the CLI and the page do:
/// copies in new-path order, then the list. Returns (zip, order, plan, list).
fn default_zip(g: &Json, s: &Scanned) -> (Vec<u8>, Vec<usize>, plan::Plan, String) {
    let zone = g.get("zone").and_then(Json::as_f64).unwrap() as i16;
    let files = album();
    let p = plan::plan(&s.items, &plan::Options::default());
    let mut order: Vec<usize> = (0..s.items.len())
        .filter(|&i| p.items[i].path.is_some())
        .collect();
    order.sort_by(|&a, &b| p.items[a].path.cmp(&p.items[b].path));
    let mut z = photosort::zipplan::ZipPlan::new();
    let mut zip = Vec::new();
    for &i in &order {
        let m = photosort::member(
            p.items[i].path.as_ref().unwrap(),
            s.items[i].size,
            s.crc[i],
            s.whens[i].as_ref(),
            zone,
        );
        zip.extend(z.add(&m).unwrap());
        zip.extend_from_slice(&files[i].1);
    }
    let list = plan::manifest(&s.items, &p);
    zip.extend(
        z.add_inline("정리 목록.csv", list.as_bytes(), None, None)
            .unwrap(),
    );
    zip.extend(z.finish());
    (zip, order, p, list)
}

fn sets(items: &[Item], v: &[Vec<usize>]) -> Json {
    Json::Arr(
        v.iter()
            .map(|s| {
                Json::Arr(
                    s.iter()
                        .map(|&i| Json::Str(items[i].path.clone()))
                        .collect(),
                )
            })
            .collect(),
    )
}

fn write_json(v: &Json, ind: usize, out: &mut String) {
    let pad = |n: usize| "  ".repeat(n);
    match v {
        Json::Obj(m) if m.is_empty() => out.push_str("{}"),
        Json::Obj(m) => {
            out.push_str("{\n");
            for (k, (key, val)) in m.iter().enumerate() {
                out.push_str(&pad(ind + 1));
                json::push_str(out, key);
                out.push_str(": ");
                write_json(val, ind + 1, out);
                out.push_str(if k + 1 < m.len() { ",\n" } else { "\n" });
            }
            out.push_str(&pad(ind));
            out.push('}');
        }
        Json::Arr(a) if a.iter().all(|x| !matches!(x, Json::Arr(_) | Json::Obj(_))) => {
            out.push('[');
            for (k, x) in a.iter().enumerate() {
                if k > 0 {
                    out.push_str(", ");
                }
                write_json(x, ind, out);
            }
            out.push(']');
        }
        Json::Arr(a) => {
            out.push_str("[\n");
            for (k, x) in a.iter().enumerate() {
                out.push_str(&pad(ind + 1));
                write_json(x, ind + 1, out);
                out.push_str(if k + 1 < a.len() { ",\n" } else { "\n" });
            }
            out.push_str(&pad(ind));
            out.push(']');
        }
        Json::Str(s) => json::push_str(out, s),
        Json::Num(n) => out.push_str(&format!("{n}")),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Null => out.push_str("null"),
    }
}

#[test]
fn album_matches_golden() {
    let g = golden();
    let s = scan(&g);
    let bless = std::env::var_os("PHOTOSORT_BLESS").is_some();
    let mut out_cases = Vec::new();
    // capture times and their sources
    let times = Json::Obj(
        s.items
            .iter()
            .map(|it| {
                let v = match it.when {
                    Some(w) => Json::Str(format!("{} {}", w.at.display(), w.source.name())),
                    None => Json::Null,
                };
                (it.path.clone(), v)
            })
            .collect(),
    );
    if !bless {
        assert_eq!(&times, g.get("times").unwrap(), "capture times");
        let shas = g.get("sha256").unwrap();
        for it in &s.items {
            assert_eq!(
                shas.get(&it.path).and_then(Json::as_str),
                Some(it.sha256.as_str()),
                "{}",
                it.path
            );
        }
    }
    // the default plan's ZIP, which the WebAssembly build and the page must equal byte for byte
    let zip_sha = photosort::sha256::hex(&photosort::sha256::sha256(&default_zip(&g, &s).0));
    if !bless {
        assert_eq!(
            g.get("default_zip_sha256").and_then(Json::as_str),
            Some(zip_sha.as_str()),
            "default ZIP"
        );
    }
    for case in g.get("cases").and_then(Json::as_arr).unwrap() {
        let name = case.get("name").and_then(Json::as_str).unwrap();
        let mut o = Json::Obj(vec![("items".into(), Json::Arr(vec![]))]);
        if let (Json::Obj(m), Some(Json::Obj(c))) = (&mut o, case.get("opts")) {
            m.extend(c.iter().cloned());
        }
        let (_, opts) = photosort::parse_plan(&o).unwrap();
        let p = plan::plan(&s.items, &opts);
        let names = Json::Obj(
            s.items
                .iter()
                .zip(&p.items)
                .map(|(it, x)| {
                    (
                        it.path.clone(),
                        x.path.clone().map_or(Json::Null, Json::Str),
                    )
                })
                .collect(),
        );
        let ident = sets(&s.items, &p.identical);
        let near = sets(&s.items, &p.near);
        if bless {
            out_cases.push(Json::Obj(vec![
                ("name".into(), Json::Str(name.into())),
                ("opts".into(), case.get("opts").unwrap().clone()),
                ("names".into(), names),
                ("identical".into(), ident),
                ("near".into(), near),
            ]));
        } else {
            assert_eq!(&names, case.get("names").unwrap(), "case {name}: names");
            assert_eq!(
                &ident,
                case.get("identical").unwrap(),
                "case {name}: identical sets"
            );
            assert_eq!(
                &near,
                case.get("near").unwrap(),
                "case {name}: similar sets"
            );
        }
    }
    if bless {
        let mut m = match g {
            Json::Obj(m) => m,
            _ => unreachable!(),
        };
        m.retain(|(k, _)| {
            !matches!(
                k.as_str(),
                "times" | "sha256" | "cases" | "default_zip_sha256"
            )
        });
        m.push(("times".into(), times));
        m.push((
            "sha256".into(),
            Json::Obj(
                s.items
                    .iter()
                    .map(|it| (it.path.clone(), Json::Str(it.sha256.clone())))
                    .collect(),
            ),
        ));
        m.push(("cases".into(), Json::Arr(out_cases)));
        m.push(("default_zip_sha256".into(), Json::Str(zip_sha)));
        let mut text = String::new();
        write_json(&Json::Obj(m), 0, &mut text);
        text.push('\n');
        std::fs::write(tests_dir().join("golden.json"), text).unwrap();
        eprintln!("golden.json rewritten");
    }
}

#[test]
fn similar_sets_keep_their_margins() {
    // copies (re-saved, half size, turned, lying on the side) at least 2 bits
    // inside the default threshold; different photos at twice it or more
    let s = scan(&golden());
    let p = plan::plan(&s.items, &plan::Options::default());
    let with: Vec<usize> = (0..s.items.len())
        .filter(|&i| s.items[i].dhash.is_some())
        .collect();
    // an identical copy stands with the copy that represents its set
    let rep = |i: usize| p.items[i].identical.map_or(i, |k| p.identical[k][0]);
    let mut worst_in = 0;
    let mut best_out = 64;
    for (a, &i) in with.iter().enumerate() {
        for &j in &with[a + 1..] {
            let d = photosort::dhash::distance(
                s.items[i].dhash.as_ref().unwrap(),
                s.items[j].dhash.as_ref().unwrap(),
            );
            let same_content = s.items[i].sha256 == s.items[j].sha256;
            let (ni, nj) = (p.items[rep(i)].near, p.items[rep(j)].near);
            if same_content {
                assert_eq!(d, 0);
            } else if ni.is_some() && ni == nj {
                worst_in = worst_in.max(d);
            } else {
                best_out = best_out.min(d);
            }
        }
    }
    eprintln!(
        "similar copies within {worst_in} bits, different photos at least {best_out} bits apart"
    );
    assert!(
        worst_in + 2 <= plan::DEFAULT_NEAR,
        "a copy at {worst_in} bits"
    );
    assert!(
        best_out >= 2 * plan::DEFAULT_NEAR,
        "different photos only {best_out} bits apart"
    );
}

#[test]
fn zip_of_the_default_plan_reads_back() {
    let g = golden();
    let s = scan(&g);
    let zone = g.get("zone").and_then(Json::as_f64).unwrap() as i16;
    let files = album();
    let (zip, order, p, list) = default_zip(&g, &s);
    let a = zipkit::read::Archive::open(zip.as_slice()).unwrap();
    assert_eq!(a.entries.len(), order.len() + 1);
    for (e, &i) in a.entries.iter().zip(&order) {
        assert_eq!(e.name, p.items[i].path.as_ref().unwrap().as_bytes());
        assert_eq!(
            a.extract(zip.as_slice(), e, 1 << 24).unwrap(),
            files[i].1,
            "{}",
            s.items[i].path
        );
        let w = s.whens[i].unwrap();
        assert_eq!(
            e.mtime_unix().map(|u| u as i64),
            Some(w.at.to_unix() - w.offset.unwrap_or(zone) as i64 * 60)
        );
    }
    let csv = a
        .extract(zip.as_slice(), a.entries.last().unwrap(), 1 << 24)
        .unwrap();
    let csv = String::from_utf8(csv).unwrap();
    assert_eq!(csv.lines().count(), s.items.len() + 1);
    assert!(csv.contains("album/phone/IMG_0001.AAE,,"));
    // the engine's zip operation gives the same records
    let members: Vec<String> = order
        .iter()
        .map(|&i| {
            let m = photosort::member(
                p.items[i].path.as_ref().unwrap(),
                s.items[i].size,
                s.crc[i],
                s.whens[i].as_ref(),
                zone,
            );
            let mut j = String::from("{\"name\":");
            json::push_str(&mut j, &m.name);
            j.push_str(&format!(",\"size\":{},\"crc32\":{}", m.size, m.crc));
            if let Some(l) = m.local {
                j.push_str(&format!(",\"at\":\"{}\"", l.display()));
            }
            if let Some(u) = m.unix {
                j.push_str(&format!(",\"unix\":{u}"));
            }
            j.push('}');
            j
        })
        .collect();
    let r = photosort::run(
        "zip",
        list.as_bytes(),
        format!("{{\"members\":[{}]}}", members.join(",")).as_bytes(),
    );
    let meta = json::parse(&r.meta).unwrap();
    let heads: Vec<usize> = meta
        .get("headers")
        .unwrap()
        .as_arr()
        .unwrap()
        .iter()
        .map(|h| h.as_usize().unwrap())
        .collect();
    let mut rebuilt = Vec::new();
    let mut at = 0;
    for (k, &i) in order.iter().enumerate() {
        rebuilt.extend_from_slice(&r.data[at..at + heads[k]]);
        at += heads[k];
        rebuilt.extend_from_slice(&files[i].1);
    }
    rebuilt.extend_from_slice(&r.data[at..]);
    assert_eq!(rebuilt, zip, "the zip operation builds the same archive");
    assert_eq!(meta.get("total").and_then(Json::as_usize), Some(zip.len()));
}

#[test]
fn the_plan_does_not_depend_on_the_order_files_come_in() {
    // a folder drop and a file pick list files in different orders
    let s = scan(&golden());
    // path -> (new name, identical set, similar set)
    type Placement = (Option<String>, Vec<String>, Vec<String>);
    let by_path = |items: &[Item]| -> BTreeMap<String, Placement> {
        let p = plan::plan(items, &plan::Options::default());
        let set = |k: Option<usize>, v: &[Vec<usize>]| -> Vec<String> {
            k.map(|k| v[k].iter().map(|&i| items[i].path.clone()).collect())
                .unwrap_or_default()
        };
        items
            .iter()
            .zip(&p.items)
            .map(|(it, pl)| {
                (
                    it.path.clone(),
                    (
                        pl.path.clone(),
                        set(pl.identical, &p.identical),
                        set(pl.near, &p.near),
                    ),
                )
            })
            .collect()
    };
    let want = by_path(&s.items);
    let n = s.items.len();
    for step in [1, 5, 7, 11] {
        let mut shuffled: Vec<Item> = (0..n)
            .map(|i| s.items[(i * step + 3) % n].clone())
            .collect();
        if step == 1 {
            shuffled.reverse();
        }
        assert_eq!(by_path(&shuffled), want, "order {step}");
    }
}

#[test]
fn the_command_line_plans_the_album_the_same() {
    // modified times are the checkout's here, so files named by them are skipped
    let g = golden();
    let album = tests_dir().join("fixtures/album");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_photosort"))
        .args(["plan", "--json", "--zone", "+09:00"])
        .arg(&album)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let line = String::from_utf8(out.stdout).unwrap();
    let j = json::parse(line.trim()).unwrap();
    assert_eq!(j.get("ok"), Some(&Json::Bool(true)));
    let names = g.get("cases").and_then(Json::as_arr).unwrap()[0]
        .get("names")
        .unwrap();
    let times = g.get("times").unwrap();
    let mut checked = 0;
    for f in j.get("files").and_then(Json::as_arr).unwrap() {
        let from = f.get("from").and_then(Json::as_str).unwrap();
        let t = times.get(from).and_then(Json::as_str).unwrap();
        if t.ends_with(" modified") {
            continue;
        }
        let at = format!(
            "{} {}",
            f.get("at").and_then(Json::as_str).unwrap(),
            f.get("source").and_then(Json::as_str).unwrap()
        );
        assert_eq!(at, t, "{from}");
        assert_eq!(f.get("to"), names.get(from), "{from}");
        checked += 1;
    }
    assert_eq!(checked, 15);
    // a file that is not there: exit 2 and a message
    let bad = std::process::Command::new(env!("CARGO_BIN_EXE_photosort"))
        .args(["scan", "/nonexistent/photo.jpg"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(!bad.stderr.is_empty());
}
