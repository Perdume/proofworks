//! Differential tests: every type x window size x method x code path against the
//! sort-based reference filter, on random images whose widths straddle the lane counts.
use medianet::reference::median_filter_ref;
use medianet::{KernelSize, Method, Pixel, median_filter_on};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

const ISAS: &[&str] = &["portable", "avx2", "avx512"];
const SIZES: &[KernelSize] = &[KernelSize::K3, KernelSize::K5, KernelSize::K7];
const METHODS: &[Method] = &[Method::Auto, Method::Direct, Method::Separable];

fn check<T: Pixel>(make: &mut dyn FnMut(&mut Rng) -> T, dims: &[(usize, usize)], seed: u64) {
    let mut rng = Rng(seed);
    for &(w, h) in dims {
        // padded stride exercises the strided path
        let stride = w + (rng.next() % 3) as usize;
        let src: Vec<T> = (0..stride * h).map(|_| make(&mut rng)).collect();
        let packed: Vec<T> = (0..h).flat_map(|y| src[y * stride..y * stride + w].iter().copied()).collect();
        for &size in SIZES {
            let mut want = vec![T::default(); w * h];
            median_filter_ref(&packed, &mut want, w, h, size);
            for &method in METHODS {
                if size == KernelSize::K7 && method == Method::Direct {
                    continue;
                }
                for &isa in ISAS {
                    let mut got = vec![T::default(); stride * h];
                    match median_filter_on(&src, stride, &mut got, stride, w, h, size, method, isa) {
                        Ok(()) => {}
                        Err(medianet::Error::Unsupported) => continue, // CPU lacks this ISA
                        Err(e) => panic!("{e}"),
                    }
                    for y in 0..h {
                        for x in 0..w {
                            let (g, e) = (got[y * stride + x], want[y * w + x]);
                            assert!(
                                g.partial_cmp(&e) == Some(core::cmp::Ordering::Equal), // -0.0 == 0.0 under IEEE order
                                "{w}x{h} {size:?} {method:?} {isa}: pixel ({x},{y}) got {g:?} want {e:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

const DIMS: &[(usize, usize)] = &[
    (1, 1),
    (1, 9),
    (9, 1),
    (2, 3),
    (7, 7),
    (15, 4),
    (16, 17),
    (31, 5),
    (63, 3),
    (64, 8),
    (65, 6),
    (100, 13),
    (129, 9),
];

#[test]
fn u8_matches_reference() {
    check::<u8>(&mut |r| r.next() as u8, DIMS, 1);
    // few distinct values: many ties
    check::<u8>(&mut |r| (r.next() % 3) as u8, DIMS, 2);
    // extremes
    check::<u8>(&mut |r| if r.next() & 1 == 1 { 255 } else { 0 }, DIMS, 3);
}

#[test]
fn u16_i16_match_reference() {
    check::<u16>(&mut |r| r.next() as u16, DIMS, 4);
    check::<i16>(&mut |r| r.next() as i16, DIMS, 5);
}

#[test]
fn u32_i32_match_reference() {
    check::<u32>(&mut |r| r.next() as u32, DIMS, 6);
    check::<i32>(&mut |r| r.next() as i32, DIMS, 7);
}

#[test]
fn floats_match_reference() {
    check::<f32>(&mut |r| (r.next() as i64 as f64 / 1e15) as f32, DIMS, 8);
    check::<f32>(&mut |r| [-0.0f32, 0.0, f32::INFINITY, f32::NEG_INFINITY, 1.5][(r.next() % 5) as usize], DIMS, 9);
    check::<f64>(&mut |r| r.next() as i64 as f64 / 3.0, DIMS, 10);
}

#[test]
fn rejects_bad_buffers() {
    let src = [0u8; 10];
    let mut dst = [0u8; 10];
    assert_eq!(medianet::median_filter(&src, &mut dst, 0, 1, KernelSize::K3), Err(medianet::Error::BadDimensions));
    assert_eq!(medianet::median_filter(&src, &mut dst, 4, 3, KernelSize::K3), Err(medianet::Error::BufferTooSmall));
    assert_eq!(
        medianet::median_filter_strided(&src, 5, &mut dst, 5, 5, 2, KernelSize::K7, Method::Direct),
        Err(medianet::Error::Unsupported)
    );
}

/// candidates/CANDIDATES.md gate 4: 1,000 random images (random sizes, value ranges and window
/// sizes, including 1-pixel-wide and constant images) match the reference byte for byte.
#[test]
fn thousand_random_images() {
    let mut rng = Rng(0x9e3779b97f4a7c15);
    for i in 0..1000 {
        let w = 1 + (rng.next() % 70) as usize;
        let h = 1 + (rng.next() % 40) as usize;
        let size = SIZES[(rng.next() % 3) as usize];
        let range = [2u64, 16, 256][(rng.next() % 3) as usize];
        let src: Vec<u8> = (0..w * h).map(|_| (rng.next() % range) as u8).collect();
        let mut want = vec![0u8; w * h];
        let mut got = vec![0u8; w * h];
        median_filter_ref(&src, &mut want, w, h, size);
        medianet::median_filter(&src, &mut got, w, h, size).unwrap();
        assert_eq!(got, want, "image {i}: {w}x{h} {size:?} range {range}");
        let srcf: Vec<f32> = src.iter().map(|&v| v as f32 * 0.37 - 20.0).collect();
        let mut wantf = vec![0f32; w * h];
        let mut gotf = vec![0f32; w * h];
        median_filter_ref(&srcf, &mut wantf, w, h, size);
        medianet::median_filter(&srcf, &mut gotf, w, h, size).unwrap();
        assert_eq!(gotf, wantf, "f32 image {i}: {w}x{h} {size:?}");
    }
}

#[test]
fn threaded_equals_single_threaded() {
    threaded_case::<u16>(&mut |r| r.next() as u16);
    threaded_case::<u8>(&mut |r| r.next() as u8);
}

fn threaded_case<T: Pixel + PartialEq>(make: &mut dyn FnMut(&mut Rng) -> T) {
    let mut rng = Rng(77);
    for &(w, h) in &[(1usize, 1usize), (37, 3), (130, 61), (257, 100)] {
        let src: Vec<T> = (0..w * h).map(|_| make(&mut rng)).collect();
        for &size in SIZES {
            let mut a = vec![T::default(); w * h];
            let mut b = vec![T::default(); w * h];
            medianet::median_filter(&src, &mut a, w, h, size).unwrap();
            for threads in [0, 1, 2, 3, 7] {
                b.fill(T::default());
                medianet::median_filter_threads(&src, w, &mut b, w, w, h, size, Method::Auto, threads).unwrap();
                assert_eq!(a, b, "{w}x{h} {size:?} threads={threads}");
            }
        }
    }
}

/// 3x3 on every code path for every width from 1 to 200 and heights 1 to 4: covers each
/// position of the right edge inside a 16-, 32- and 64-lane vector, the partial last
/// vector, and the overlapped last vector of the portable rows.
#[test]
fn k3_every_width_to_200() {
    let mut rng = Rng(31);
    let dims: Vec<(usize, usize)> = (1..=200).flat_map(|w| (1..=4).map(move |h| (w, h))).collect();
    for (w, h) in dims {
        let range = [2u64, 3, 256][(w + h) % 3];
        let src: Vec<u8> = (0..w * h).map(|_| (rng.next() % range) as u8).collect();
        let mut want = vec![0u8; w * h];
        median_filter_ref(&src, &mut want, w, h, KernelSize::K3);
        for &method in METHODS {
            for &isa in ISAS {
                let mut got = vec![0u8; w * h];
                match median_filter_on(&src, w, &mut got, w, w, h, KernelSize::K3, method, isa) {
                    Ok(()) => assert_eq!(got, want, "{w}x{h} {method:?} {isa}"),
                    Err(medianet::Error::Unsupported) => {}
                    Err(e) => panic!("{e}"),
                }
            }
        }
    }
}

/// Rows wider than one strip of the portable 3x3 path (2048 bytes): strip boundaries, the
/// widened last strip, and strides with padding, for every pixel width.
#[test]
fn k3_wide_rows_cross_strips() {
    let widths =
        [255usize, 256, 257, 511, 512, 513, 1023, 1024, 1025, 2047, 2048, 2049, 2111, 2112, 2113, 4096, 4161, 5000];
    check::<u8>(&mut |r| r.next() as u8, &widths.map(|w| (w, 3)), 11);
    check::<u16>(&mut |r| r.next() as u16, &widths.map(|w| (w, 3)), 12);
    check::<f32>(&mut |r| (r.next() % 1000) as f32 - 500.0, &widths.map(|w| (w, 2)), 13);
    check::<f64>(&mut |r| (r.next() % 1000) as f64 / 7.0, &widths.map(|w| (w, 2)), 14);
}
