//! Stream filters: the engine's own inflate against zipkit's independent one
//! on zipkit's deflate output at every level, and round trips of LZW,
//! ASCII85, ASCIIHex, RunLength and the predictors through small encoders
//! written here.
use pdfpages::filters::{self, FilterError, Predictor};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Text-like, run-like and random buffers of many sizes.
fn corpus() -> Vec<Vec<u8>> {
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let mut v = vec![Vec::new(), vec![0], b"BT /F1 12 Tf (Hello) Tj ET".to_vec()];
    for &n in &[
        1usize, 2, 3, 100, 258, 259, 1000, 32768, 32769, 70_000, 300_000,
    ] {
        let words: [&[u8]; 6] = [
            b"BT ",
            b"/F1 ",
            b"12 Tf ",
            b"(text) Tj ",
            b"ET\n",
            b"0 0 1 rg ",
        ];
        let mut t = Vec::new();
        while t.len() < n {
            t.extend_from_slice(words[r.below(6)]);
        }
        t.truncate(n);
        v.push(t);
        v.push((0..n).map(|_| r.next() as u8).collect());
        v.push((0..n).map(|i| ((i / 97) % 7) as u8).collect());
    }
    v
}

#[test]
fn inflate_agrees_with_zipkit() {
    let mut n = 0;
    let mut bytes = 0;
    for data in corpus() {
        for level in 0..=9u8 {
            let raw = zipkit::deflate::deflate(&data, level);
            let (mine, err) = filters::inflate_raw(&raw, usize::MAX);
            assert_eq!(err, None, "level {level} len {}", data.len());
            assert_eq!(mine, data);
            assert_eq!(zipkit::inflate::inflate(&raw, usize::MAX).unwrap(), mine);
            // zlib framing, as PDF writes it
            let mut z = vec![0x78, 0x9c];
            z.extend_from_slice(&raw);
            z.extend_from_slice(&adler(&data).to_be_bytes());
            assert_eq!(filters::inflate(&z, usize::MAX).0, data);
            // the limit holds
            if data.len() > 10 {
                let (cut, e) = filters::inflate_raw(&raw, data.len() / 2);
                assert_eq!(e, Some(FilterError::TooLarge));
                assert!(cut.len() <= data.len() / 2);
                assert_eq!(cut, data[..cut.len()]);
            }
            // every truncation: a prefix of the data and an error, never a panic
            if data.len() <= 1000 && level % 3 == 0 {
                for k in 0..raw.len() {
                    let (part, e) = filters::inflate_raw(&raw[..k], usize::MAX);
                    assert!(e.is_some(), "a cut stream must report it");
                    assert_eq!(part, data[..part.len()]);
                }
            }
            n += 1;
            bytes += data.len();
        }
    }
    println!(
        "filters: inflate = zipkit's inflate on {n} zipkit deflate streams (levels 0-9, {bytes} bytes)"
    );
}

fn adler(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &c in d {
        a = (a + c as u32) % 65521;
        b = (b + a) % 65521;
    }
    b << 16 | a
}

fn lzw_encode(data: &[u8], early: bool) -> Vec<u8> {
    use std::collections::HashMap;
    let mut codes: Vec<(u32, u32)> = Vec::new();
    let mut width = 9u32;
    let mut table: HashMap<Vec<u8>, u32> = (0..256u32).map(|i| (vec![i as u8], i)).collect();
    let mut next = 258u32;
    codes.push((256, width));
    let mut w: Vec<u8> = Vec::new();
    for &c in data {
        let mut wc = w.clone();
        wc.push(c);
        if table.contains_key(&wc) {
            w = wc;
            continue;
        }
        codes.push((table[&w], width));
        if next < 4096 {
            table.insert(wc, next);
            next += 1;
            if next + early as u32 > (1 << width) && width < 12 {
                width += 1;
            }
        } else {
            // table full: clear, as writers do
            codes.push((256, width));
            table = (0..256u32).map(|i| (vec![i as u8], i)).collect();
            next = 258;
            width = 9;
        }
        w = vec![c];
    }
    if !w.is_empty() {
        codes.push((table[&w], width));
    }
    codes.push((257, width));
    let (mut acc, mut n, mut out) = (0u64, 0u32, Vec::new());
    for (c, wd) in codes {
        acc = (acc << wd) | c as u64;
        n += wd;
        while n >= 8 {
            out.push((acc >> (n - 8)) as u8);
            n -= 8;
        }
    }
    if n > 0 {
        out.push((acc << (8 - n)) as u8);
    }
    out
}

