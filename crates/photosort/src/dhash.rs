//! Near-duplicate photos: a difference hash (dHash) that also matches copies
//! turned by a quarter or half turn.
//!
//! The page decodes each photo the way it is shown (EXIF orientation applied),
//! squeezes it to a [`SIDE`]×[`SIDE`] grey picture and hands those bytes over.
//! For each of the four quarter turns of that square, the hash averages
//! 9×8 blocks (8 pixels wide and 9 tall, so 72 divides exactly both ways) and
//! sets one bit per block that is brighter than its right-hand neighbour: 64 bits.
//!
//! Neighbours that differ by no more than [`DEAD`] grey levels (sky, walls,
//! flat shapes) are marked unsure: which way such a bit falls depends on the
//! decoder and the resampling, and in the fixture album those bits made a
//! browser-decoded photo and the same photo decoded by Pillow 14 bits apart.
//! Two hashes are compared on the bits both are sure about, scaled to 64; when
//! they share fewer than [`MIN_SURE`] sure bits (a nearly flat picture) all 64
//! bits count, so a flat picture does not match everything.
//!
//! Two photos are as far apart as the fewest differing bits over the turns,
//! taken both ways round (plus [`TURN_PENALTY`] for a turn), so a copy saved
//! upright and a copy still lying on its side meet at a small distance.
//!
//! Squeezing to a square ignores the aspect ratio on purpose: a turned copy
//! has the aspect ratio turned too, and a cropped copy is a different picture.

/// Side of the grey square the page sends.
pub const SIDE: usize = 72;

/// One turn's hash: 64 gradient bits and which of them are sure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Bits {
    /// Block brighter than its right-hand neighbour.
    pub bits: u64,
    /// The two blocks differ by more than [`DEAD`] grey levels.
    pub sure: u64,
}

/// The picture turned 0, 90, 180 and 270 degrees clockwise.
pub type Hashes = [Bits; 4];

/// Average grey levels (0..=255) by which neighbouring blocks must differ for
/// their bit to count as sure.
pub const DEAD: u32 = 2;
/// Fewest shared sure bits for the comparison to use only sure bits.
pub const MIN_SURE: u32 = 16;

/// The four hashes of a `SIDE`×`SIDE` grey picture (row-major, one byte a pixel).
pub fn hashes(gray: &[u8]) -> Option<Hashes> {
    if gray.len() != SIDE * SIDE {
        return None;
    }
    let mut out = [Bits::default(); 4];
    for (r, h) in out.iter_mut().enumerate() {
        *h = hash_turned(gray, r);
    }
    Some(out)
}

/// Pixel `(x, y)` of the picture turned `r` quarter turns clockwise.
fn at(g: &[u8], r: usize, x: usize, y: usize) -> u8 {
    let m = SIDE - 1;
    let (sx, sy) = match r {
        0 => (x, y),
        1 => (y, m - x),
        2 => (m - x, m - y),
        _ => (m - y, x),
    };
    g[sy * SIDE + sx]
}

fn hash_turned(g: &[u8], r: usize) -> Bits {
    const BW: usize = SIDE / 9; // 8
    const BH: usize = SIDE / 8; // 9
    let mut cell = [[0u32; 9]; 8];
    for (cy, row) in cell.iter_mut().enumerate() {
        for (cx, c) in row.iter_mut().enumerate() {
            let mut s = 0u32;
            for y in cy * BH..(cy + 1) * BH {
                for x in cx * BW..(cx + 1) * BW {
                    s += at(g, r, x, y) as u32;
                }
            }
            *c = s;
        }
    }
    let dead = DEAD * (BW * BH) as u32;
    let mut h = Bits::default();
    for row in &cell {
        for x in 0..8 {
            h.bits = (h.bits << 1) | (row[x] > row[x + 1]) as u64;
            h.sure = (h.sure << 1) | (row[x].abs_diff(row[x + 1]) > dead) as u64;
        }
    }
    h
}

