//! Punycode (RFC 3492), with overflow checks on every step.
//!
//! `decode` follows the RFC's sample decoder exactly: the basic code points
//! are the ones before the *last* `-`, and when there is no `-` (or it is
//! the first character) every character is an extended digit. So `"-"` and
//! `"0"` are errors, while `""` decodes to the empty string.
//!
//! The RFC's sample decoder inserts every code point into the output where it
//! goes, and its encoder passes over the whole input once per distinct
//! non-basic code point: both are quadratic in the length of one label. That
//! is nothing for a DNS label (at most 63 bytes), so input of up to 64
//! characters takes exactly those steps. Longer input (only made up text has
//! a label that long) takes the same steps in O(n log n): the decoder records
//! its insertions and places them all at the end, the encoder visits only the
//! positions of the code point of each pass and counts the smaller code points
//! between them. The output, the error and what is left in `out` on an error
//! are the same either way.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// Longest input that the decoder and the encoder process the RFC's way.
const SHORT: usize = 64;

const BASE: u32 = 36;
const TMIN: u32 = 1;
const TMAX: u32 = 26;
const SKEW: u32 = 38;
const DAMP: u32 = 700;
const INITIAL_BIAS: u32 = 72;
const INITIAL_N: u32 = 128;

/// Why a Punycode conversion failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PunycodeError {
    /// A character that is not a Punycode digit, or a non-ASCII basic code point.
    BadInput,
    /// The input ends in the middle of a variable-length integer.
    Truncated,
    /// An intermediate value does not fit in 32 bits.
    Overflow,
    /// A decoded value is not a Unicode scalar value (a surrogate or above U+10FFFF).
    NotScalar,
}

impl core::fmt::Display for PunycodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            PunycodeError::BadInput => "invalid Punycode digit",
            PunycodeError::Truncated => "truncated Punycode",
            PunycodeError::Overflow => "Punycode overflow",
            PunycodeError::NotScalar => "Punycode decodes to a non-scalar value",
        })
    }
}

#[inline]
fn adapt(mut delta: u32, numpoints: u32, first: bool) -> u32 {
    delta = if first { delta / DAMP } else { delta / 2 };
    delta += delta / numpoints;
    let mut k = 0;
    while delta > ((BASE - TMIN) * TMAX) / 2 {
        delta /= BASE - TMIN;
        k += BASE;
    }
    k + (BASE - TMIN + 1) * delta / (delta + SKEW)
}

#[inline]
fn digit_value(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u32 + 26),
        b'A'..=b'Z' => Some((b - b'A') as u32),
        b'a'..=b'z' => Some((b - b'a') as u32),
        _ => None,
    }
}

#[inline]
fn digit_char(d: u32) -> char {
    // 0..25 -> a..z, 26..35 -> 0..9 (lowercase output, RFC 3492 section 5)
    if d < 26 {
        (b'a' + d as u8) as char
    } else {
        (b'0' + (d - 26) as u8) as char
    }
}

/// Decodes Punycode `input` (without the `xn--` prefix) into code points.
pub fn decode_to_vec(input: &str, out: &mut Vec<char>) -> Result<(), PunycodeError> {
    if !input.is_ascii() {
        return Err(PunycodeError::BadInput);
    }
    decode_core(input.len(), |i| input.as_bytes()[i], out)
}

/// Decodes Punycode given as code points (without the `xn--` prefix).
pub fn decode_chars(input: &[char], out: &mut Vec<char>) -> Result<(), PunycodeError> {
    if input.iter().any(|c| !c.is_ascii()) {
        return Err(PunycodeError::BadInput);
    }
    decode_core(input.len(), |i| input[i] as u8, out)
}

fn decode_core(
    len: usize,
    at: impl Fn(usize) -> u8,
    out: &mut Vec<char>,
) -> Result<(), PunycodeError> {
    let b = (0..len).rev().find(|&i| at(i) == b'-').unwrap_or(0);
    let start = out.len();
    for i in 0..b {
        out.push(at(i) as char);
    }
    if len <= SHORT {
        return decode_digits(len, &at, b, |i, c| out.insert(start + i, c));
    }
    let mut insertions: Vec<(usize, char)> = Vec::new();
    let result = decode_digits(len, &at, b, |i, c| insertions.push((i, c)));
    // Also on an error: `out` then holds what the insertions so far made.
    place(out, start, &insertions);
    result
}

