//! k-gram hashes and winnowing (Schleimer, Wilkerson, Aiken, SIGMOD 2003).

use alloc::collections::VecDeque;
use alloc::vec::Vec;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// The MurmurHash3 64-bit finalizer: spreads FNV-1a's bits so that the minimum of a window
/// is a fair pick.
#[inline]
fn fmix64(mut h: u64) -> u64 {
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^ (h >> 33)
}

/// The hash of a piece of normalized text: `fmix64(FNV-1a 64(UTF-8 bytes))`.
pub fn hash_text(s: &str) -> u64 {
    let mut h = FNV_OFFSET;
    for &b in s.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(FNV_PRIME);
    }
    fmix64(h)
}

/// The hash of every k-gram of `chars`, in order: `out[i]` is the hash of `chars[i..i + k]`.
pub(crate) fn kgram_hashes(chars: &[char], k: usize) -> Vec<u64> {
    if k == 0 || chars.len() < k {
        return Vec::new();
    }
    let mut bytes: Vec<u8> = Vec::with_capacity(chars.len() * 3);
    let mut starts: Vec<u32> = Vec::with_capacity(chars.len() + 1);
    let mut buf = [0u8; 4];
    for &c in chars {
        starts.push(bytes.len() as u32);
        bytes.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    }
    starts.push(bytes.len() as u32);
    let mut out = Vec::with_capacity(chars.len() - k + 1);
    for i in 0..=chars.len() - k {
        let mut h = FNV_OFFSET;
        for &b in &bytes[starts[i] as usize..starts[i + k] as usize] {
            h ^= b as u64;
            h = h.wrapping_mul(FNV_PRIME);
        }
        out.push(fmix64(h));
    }
    out
}

/// Winnowing: in every window of `w` consecutive k-gram hashes, select the minimum (the
/// rightmost one on a tie), skipping masked k-grams; record each selected position once.
/// A document with fewer than `w` k-grams is one window.
///
/// The selection depends only on the window's content, so two documents that share a window
/// select the same position in it.
pub(crate) fn winnow(hashes: &[u64], masked: &[bool], w: usize) -> Vec<(u64, u32)> {
    let m = hashes.len();
    let mut out = Vec::new();
    if m == 0 {
        return out;
    }
    let win = w.clamp(1, m);
    let mut dq: VecDeque<usize> = VecDeque::with_capacity(win + 1);
    let mut last = usize::MAX;
    for j in 0..m {
        if !masked[j] {
            while let Some(&b) = dq.back() {
                if hashes[b] >= hashes[j] {
                    dq.pop_back();
                } else {
                    break;
                }
            }
            dq.push_back(j);
        }
        if j + 1 >= win {
            let i = j + 1 - win;
            while let Some(&f) = dq.front() {
                if f < i {
                    dq.pop_front();
                } else {
                    break;
                }
            }
            if let Some(&f) = dq.front() {
                if f != last {
                    out.push((hashes[f], f as u32));
                    last = f;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The definition, window by window.
    fn winnow_naive(h: &[u64], masked: &[bool], w: usize) -> Vec<(u64, u32)> {
        let m = h.len();
        let mut out = Vec::new();
        if m == 0 {
            return out;
        }
        let win = w.clamp(1, m);
        let mut last = usize::MAX;
        for i in 0..=m - win {
            let mut best: Option<usize> = None;
            for j in i..i + win {
                if masked[j] {
                    continue;
                }
                if best.is_none_or(|b| h[j] <= h[b]) {
                    best = Some(j);
                }
            }
            if let Some(b) = best {
                if b != last {
                    out.push((h[b], b as u32));
                    last = b;
                }
            }
        }
        out
    }

    #[test]
    fn deque_matches_definition() {
        let mut s = 0x1234_5678_9abc_def0u64;
        let mut rnd = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        for _ in 0..3000 {
            let m = (rnd() % 60) as usize;
            let w = 1 + (rnd() % 12) as usize;
            let alphabet = 1 + rnd() % 6; // small alphabets force ties
            let h: Vec<u64> = (0..m).map(|_| rnd() % alphabet).collect();
            let masked: Vec<bool> = (0..m).map(|_| rnd() % 5 == 0).collect();
            assert_eq!(winnow(&h, &masked, w), winnow_naive(&h, &masked, w), "{h:?} {masked:?} w={w}");
        }
    }

    #[test]
    fn hash_is_fnv1a_then_fmix() {
        // FNV-1a 64 of "" is the offset basis; of "a" is 0xaf63dc4c8601ec8c.
        assert_eq!(hash_text(""), fmix64(0xcbf2_9ce4_8422_2325));
        assert_eq!(hash_text("a"), fmix64(0xaf63_dc4c_8601_ec8c));
        let chars: Vec<char> = "가나다라".chars().collect();
        assert_eq!(kgram_hashes(&chars, 2), [hash_text("가나"), hash_text("나다"), hash_text("다라")]);
    }
}
