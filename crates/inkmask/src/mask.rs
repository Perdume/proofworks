//! Speck removal and soft-edge clean-up on the alpha plane.
use alloc::vec;
use alloc::vec::Vec;

const SEEN: u8 = 1;
const KEPT: u8 = 2;

/// 8-connected neighbours of `i` (row-major, `w` wide, `h` high).
#[inline]
fn neighbours(i: usize, w: usize, h: usize, mut f: impl FnMut(usize)) {
    let (x, y) = (i % w, i / w);
    let (xa, xb) = (x.saturating_sub(1), (x + 1).min(w - 1));
    let (ya, yb) = (y.saturating_sub(1), (y + 1).min(h - 1));
    for yy in ya..=yb {
        for xx in xa..=xb {
            let j = yy * w + xx;
            if j != i {
                f(j);
            }
        }
    }
}

/// Ink (alpha >= 128) blobs smaller than `min` pixels are cleared; soft
/// pixels (0 < alpha < 128) stay only when a chain of soft pixels joins them
/// to kept ink.
pub(crate) fn clean(alpha: &mut [u8], w: usize, h: usize, min: u32) {
    let n = alpha.len();
    let mut state = vec![0u8; n];
    let mut stack: Vec<u32> = Vec::new();
    let mut blob: Vec<u32> = Vec::new();
    // ink blobs, 8-connected through ink only
    for start in 0..n {
        if alpha[start] < 128 || state[start] != 0 {
            continue;
        }
        state[start] = SEEN;
        stack.push(start as u32);
        blob.clear();
        while let Some(i) = stack.pop() {
            blob.push(i);
            neighbours(i as usize, w, h, |j| {
                if alpha[j] >= 128 && state[j] == 0 {
                    state[j] = SEEN;
                    stack.push(j as u32);
                }
            });
        }
        let keep = blob.len() as u64 >= min as u64;
        for &i in &blob {
            if keep {
                state[i as usize] = KEPT;
            } else {
                alpha[i as usize] = 0;
            }
        }
    }
    // soft pixels reachable from kept ink
    for i in 0..n {
        if state[i] != KEPT {
            continue;
        }
        neighbours(i, w, h, |j| {
            if alpha[j] > 0 && alpha[j] < 128 && state[j] == 0 {
                state[j] = KEPT;
                stack.push(j as u32);
            }
        });
        while let Some(k) = stack.pop() {
            neighbours(k as usize, w, h, |j| {
                if alpha[j] > 0 && alpha[j] < 128 && state[j] == 0 {
                    state[j] = KEPT;
                    stack.push(j as u32);
                }
            });
        }
    }
    for (a, s) in alpha.iter_mut().zip(&state) {
        if *s != KEPT {
            *a = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specks_and_soft_edges() {
        // 6 x 4: a 4-pixel blob with a soft edge, a lone ink pixel, a lone soft pixel
        #[rustfmt::skip]
        let mut a = alloc::vec![
            255, 255,  60,   0,   0,  0,
            255, 255,  60,  30,   0, 200,
              0,   0,   0,   0,   0,  0,
             40,   0,   0,   0,   0,  0,
        ];
        clean(&mut a, 6, 4, 2);
        #[rustfmt::skip]
        let want = alloc::vec![
            255, 255,  60,   0,   0,  0,
            255, 255,  60,  30,   0,  0,
              0,   0,   0,   0,   0,  0,
              0,   0,   0,   0,   0,  0,
        ];
        assert_eq!(a, want);
    }
}
