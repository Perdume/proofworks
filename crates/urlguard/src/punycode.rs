//! Punycode (RFC 3492) with overflow checks.

use alloc::string::String;
use alloc::vec::Vec;

const BASE: u32 = 36;
const T_MIN: u32 = 1;
const T_MAX: u32 = 26;
const SKEW: u32 = 38;
const DAMP: u32 = 700;
const INITIAL_BIAS: u32 = 72;
const INITIAL_N: u32 = 128;

fn adapt(mut delta: u32, num_points: u32, first: bool) -> u32 {
    delta /= if first { DAMP } else { 2 };
    delta += delta / num_points;
    let mut k = 0;
    while delta > ((BASE - T_MIN) * T_MAX) / 2 {
        delta /= BASE - T_MIN;
        k += BASE;
    }
    k + (BASE - T_MIN + 1) * delta / (delta + SKEW)
}

fn threshold(k: u32, bias: u32) -> u32 {
    if k <= bias {
        T_MIN
    } else if k >= bias + T_MAX {
        T_MAX
    } else {
        k - bias
    }
}

fn digit_value(c: char) -> Option<u32> {
    match c {
        'a'..='z' => Some(c as u32 - 'a' as u32),
        'A'..='Z' => Some(c as u32 - 'A' as u32),
        '0'..='9' => Some(c as u32 - '0' as u32 + 26),
        _ => None,
    }
}

fn digit_char(d: u32) -> char {
    if d < 26 {
        (b'a' + d as u8) as char
    } else {
        (b'0' + (d - 26) as u8) as char
    }
}

/// Fenwick tree over 0..n for prefix counts and k-th lookups (keeps
/// Punycode O(n log n) where the textbook loops are O(n^2)).
struct Fenwick {
    t: Vec<u32>,
}

impl Fenwick {
    fn new(n: usize) -> Self {
        Fenwick { t: alloc::vec![0; n + 1] }
    }
    fn add(&mut self, i: usize, v: i32) {
        let mut i = i + 1;
        while i < self.t.len() {
            self.t[i] = self.t[i].wrapping_add_signed(v);
            i += i & i.wrapping_neg();
        }
    }
    /// Sum of [0, i).
    fn prefix(&self, mut i: usize) -> u32 {
        let mut s = 0;
        while i > 0 {
            s += self.t[i];
            i -= i & i.wrapping_neg();
        }
        s
    }
    /// Smallest index whose inclusive prefix sum exceeds k.
    fn kth(&self, mut k: u32) -> usize {
        let mut pos = 0;
        let mut step = (self.t.len()).next_power_of_two();
        while step > 0 {
            if pos + step < self.t.len() && self.t[pos + step] <= k {
                pos += step;
                k -= self.t[pos];
            }
            step >>= 1;
        }
        pos
    }
}

/// Decode the part of a label after `xn--`. `None` on any RFC 3492 failure
/// or when a decoded value is not a Unicode scalar value.
pub(crate) fn decode(input: &[char]) -> Option<Vec<char>> {
    let (basic, rest): (&[char], &[char]) = match input.iter().rposition(|&c| c == '-') {
        Some(b) => {
            if input[..b].iter().any(|c| !c.is_ascii()) {
                return None;
            }
            (&input[..b], &input[b + 1..])
        }
        None => (&[], input),
    };
    // The decoder inserts at arbitrary indices; record (index, char) and
    // place everything at the end in one reverse pass.
    let mut ops: Vec<(u32, char)> = basic.iter().enumerate().map(|(k, &c)| (k as u32, c)).collect();
    let mut n = INITIAL_N;
    let mut i: u32 = 0;
    let mut bias = INITIAL_BIAS;
    let mut pos = 0;
    while pos < rest.len() {
        let old_i = i;
        let mut w: u32 = 1;
        let mut k = BASE;
        loop {
            let c = *rest.get(pos)?;
            pos += 1;
            let digit = digit_value(c)?;
            i = i.checked_add(digit.checked_mul(w)?)?;
            let t = threshold(k, bias);
            if digit < t {
                break;
            }
            w = w.checked_mul(BASE - t)?;
            k += BASE;
        }
        let len = ops.len() as u32 + 1;
        bias = adapt(i - old_i, len, old_i == 0);
        n = n.checked_add(i / len)?;
        i %= len;
        ops.push((i, char::from_u32(n)?));
        i += 1;
    }
    let total = ops.len();
    let mut free = Fenwick::new(total);
    for s in 0..total {
        free.add(s, 1);
    }
    let mut out = alloc::vec!['\0'; total];
    for &(idx, c) in ops.iter().rev() {
        let slot = free.kth(idx);
        out[slot] = c;
        free.add(slot, -1);
    }
    Some(out)
}