/// The decoding loop of RFC 3492 section 6.2 after the `b` basic code points:
/// `insert(i, c)` inserts `c` at index `i` of the decoded code points.
fn decode_digits(
    len: usize,
    at: &impl Fn(usize) -> u8,
    b: usize,
    mut insert: impl FnMut(usize, char),
) -> Result<(), PunycodeError> {
    let mut n = INITIAL_N;
    let mut i: u32 = 0;
    let mut bias = INITIAL_BIAS;
    let mut decoded = b;
    let mut pos = if b > 0 { b + 1 } else { 0 };
    while pos < len {
        let oldi = i;
        let mut w: u32 = 1;
        let mut k = BASE;
        loop {
            if pos >= len {
                return Err(PunycodeError::Truncated);
            }
            let digit = digit_value(at(pos)).ok_or(PunycodeError::BadInput)?;
            pos += 1;
            i = digit
                .checked_mul(w)
                .and_then(|x| i.checked_add(x))
                .ok_or(PunycodeError::Overflow)?;
            let t = if k <= bias {
                TMIN
            } else if k >= bias + TMAX {
                TMAX
            } else {
                k - bias
            };
            if digit < t {
                break;
            }
            w = w.checked_mul(BASE - t).ok_or(PunycodeError::Overflow)?;
            k += BASE;
        }
        let count = decoded as u32 + 1;
        bias = adapt(i - oldi, count, oldi == 0);
        n = n.checked_add(i / count).ok_or(PunycodeError::Overflow)?;
        i %= count;
        let c = char::from_u32(n).ok_or(PunycodeError::NotScalar)?;
        insert(i as usize, c);
        decoded += 1;
        i += 1;
    }
    Ok(())
}

/// Leaves in `out[start..]` what inserting the code points one at a time would
/// have left there. `out[start..]` holds the basic code points, and
/// `insertions[t]` is the t-th insertion: an index into the code points as they
/// were before it, and the code point.
///
/// Going back from the last insertion, each one takes the free place whose
/// rank among the free places is its index: the places still free at that
/// point belong to the code points that were there right after it was made,
/// itself included, in their order then. The basic code points fill the
/// places left over, in order.
fn place(out: &mut Vec<char>, start: usize, insertions: &[(usize, char)]) {
    if insertions.is_empty() {
        return;
    }
    let total = out.len() - start + insertions.len();
    let mut free = Counts::ones(total);
    let mut placed: Vec<Option<char>> = vec![None; total];
    for &(i, c) in insertions.iter().rev() {
        let p = free.nth(i);
        free.remove(p);
        placed[p] = Some(c);
    }
    let mut basic = out.split_off(start).into_iter();
    // There are as many places left over as basic code points.
    out.extend(
        placed
            .into_iter()
            .map(|p| p.or_else(|| basic.next()).unwrap_or('\0')),
    );
}

/// How many of the positions `0..len` are marked, by prefix: a Fenwick tree.
struct Counts(Vec<u32>);

impl Counts {
    /// No position marked.
    fn zeros(len: usize) -> Counts {
        Counts(vec![0; len + 1])
    }

    /// Every position marked.
    fn ones(len: usize) -> Counts {
        // node k covers the positions k - lowbit(k) ..< k, all of them marked
        Counts((0..=len).map(|k| (k & k.wrapping_neg()) as u32).collect())
    }

    /// Marks `pos`, which is not marked.
    fn add(&mut self, pos: usize) {
        let mut k = pos + 1;
        while k < self.0.len() {
            self.0[k] += 1;
            k += k & k.wrapping_neg();
        }
    }