#[test]
fn lzw_ascii_runlength_round_trips() {
    let mut n = 0;
    for data in corpus().into_iter().filter(|d| d.len() <= 70_000) {
        for early in [true, false] {
            let enc = lzw_encode(&data, early);
            let (dec, e) = filters::lzw(&enc, early, usize::MAX);
            assert_eq!(e, None);
            assert_eq!(dec, data, "lzw early={early} len {}", data.len());
        }
        // ASCII85 with z groups and a partial last group
        let mut a85 = Vec::new();
        for ch in data.chunks(4) {
            if ch == [0, 0, 0, 0] {
                a85.push(b'z');
                continue;
            }
            let mut g = [0u8; 4];
            g[..ch.len()].copy_from_slice(ch);
            let mut v = u32::from_be_bytes(g) as u64;
            let mut d = [0u8; 5];
            for k in (0..5).rev() {
                d[k] = (v % 85) as u8 + b'!';
                v /= 85;
            }
            a85.extend_from_slice(&d[..ch.len() + 1]);
            if a85.len() % 70 == 0 {
                a85.push(b'\n');
            }
        }
        a85.extend_from_slice(b"~>");
        assert_eq!(filters::ascii85(&a85, usize::MAX), (data.clone(), None));
        // ASCIIHex with whitespace and an odd final digit
        let mut hex: Vec<u8> = data
            .iter()
            .flat_map(|b| format!("{b:02x} ").into_bytes())
            .collect();
        hex.push(b'>');
        assert_eq!(filters::ascii_hex(&hex, usize::MAX), (data.clone(), None));
        // RunLength: runs and literals
        let mut rl = Vec::new();
        let mut i = 0;
        while i < data.len() {
            let mut j = i;
            while j < data.len() && j - i < 128 && data[j] == data[i] {
                j += 1;
            }
            if j - i >= 2 {
                rl.push((257 - (j - i)) as u8);
                rl.push(data[i]);
            } else {
                let end = (i + 128).min(data.len());
                let mut k = i + 1;
                while k < end && !(k + 1 < data.len() && data[k + 1] == data[k]) {
                    k += 1;
                }
                rl.push((k - i - 1) as u8);
                rl.extend_from_slice(&data[i..k]);
                j = k;
            }
            i = j;
        }
        rl.push(128);
        assert_eq!(filters::run_length(&rl, usize::MAX), (data.clone(), None));
        n += 1;
    }
    assert_eq!(filters::ascii_hex(b"414>", 99), (b"A@".to_vec(), None));
    assert_eq!(
        filters::ascii85(b"<~87cURD]i,\"Ebo80~>", 99).0,
        b"Hello World!"
    );
    assert_eq!(filters::ascii85(b"!", 99).1, Some(FilterError::Corrupt));
    assert_eq!(
        filters::ascii85(b"s8W-\"~>", 99).1,
        Some(FilterError::Corrupt)
    ); // > 2^32-1
    println!(
        "filters: LZW (both EarlyChange values), ASCII85, ASCIIHex and RunLength round trips on {n} buffers"
    );
}

#[test]
fn predictor_round_trips() {
    let mut r = Rng(7);
    let mut n = 0;
    for &(colors, bpc) in &[
        (1i64, 8i64),
        (3, 8),
        (4, 8),
        (1, 16),
        (3, 16),
        (1, 1),
        (1, 2),
        (1, 4),
        (2, 4),
    ] {
        for &columns in &[1i64, 2, 7, 33] {
            let row = ((colors * bpc * columns + 7) / 8) as usize;
            let bpp = (((colors * bpc) + 7) / 8).max(1) as usize;
            let rows = 9;
            let img: Vec<u8> = (0..row * rows).map(|_| r.next() as u8 & 0xF7).collect();
            // PNG: each row with a random filter type 0-4
            let mut enc = Vec::new();
            let mut prev = vec![0u8; row];
            for y in 0..rows {
                let cur = &img[y * row..(y + 1) * row];
                let ft = r.below(5) as u8;
                enc.push(ft);
                for i in 0..row {
                    let a = if i >= bpp { cur[i - bpp] } else { 0 };
                    let b = prev[i];
                    let c = if i >= bpp { prev[i - bpp] } else { 0 };
                    let p = match ft {
                        0 => 0,
                        1 => a,
                        2 => b,
                        3 => ((a as u16 + b as u16) / 2) as u8,
                        _ => {
                            let p = a as i16 + b as i16 - c as i16;
                            let (pa, pb, pc) = (
                                (p - a as i16).abs(),
                                (p - b as i16).abs(),
                                (p - c as i16).abs(),
                            );
                            if pa <= pb && pa <= pc {
                                a
                            } else if pb <= pc {
                                b
                            } else {
                                c
                            }
                        }
                    };
                    enc.push(cur[i].wrapping_sub(p));
                }
                prev = cur.to_vec();
            }
            let p = Predictor {
                predictor: 15,
                colors,
                bpc,
                columns,
            };
            assert_eq!(
                filters::unpredict(enc, p).unwrap(),
                img,
                "png {colors}x{bpc} {columns}"
            );
            // TIFF predictor 2 for whole bytes and for sub-byte samples
            let mut tiff = img.clone();
            for y in 0..rows {
                let rr = &mut tiff[y * row..(y + 1) * row];
                let samples = row * 8 / bpc as usize;
                let get = |r: &[u8], k: usize| -> u32 {
                    let bit = k * bpc as usize;
                    let mut v = 0u32;
                    for b in 0..bpc as usize {
                        let bb = bit + b;
                        v = v << 1 | ((r[bb / 8] >> (7 - bb % 8)) & 1) as u32;
                    }
                    v
                };
                let set = |r: &mut [u8], k: usize, v: u32| {
                    let bit = k * bpc as usize;
                    for b in 0..bpc as usize {
                        let bb = bit + b;
                        let on = (v >> (bpc as usize - 1 - b)) & 1;
                        r[bb / 8] =
                            (r[bb / 8] & !(1 << (7 - bb % 8))) | ((on as u8) << (7 - bb % 8));
                    }
                };
                let orig: Vec<u32> = (0..samples).map(|k| get(rr, k)).collect();
                let mask = if bpc == 16 { 0xffff } else { (1u32 << bpc) - 1 };
                for k in colors as usize..samples {
                    set(
                        rr,
                        k,
                        orig[k].wrapping_sub(orig[k - colors as usize]) & mask,
                    );
                }
            }
            let p = Predictor {
                predictor: 2,
                colors,
                bpc,
                columns,
            };
            assert_eq!(
                filters::unpredict(tiff, p).unwrap(),
                img,
                "tiff {colors}x{bpc} {columns}"
            );
            n += 1;
        }
    }
    println!(
        "filters: PNG (all five row filters) and TIFF predictors undone on {n} layouts, 1 to 16 bits"
    );
}