/// Differing bits of two hashes of one turn each, on a 0..=64 scale.
pub fn bits_apart(a: &Bits, b: &Bits) -> u32 {
    let both = a.sure & b.sure;
    let n = both.count_ones();
    if n < MIN_SURE {
        return (a.bits ^ b.bits).count_ones();
    }
    let d = ((a.bits ^ b.bits) & both).count_ones();
    (d * 64 + n / 2) / n
}

/// Bits added to a match that needs a turn: comparing four turns gives
/// unrelated photos four chances to look alike, so a turned match has to be
/// closer than an upright one.
pub const TURN_PENALTY: u32 = 4;

/// How far apart two photos are (0..=64): the differing bits of their upright
/// hashes, or, if smaller, [`TURN_PENALTY`] plus the fewest differing bits
/// between one's upright hash and a turn of the other, both ways round.
pub fn distance(a: &Hashes, b: &Hashes) -> u32 {
    let upright = bits_apart(&a[0], &b[0]);
    let mut turned = 64;
    for r in 1..4 {
        turned = turned
            .min(bits_apart(&a[0], &b[r]))
            .min(bits_apart(&b[0], &a[r]));
    }
    upright.min(turned + TURN_PENALTY).min(64)
}

/// `distance(a, b) <= t`, without divisions and stopping at the first close
/// turn: the plan compares every pair of photos.
pub fn within(a: &Hashes, b: &Hashes, t: u32) -> bool {
    if close(&a[0], &b[0], t) {
        return true;
    }
    if t < TURN_PENALTY {
        return false;
    }
    let t = t - TURN_PENALTY;
    (1..4).any(|r| close(&a[0], &b[r], t) || close(&b[0], &a[r], t))
}

/// `bits_apart(a, b) <= t`.
#[inline]
fn close(a: &Bits, b: &Bits, t: u32) -> bool {
    let both = a.sure & b.sure;
    let n = both.count_ones();
    if n < MIN_SURE {
        return (a.bits ^ b.bits).count_ones() <= t;
    }
    let d = ((a.bits ^ b.bits) & both).count_ones();
    // (d * 64 + n / 2) / n <= t, in whole numbers
    d * 64 + n / 2 < (t + 1) * n
}

/// Thirty-two lower-case hex digits: the bits, then the sure mask.
pub fn hex(h: &Bits) -> String {
    format!("{:016x}{:016x}", h.bits, h.sure)
}