    /// Unmarks `pos`, which is marked.
    fn remove(&mut self, pos: usize) {
        let mut k = pos + 1;
        while k < self.0.len() {
            self.0[k] -= 1;
            k += k & k.wrapping_neg();
        }
    }

    /// The number of marked positions in `0..end`.
    fn before(&self, end: usize) -> u32 {
        let mut k = end;
        let mut sum = 0;
        while k > 0 {
            sum += self.0[k];
            k &= k - 1;
        }
        sum
    }

    /// The marked position with `rank` marked positions before it (there is one).
    fn nth(&self, rank: usize) -> usize {
        let mut pos = 0;
        let mut left = rank as u32;
        let mut step = (self.0.len() - 1)
            .checked_ilog2()
            .map_or(0, |b| 1usize << b);
        while step > 0 {
            let k = pos + step;
            if k < self.0.len() && self.0[k] <= left {
                pos = k;
                left -= self.0[k];
            }
            step >>= 1;
        }
        pos
    }
}

/// Decodes Punycode `input` (without the `xn--` prefix).
pub fn decode(input: &str) -> Result<String, PunycodeError> {
    let mut v = Vec::with_capacity(input.len());
    decode_to_vec(input, &mut v)?;
    Ok(v.into_iter().collect())
}

/// Encodes `input` as Punycode (without the `xn--` prefix), appending to `out`.
pub fn encode_into<I>(input: I, out: &mut String) -> Result<(), PunycodeError>
where
    I: Iterator<Item = char> + Clone,
{
    let mut input_len: u32 = 0;
    let mut basic: u32 = 0;
    for c in input.clone() {
        input_len = input_len.checked_add(1).ok_or(PunycodeError::Overflow)?;
        if c.is_ascii() {
            out.push(c);
            basic += 1;
        }
    }
    let mut h = basic;
    if basic > 0 {
        out.push('-');
    }
    if input_len as usize > SHORT {
        let input: Vec<char> = input.collect();
        return encode_long(&input, basic, out);
    }
    let mut n = INITIAL_N;
    let mut delta: u32 = 0;
    let mut bias = INITIAL_BIAS;
    while h < input_len {
        let m = input
            .clone()
            .map(|c| c as u32)
            .filter(|&c| c >= n)
            .min()
            .unwrap_or(n);
        delta = (m - n)
            .checked_mul(h + 1)
            .and_then(|x| delta.checked_add(x))
            .ok_or(PunycodeError::Overflow)?;
        n = m;
        for c in input.clone() {
            let c = c as u32;
            if c < n {
                delta = delta.checked_add(1).ok_or(PunycodeError::Overflow)?;
            }
            if c == n {
                push_number(delta, bias, out);
                bias = adapt(delta, h + 1, h == basic);
                delta = 0;
                h += 1;
            }
        }
        delta = delta.checked_add(1).ok_or(PunycodeError::Overflow)?;
        n = n.checked_add(1).ok_or(PunycodeError::Overflow)?;
    }
    Ok(())
}

/// Encodes code points as Punycode (without the `xn--` prefix), appending to `out`.
pub fn encode_slice(input: &[char], out: &mut String) -> Result<(), PunycodeError> {
    let input_len = u32::try_from(input.len()).map_err(|_| PunycodeError::Overflow)?;
    let mut basic: u32 = 0;
    for &c in input {
        if c.is_ascii() {
            out.push(c);
            basic += 1;
        }
    }
    let mut h = basic;
    if basic > 0 {
        out.push('-');
    }
    if input.len() > SHORT {
        return encode_long(input, basic, out);
    }
    // the distinct non-basic code points, ascending: the values of `m`
    // (on the stack: up to 64 code points, as DNS labels are)
    let mut todo = [0u32; SHORT];
    let mut k = 0;
    for &c in input {
        if c as u32 >= INITIAL_N {
            todo[k] = c as u32;
            k += 1;
        }
    }
    let todo = &mut todo[..k];
    todo.sort_unstable();
    let mut n = INITIAL_N;
    let mut delta: u32 = 0;
    let mut bias = INITIAL_BIAS;
    let mut prev = u32::MAX;
    for &mut m in todo {
        if m == prev {
            continue;
        }
        prev = m;
        delta = (m - n)
            .checked_mul(h + 1)
            .and_then(|x| delta.checked_add(x))
            .ok_or(PunycodeError::Overflow)?;
        n = m;
        for &c in input {
            let c = c as u32;
            if c < n {
                delta = delta.checked_add(1).ok_or(PunycodeError::Overflow)?;
            } else if c == n {
                push_number(delta, bias, out);
                bias = adapt(delta, h + 1, h == basic);
                delta = 0;
                h += 1;
            }
        }
        delta = delta.checked_add(1).ok_or(PunycodeError::Overflow)?;
        n = n.checked_add(1).ok_or(PunycodeError::Overflow)?;
    }
    debug_assert_eq!(h, input_len);
    Ok(())
}