/// Encode a label (RFC 3492). `None` on overflow.
pub(crate) fn encode(input: &[char], out: &mut String) -> Option<()> {
    let mut delta: u32 = 0;
    let mut bias = INITIAL_BIAS;
    let b = input.iter().filter(|c| c.is_ascii()).count() as u32;
    for &c in input {
        if c.is_ascii() {
            out.push(c);
        }
    }
    if b > 0 {
        out.push('-');
    }
    // positions of non-basic code points, by (code point, position)
    let mut order: Vec<usize> = (0..input.len()).filter(|&p| !input[p].is_ascii()).collect();
    order.sort_unstable_by_key(|&p| (input[p], p));
    // `less` marks the positions whose code point is below the current n
    let mut less = Fenwick::new(input.len());
    for (p, c) in input.iter().enumerate() {
        if c.is_ascii() {
            less.add(p, 1);
        }
    }
    let len = input.len();
    let mut h = b;
    let mut n = INITIAL_N;
    let mut g = 0;
    while g < order.len() {
        let m = input[order[g]] as u32;
        let end = g + order[g..].iter().take_while(|&&p| input[p] as u32 == m).count();
        delta = delta.checked_add((m - n).checked_mul(h + 1)?)?;
        n = m;
        let mut prev = 0;
        for &p in &order[g..end] {
            delta = delta.checked_add(less.prefix(p) - less.prefix(prev))?;
            let mut q = delta;
            let mut k = BASE;
            loop {
                let t = threshold(k, bias);
                if q < t {
                    break;
                }
                out.push(digit_char(t + (q - t) % (BASE - t)));
                q = (q - t) / (BASE - t);
                k += BASE;
            }
            out.push(digit_char(q));
            bias = adapt(delta, h + 1, h == b);
            delta = 0;
            h += 1;
            prev = p + 1;
        }
        delta = delta.checked_add(less.prefix(len) - less.prefix(prev))?;
        for &p in &order[g..end] {
            less.add(p, 1);
        }
        delta = delta.checked_add(1)?;
        n = n.checked_add(1)?;
        g = end;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 3492 section 6 as written (quadratic), the reference.
    fn encode_ref(input: &[char]) -> Option<String> {
        let mut out = String::new();
        let mut n = INITIAL_N;
        let mut delta: u32 = 0;
        let mut bias = INITIAL_BIAS;
        let b = input.iter().filter(|c| c.is_ascii()).count() as u32;
        out.extend(input.iter().filter(|c| c.is_ascii()));
        if b > 0 {
            out.push('-');
        }
        let mut h = b;
        while h < input.len() as u32 {
            let m = input.iter().map(|&c| c as u32).filter(|&c| c >= n).min()?;
            delta = delta.checked_add((m - n).checked_mul(h + 1)?)?;
            n = m;
            for &c in input {
                let c = c as u32;
                if c < n {
                    delta = delta.checked_add(1)?;
                }
                if c == n {
                    let mut q = delta;
                    let mut k = BASE;
                    loop {
                        let t = threshold(k, bias);
                        if q < t {
                            break;
                        }
                        out.push(digit_char(t + (q - t) % (BASE - t)));
                        q = (q - t) / (BASE - t);
                        k += BASE;
                    }
                    out.push(digit_char(q));
                    bias = adapt(delta, h + 1, h == b);
                    delta = 0;
                    h += 1;
                }
            }
            delta = delta.checked_add(1)?;
            n = n.checked_add(1)?;
        }
        Some(out)
    }

    fn decode_ref(input: &[char]) -> Option<Vec<char>> {
        let (mut out, rest): (Vec<char>, &[char]) = match input.iter().rposition(|&c| c == '-') {
            Some(b) => (input[..b].to_vec(), &input[b + 1..]),
            None => (Vec::new(), input),
        };
        let (mut n, mut i, mut bias, mut pos) = (INITIAL_N, 0u32, INITIAL_BIAS, 0);
        while pos < rest.len() {
            let (old_i, mut w, mut k) = (i, 1u32, BASE);
            loop {
                let digit = digit_value(*rest.get(pos)?)?;
                pos += 1;
                i = i.checked_add(digit.checked_mul(w)?)?;
                let t = threshold(k, bias);
                if digit < t {
                    break;
                }
                w = w.checked_mul(BASE - t)?;
                k += BASE;
            }
            let len = out.len() as u32 + 1;
            bias = adapt(i - old_i, len, old_i == 0);
            n = n.checked_add(i / len)?;
            i %= len;
            out.insert(i as usize, char::from_u32(n)?);
            i += 1;
        }
        Some(out)
    }

    #[test]
    fn fast_equals_reference() {
        let mut x: u64 = 7;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let pool = ['a', 'z', '0', '-', '\u{e9}', '\u{df}', '\u{4e00}', '\u{4e01}', '\u{1f600}', '\u{10ffff}', '\u{80}', '\u{5d0}'];
        for _ in 0..20000 {
            let len = (next() % 24) as usize;
            let s: Vec<char> = (0..len).map(|_| pool[(next() % pool.len() as u64) as usize]).collect();
            let mut fast = String::new();
            let f = encode(&s, &mut fast).map(|_| fast);
            assert_eq!(f, encode_ref(&s), "{s:?}");
            if let Some(enc) = f {
                let e: Vec<char> = enc.chars().collect();
                assert_eq!(decode(&e), decode_ref(&e));
                assert_eq!(decode(&e).as_deref(), Some(&s[..]), "round trip {s:?}");
            }
            let junk: Vec<char> = (0..(next() % 12) as usize).map(|_| ['a', 'b', '9', '-', 'z', '0'][(next() % 6) as usize]).collect();
            assert_eq!(decode(&junk), decode_ref(&junk), "{junk:?}");
        }
    }
}