/// Parse [`hex`].
pub fn parse_hex(s: &str) -> Option<Bits> {
    if s.len() != 32 || !s.is_ascii() {
        return None;
    }
    Some(Bits {
        bits: u64::from_str_radix(&s[..16], 16).ok()?,
        sure: u64::from_str_radix(&s[16..], 16).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(seed: u32) -> Vec<u8> {
        // a few soft blobs, different for each seed
        let mut s = seed.wrapping_mul(2654435761).wrapping_add(12345);
        let mut rnd = || {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            s
        };
        let blobs: Vec<(f64, f64, f64, f64)> = (0..24)
            .map(|_| {
                (
                    (rnd() % 72) as f64,
                    (rnd() % 72) as f64,
                    4.0 + (rnd() % 12) as f64,
                    ((rnd() % 200) as f64) - 100.0,
                )
            })
            .collect();
        let mut g = vec![0u8; SIDE * SIDE];
        for y in 0..SIDE {
            for x in 0..SIDE {
                let mut v = 128.0;
                for &(bx, by, r, a) in &blobs {
                    let d2 = (x as f64 - bx).powi(2) + (y as f64 - by).powi(2);
                    v += a * (-d2 / (2.0 * r * r)).exp();
                }
                g[y * SIDE + x] = v.clamp(0.0, 255.0) as u8;
            }
        }
        g
    }

    fn turn(g: &[u8]) -> Vec<u8> {
        let mut o = vec![0u8; g.len()];
        for y in 0..SIDE {
            for x in 0..SIDE {
                o[y * SIDE + x] = at(g, 1, x, y);
            }
        }
        o
    }

    #[test]
    fn turned_and_noisy_copies_are_near_others_far() {
        let a = picture(1);
        let ha = hashes(&a).unwrap();
        let mut t = a.clone();
        for k in 1..=4 {
            t = turn(&t);
            let ht = hashes(&t).unwrap();
            let want = if k == 4 { 0 } else { TURN_PENALTY };
            assert_eq!(distance(&ha, &ht), want, "turned {k}");
            assert_eq!(distance(&ht, &ha), want);
        }
        // brightness change and noise
        let n: Vec<u8> = a
            .iter()
            .enumerate()
            .map(|(i, &v)| v.saturating_add(9).saturating_sub((i % 5) as u8))
            .collect();
        assert!(distance(&ha, &hashes(&n).unwrap()) <= 4);
        // different pictures stay far apart
        let all: Vec<Hashes> = (1..80).map(|s| hashes(&picture(s)).unwrap()).collect();
        let mut min = 64;
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                min = min.min(distance(&all[i], &all[j]));
            }
        }
        assert!(
            min > crate::plan::DEFAULT_NEAR,
            "closest unrelated pictures at {min}"
        );
    }

    #[test]
    fn within_agrees_with_distance() {
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        let mut rnd = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let mut one = |base: Option<&Hashes>| -> Hashes {
            std::array::from_fn(|r| {
                let (bits, flip) = (rnd(), rnd() & rnd() & rnd());
                let sure = match rnd() % 4 {
                    0 => u64::MAX,
                    1 => rnd() & rnd(), // fewer than MIN_SURE in common, often
                    _ => rnd() | rnd(),
                };
                Bits {
                    bits: base.map_or(bits, |b| b[r].bits ^ flip),
                    sure,
                }
            })
        };
        for _ in 0..4000 {
            let a = one(None);
            let b = one(Some(&a));
            let d = distance(&a, &b);
            for t in 0..=64 {
                assert_eq!(within(&a, &b, t), d <= t, "t {t}, distance {d}");
                assert_eq!(within(&b, &a, t), d <= t);
            }
        }
    }

    #[test]
    fn hex_round_trip_and_size_check() {
        let b = Bits {
            bits: 0x0123_4567_89ab_cdef,
            sure: u64::MAX - 5,
        };
        assert_eq!(parse_hex(&hex(&b)), Some(b));
        assert_eq!(parse_hex("xyz"), None);
        assert_eq!(parse_hex(&"é".repeat(16)), None);
        assert_eq!(hashes(&[0; 10]), None);
        assert_eq!(hashes(&[7; SIDE * SIDE]).unwrap(), [Bits::default(); 4]);
    }

    #[test]
    fn unsure_bits_do_not_count_and_flat_pictures_match_little() {
        let a = Bits {
            bits: 0b1010,
            sure: u64::MAX,
        };
        let b = Bits {
            bits: 0b0101,
            sure: !0b1111,
        };
        assert_eq!(bits_apart(&a, &b), 0, "only unsure bits differ");
        let c = Bits {
            bits: 0b0101,
            sure: u64::MAX,
        };
        assert_eq!(bits_apart(&a, &c), 4);
        // half the bits sure, 2 of them differ: 4 on the 64 scale
        let d = Bits {
            bits: 0b11,
            sure: u64::MAX >> 32,
        };
        assert_eq!(
            bits_apart(
                &Bits {
                    bits: 0,
                    sure: u64::MAX
                },
                &d
            ),
            4
        );
        // a flat picture (nothing sure) is compared on all its bits
        let flat = Bits { bits: 0, sure: 0 };
        assert_eq!(
            bits_apart(
                &flat,
                &Bits {
                    bits: u64::MAX >> 30,
                    sure: u64::MAX
                }
            ),
            34
        );
    }
}