/// The encoding loop of RFC 3492 section 6.3 after the `basic` basic code
/// points, for long input. It makes the RFC's passes, one per distinct
/// non-basic code point in ascending order, but a pass visits only the
/// positions of its own code point and counts the smaller code points between
/// them instead of stepping over them one at a time. A count is added to
/// `delta` at once: that overflows exactly when one of the single steps would,
/// and nothing is written between those steps, so an overflow leaves the same
/// `out` too.
fn encode_long(input: &[char], basic: u32, out: &mut String) -> Result<(), PunycodeError> {
    // (code point, position) of the non-basic code points, in the order the
    // passes reach them
    let mut todo: Vec<(u32, usize)> = input
        .iter()
        .enumerate()
        .filter(|&(_, c)| !c.is_ascii())
        .map(|(p, &c)| (c as u32, p))
        .collect();
    todo.sort_unstable();
    // the positions of the code points below the current one
    let mut smaller = Counts::zeros(input.len());
    for (p, c) in input.iter().enumerate() {
        if c.is_ascii() {
            smaller.add(p);
        }
    }
    let mut h = basic;
    let mut n = INITIAL_N;
    let mut delta: u32 = 0;
    let mut bias = INITIAL_BIAS;
    let mut first = 0;
    while first < todo.len() {
        let m = todo[first].0;
        let end = first + todo[first..].partition_point(|&(c, _)| c == m);
        delta = (m - n)
            .checked_mul(h + 1)
            .and_then(|x| delta.checked_add(x))
            .ok_or(PunycodeError::Overflow)?;
        n = m;
        let mut from = 0;
        for &(_, p) in &todo[first..end] {
            delta = delta
                .checked_add(smaller.before(p) - smaller.before(from))
                .ok_or(PunycodeError::Overflow)?;
            push_number(delta, bias, out);
            bias = adapt(delta, h + 1, h == basic);
            delta = 0;
            h += 1;
            from = p + 1;
        }
        delta = delta
            .checked_add(smaller.before(input.len()) - smaller.before(from))
            .ok_or(PunycodeError::Overflow)?;
        for &(_, p) in &todo[first..end] {
            smaller.add(p);
        }
        first = end;
        delta = delta.checked_add(1).ok_or(PunycodeError::Overflow)?;
        n = n.checked_add(1).ok_or(PunycodeError::Overflow)?;
    }
    Ok(())
}

/// Writes `q` as a generalized variable-length integer (RFC 3492 section 3.3).
#[inline]
fn push_number(mut q: u32, bias: u32, out: &mut String) {
    let mut k = BASE;
    loop {
        let t = if k <= bias {
            TMIN
        } else if k >= bias + TMAX {
            TMAX
        } else {
            k - bias
        };
        if q < t {
            break;
        }
        out.push(digit_char(t + (q - t) % (BASE - t)));
        q = (q - t) / (BASE - t);
        k += BASE;
    }
    out.push(digit_char(q));
}

/// Encodes `input` as Punycode (without the `xn--` prefix).
pub fn encode(input: &str) -> Result<String, PunycodeError> {
    let mut s = String::with_capacity(input.len() + 8);
    encode_into(input.chars(), &mut s)?;
    Ok(s)
}
