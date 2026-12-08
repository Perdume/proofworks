//! Differential tests: every type x window size x method x code path against the
//! sort-based reference filter, on random images whose widths straddle the lane counts.
use medianet::reference::median_filter_ref;
use medianet::{median_filter_on, KernelSize, Method, Pixel};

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

const DIMS: &[(usize, usize)] =
    &[(1, 1), (1, 9), (9, 1), (2, 3), (7, 7), (15, 4), (16, 17), (31, 5), (63, 3), (64, 8), (65, 6), (100, 13), (129, 9)];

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
