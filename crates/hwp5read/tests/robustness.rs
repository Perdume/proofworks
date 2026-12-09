//! No input panics, hangs or allocates past the limits.
//!
//! HWP5READ_FUZZ sets the number of mutated files (default 20,000) and of random
//! record streams (default 20,000).

mod common;
use common::*;
use hwp5read::{Error, Options};
use std::time::Instant;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn iterations() -> usize {
    std::env::var("HWP5READ_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000)
}

fn sample_section() -> Vec<u8> {
    let mut w = W::default();
    para(&mut w, 0, &[T::C(2, b"secd"), T::S("머리 문단")], P::default());
    secd(&mut w, 1, 1);
    para(&mut w, 0, &[T::S("개요")], P { shape: 2, ..P::default() });
    para(&mut w, 0, &[T::S("번호")], P { shape: 5, ..P::default() });
    para(&mut w, 0, &[T::S("앞"), T::C(11, b"tbl "), T::S("뒤")], P::default());
    table(
        &mut w,
        1,
        2,
        2,
        &[C { row: 0, col: 0, rs: 1, cs: 2, paras: vec!["합침"] }, c(1, 0, &["a"]), c(1, 1, &["b", "c"])],
        Some(("캡션", 3)),
    );
    para(
        &mut w,
        0,
        &[T::C(16, b"head"), T::S("각주"), T::C(17, b"fn  "), T::C(11, b"gso "), T::C(11, b"gso ")],
        P::default(),
    );
    list_ctrl(&mut w, 1, b"head", 0, &["머리말"]);
    list_ctrl(&mut w, 1, b"fn  ", 0, &["각주 글"]);
    picture(&mut w, 1, 1, 100, 100, Some("그림"));
    text_box(&mut w, 1, &["상자"]);
    para(&mut w, 0, &[T::U(&[0xF53A, 0xD840, 0xDC00, 0xD800]), T::Tab, T::S("끝")], P { last: true, ..P::default() });
    w.b
}

#[test]
fn mutated_files_never_panic() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut bases = Vec::new();
    for compress in [false, true] {
        let m = streams(&Info::default(), &[sample_section()], 0, compress);
        bases.push(cfb(&m, 9));
    }
    let n = iterations();
    let t = Instant::now();
    let (mut ok, mut err) = (0usize, 0usize);
    for i in 0..n {
        let mut f = bases[i % 2].clone();
        match rng.below(4) {
            0 => {
                for _ in 0..1 + rng.below(8) {
                    let k = rng.below(f.len());
                    f[k] ^= 1 << rng.below(8);
                }
            }
            1 => {
                let k = rng.below(f.len());
                f.truncate(k);
            }
            2 => {
                for _ in 0..1 + rng.below(4) {
                    let k = rng.below(f.len());
                    f[k] = rng.next() as u8;
                }
            }
            _ => {
                // overwrite a 4-byte field with an extreme value
                let k = rng.below(f.len().saturating_sub(4));
                let v = [0u32, 1, 0xFFFF_FFFF, 0xFFFF_FFFE, 0x7FFF_FFFF, 0x1000][rng.below(6)];
                f[k..k + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
        match hwp5read::open_bytes(&f) {
            Ok(d) => {
                let _ = hwp5read::plain(&d);
                let _ = hwp5read::to_json(&d);
                ok += 1
            }
            Err(_) => err += 1,
        }
    }
    println!("robustness: {n} mutated files, {ok} read, {err} refused, no panic ({:.1?})", t.elapsed());
}

#[test]
fn random_record_streams_never_panic() {
    // Structured noise straight into a section: interesting tags, levels near the
    // previous one, data that is often a valid prefix of a real record.
    let tags = [66u16, 67, 68, 69, 71, 72, 74, 76, 77, 79, 84, 85, 88, 90, 95, 16, 0, 1023];
    let ids: [&[u8; 4]; 14] = [
        b"tbl ", b"gso ", b"secd", b"head", b"foot", b"fn  ", b"en  ", b"atno", b"tdut", b"tcps", b"nwno", b"eqed",
        b"tcmt", b"%hlk",
    ];
    let mut rng = Rng(42);
    let n = iterations();
    let t = Instant::now();
    let mut blocks = 0usize;
    for _ in 0..n {
        let mut w = W::default();
        let mut level: i32 = 0;
        for _ in 0..rng.below(60) {
            level = (level + rng.below(4) as i32 - 1).clamp(0, 12);
            let tag = tags[rng.below(tags.len())];
            let mut d: Vec<u8> = match tag {
                71 => id(ids[rng.below(ids.len())]).to_le_bytes().to_vec(),
                67 => {
                    let mut u = Vec::new();
                    for _ in 0..rng.below(40) {
                        let x: u16 = match rng.below(5) {
                            0 => rng.below(32) as u16,
                            1 => [11u16, 16, 17, 18, 23, 2, 3][rng.below(7)],
                            2 => 0xD800 + rng.below(0x800) as u16,
                            3 => 0xF53A,
                            _ => 0xAC00 + rng.below(100) as u16,
                        };
                        u.extend_from_slice(&x.to_le_bytes());
                        if rng.below(4) == 0 {
                            let v = id(ids[rng.below(ids.len())]);
                            u.extend_from_slice(&(v as u16).to_le_bytes());
                            u.extend_from_slice(&((v >> 16) as u16).to_le_bytes());
                        }
                    }
                    u
                }
                _ => Vec::new(),
            };
            for _ in 0..rng.below(90) {
                d.push(rng.next() as u8);
            }
            if rng.below(8) == 0 {
                d.extend_from_slice(&[0xFF; 8]);
            }
            w.rec(tag, level as u16, &d);
        }
        if rng.below(5) == 0 {
            w.b.extend_from_slice(&[0xFF, 0xFF, 0xFF]);
        }
        let mut info = Info::default();
        if rng.below(3) == 0 {
            info.numberings.push((0..rng.below(300)).map(|_| rng.next() as u8).collect());
            info.para_shapes.push(para_shape(
                rng.below(8) as u32,
                rng.below(4) as u32,
                rng.below(8) as u32,
                rng.below(5) as u16,
            ));
        }
        let m = streams(&info, &[w.b], 0, false);
        if let Ok(d) = read_map(&m) {
            blocks += d.blocks.len();
            let _ = hwp5read::plain(&d);
        }
    }
    println!("robustness: {n} random record streams, {blocks} blocks read, no panic ({:.1?})", t.elapsed());
}

#[test]
fn compression_bomb_is_capped() {
    // 32 MiB of zero bytes compress to about 32 KiB.
    let zeros = vec![0u8; 32 << 20];
    let mut m = streams(&Info::default(), &[sample_section()], 0, true);
    m.insert("BodyText/Section0".into(), zipkit::deflate::deflate(&zeros, 1));
    let f = |name: &str| m.get(name).map(|v| v.as_slice());
    let small = Options { max_stream: 1 << 20, ..Options::default() };
    assert_eq!(hwp5read::open_with(&f, &small).unwrap_err(), Error::TooLarge);
    let total = Options { max_total: 2 << 20, ..Options::default() };
    assert_eq!(hwp5read::open_with(&f, &total).unwrap_err(), Error::TooLarge);
    // Within the default limits the zeros are empty records and read as nothing.
    let d = hwp5read::open(&f).unwrap();
    assert!(d.blocks.is_empty());
    // A corrupt deflate stream is an error naming the stream; a cut one keeps what decoded.
    let mut bad = m.clone();
    bad.insert("BodyText/Section0".into(), vec![0xFF; 64]);
    assert!(matches!(read_map(&bad).unwrap_err(), Error::Inflate { .. }));
    let full = zipkit::deflate::deflate(&sample_section(), 6);
    bad.insert("BodyText/Section0".into(), full[..full.len() * 2 / 3].to_vec());
    let d = read_map(&bad).unwrap();
    assert!(d.warnings.iter().any(|w| w.code == "damaged"));
    println!("bomb: 32 MiB section refused at 1 MiB per stream and 2 MiB in all; cut streams keep their start");
}

#[test]
fn deep_nesting_stops() {
    // Tables nested 300 deep: a paragraph holding a table whose only cell holds the next.
    let depth = 300u16;
    let mut w = W::default();
    for k in 0..depth {
        let l = 2 * k;
        para(&mut w, l, &[T::S("층"), T::C(11, b"tbl ")], P { last: k > 0, ..P::default() });
        w.rec(71, l + 1, &common(b"tbl ", true, 100, 100, None));
        w.rec(77, l + 2, &table_rec(1, 1, &[1]));
        w.rec(72, l + 2, &cell_header(1, 0, 0, 1, 1));
    }
    para(&mut w, 2 * depth, &[T::S("바닥")], P { last: true, ..P::default() });
    let m = streams(&Info::default(), &[w.b], 0, false);
    let f = |name: &str| m.get(name).map(|v| v.as_slice());
    let d = hwp5read::open_with(&f, &Options { max_depth: 10_000, ..Options::default() }).unwrap();
    assert!(d.warnings.iter().any(|w| w.code == "deep_nesting"));
    assert_eq!(d.stats.tables, 64, "nesting is capped at 64 whatever the options say");
    println!("nesting: 300-deep tables read to depth 64 with a warning");
}

#[test]
fn linear_time_on_adversarial_paragraphs() {
    // One paragraph with 60,000 table controls in its text and 60,000 CTRL_HEADERs
    // of other ids: matching them must not be quadratic.
    let n = 60_000;
    let mut items = Vec::new();
    for _ in 0..n {
        items.push(T::C(11, b"tbl "));
    }
    let mut w = W::default();
    para(&mut w, 0, &items, P::default());
    for _ in 0..n {
        w.rec(71, 1, &id(b"bokm").to_le_bytes());
    }
    let m = streams(&Info::default(), &[w.b], 0, false);
    let t = Instant::now();
    read_map(&m).unwrap();
    let e = t.elapsed();
    assert!(e.as_secs_f64() < 2.0, "{e:?}");
    // 200,000 paragraphs in one section.
    let mut w = W::default();
    for k in 0..200_000 {
        text(&mut w, 0, if k % 2 == 0 { "가나다라마바사" } else { "" });
    }
    let m = streams(&Info::default(), &[w.b], 0, true);
    let t = Instant::now();
    let d = read_map(&m).unwrap();
    assert_eq!(d.blocks.len(), 200_000);
    println!("linear time: 60,000 unmatched controls in {e:.1?}, 200,000 paragraphs in {:.1?}", t.elapsed());
}

#[test]
fn damaged_containers_are_errors() {
    let m = streams(&Info::default(), &[sample_section()], 0, true);
    let good = cfb(&m, 9);
    // FAT chain pointing at itself.
    let mut f = good.clone();
    let dir0 = u32::from_le_bytes(f[48..52].try_into().unwrap()) as usize;
    let fat_at = 512 + 4 * dir0;
    f[fat_at..fat_at + 4].copy_from_slice(&(dir0 as u32).to_le_bytes());
    assert!(matches!(hwp5read::open_bytes(&f), Err(Error::Cfb(_))));
    // Directory sibling loop: the root's child is its own right sibling.
    let mut f = good.clone();
    let d = 512 * (dir0 + 1);
    let child = u32::from_le_bytes(f[d + 76..d + 80].try_into().unwrap()) as usize;
    let e = d + 128 * child;
    f[e + 72..e + 76].copy_from_slice(&(child as u32).to_le_bytes());
    assert!(matches!(hwp5read::open_bytes(&f), Err(Error::Cfb(_))));
    // Sector size other than 512 or 4096.
    let mut f = good.clone();
    f[30] = 10;
    assert!(matches!(hwp5read::open_bytes(&f), Err(Error::Cfb(_))));
    // Every prefix of the file.
    for k in (0..good.len()).step_by(97) {
        let _ = hwp5read::open_bytes(&good[..k]);
    }
    println!("cfb: loops, bad sector sizes and every 97th prefix refused without panic");
}
