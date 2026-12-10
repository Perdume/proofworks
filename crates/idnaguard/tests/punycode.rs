//! Punycode: RFC 3492 section 7.1 samples, error cases, round trips, and long
//! labels against the RFC's own steps.
use std::sync::atomic::{AtomicUsize, Ordering};

use idnaguard::punycode::{PunycodeError, decode, encode};

// RFC 3492 7.1 (A)-(S): (code points, punycode).
const SAMPLES: &[(&[u32], &str)] = &[
    (
        &[
            0x0644, 0x064A, 0x0647, 0x0645, 0x0627, 0x0628, 0x062A, 0x0643, 0x0644, 0x0645, 0x0648,
            0x0634, 0x0639, 0x0631, 0x0628, 0x064A, 0x061F,
        ],
        "egbpdaj6bu4bxfgehfvwxn",
    ),
    (
        &[
            0x4ED6, 0x4EEC, 0x4E3A, 0x4EC0, 0x4E48, 0x4E0D, 0x8BF4, 0x4E2D, 0x6587,
        ],
        "ihqwcrb4cv8a8dqg056pqjye",
    ),
    (
        &[
            0x4ED6, 0x5011, 0x7232, 0x4EC0, 0x9EBD, 0x4E0D, 0x8AAA, 0x4E2D, 0x6587,
        ],
        "ihqwctvzc91f659drss3x8bo0yb",
    ),
    (
        &[
            0x0050, 0x0072, 0x006F, 0x010D, 0x0070, 0x0072, 0x006F, 0x0073, 0x0074, 0x011B, 0x006E,
            0x0065, 0x006D, 0x006C, 0x0075, 0x0076, 0x00ED, 0x010D, 0x0065, 0x0073, 0x006B, 0x0079,
        ],
        "Proprostnemluvesky-uyb24dma41a",
    ),
    (
        &[
            0x05DC, 0x05DE, 0x05D4, 0x05D4, 0x05DD, 0x05E4, 0x05E9, 0x05D5, 0x05D8, 0x05DC, 0x05D0,
            0x05DE, 0x05D3, 0x05D1, 0x05E8, 0x05D9, 0x05DD, 0x05E2, 0x05D1, 0x05E8, 0x05D9, 0x05EA,
        ],
        "4dbcagdahymbxekheh6e0a7fei0b",
    ),
    (
        &[
            0x092F, 0x0939, 0x0932, 0x094B, 0x0917, 0x0939, 0x093F, 0x0928, 0x094D, 0x0926, 0x0940,
            0x0915, 0x094D, 0x092F, 0x094B, 0x0902, 0x0928, 0x0939, 0x0940, 0x0902, 0x092C, 0x094B,
            0x0932, 0x0938, 0x0915, 0x0924, 0x0947, 0x0939, 0x0948, 0x0902,
        ],
        "i1baa7eci9glrd9b2ae1bj0hfcgg6iyaf8o0a1dig0cd",
    ),
    (
        &[
            0x306A, 0x305C, 0x307F, 0x3093, 0x306A, 0x65E5, 0x672C, 0x8A9E, 0x3092, 0x8A71, 0x3057,
            0x3066, 0x304F, 0x308C, 0x306A, 0x3044, 0x306E, 0x304B,
        ],
        "n8jok5ay5dzabd5bym9f0cm5685rrjetr6pdxa",
    ),
    (
        &[
            0xC138, 0xACC4, 0xC758, 0xBAA8, 0xB4E0, 0xC0AC, 0xB78C, 0xB4E4, 0xC774, 0xD55C, 0xAD6D,
            0xC5B4, 0xB97C, 0xC774, 0xD574, 0xD55C, 0xB2E4, 0xBA74, 0xC5BC, 0xB9C8, 0xB098, 0xC88B,
            0xC744, 0xAE4C,
        ],
        "989aomsvi5e83db1d2a355cv1e0vak1dwrv93d5xbh15a0dt30a5jpsd879ccm6fea98c",
    ),
    (
        &[
            0x043F, 0x043E, 0x0447, 0x0435, 0x043C, 0x0443, 0x0436, 0x0435, 0x043E, 0x043D, 0x0438,
            0x043D, 0x0435, 0x0433, 0x043E, 0x0432, 0x043E, 0x0440, 0x044F, 0x0442, 0x043F, 0x043E,
            0x0440, 0x0443, 0x0441, 0x0441, 0x043A, 0x0438,
        ],
        "b1abfaaepdrnnbgefbadotcwatmq2g4l",
    ),
    (
        &[
            0x0050, 0x006F, 0x0072, 0x0071, 0x0075, 0x00E9, 0x006E, 0x006F, 0x0070, 0x0075, 0x0065,
            0x0064, 0x0065, 0x006E, 0x0073, 0x0069, 0x006D, 0x0070, 0x006C, 0x0065, 0x006D, 0x0065,
            0x006E, 0x0074, 0x0065, 0x0068, 0x0061, 0x0062, 0x006C, 0x0061, 0x0072, 0x0065, 0x006E,
            0x0045, 0x0073, 0x0070, 0x0061, 0x00F1, 0x006F, 0x006C,
        ],
        "PorqunopuedensimplementehablarenEspaol-fmd56a",
    ),
    (
        &[
            0x0054, 0x1EA1, 0x0069, 0x0073, 0x0061, 0x006F, 0x0068, 0x1ECD, 0x006B, 0x0068, 0x00F4,
            0x006E, 0x0067, 0x0074, 0x0068, 0x1EC3, 0x0063, 0x0068, 0x1EC9, 0x006E, 0x00F3, 0x0069,
            0x0074, 0x0069, 0x1EBF, 0x006E, 0x0067, 0x0056, 0x0069, 0x1EC7, 0x0074,
        ],
        "TisaohkhngthchnitingVit-kjcr8268qyxafd2f1b9g",
    ),
    (
        &[
            0x0033, 0x5E74, 0x0042, 0x7D44, 0x91D1, 0x516B, 0x5148, 0x751F,
        ],
        "3B-ww4c5e180e575a65lsy2b",
    ),
    (
        &[
            0x5B89, 0x5BA4, 0x5948, 0x7F8E, 0x6075, 0x002D, 0x0077, 0x0069, 0x0074, 0x0068, 0x002D,
            0x0053, 0x0055, 0x0050, 0x0045, 0x0052, 0x002D, 0x004D, 0x004F, 0x004E, 0x004B, 0x0045,
            0x0059, 0x0053,
        ],
        "-with-SUPER-MONKEYS-pc58ag80a8qai00g7n9n",
    ),
    (
        &[
            0x0048, 0x0065, 0x006C, 0x006C, 0x006F, 0x002D, 0x0041, 0x006E, 0x006F, 0x0074, 0x0068,
            0x0065, 0x0072, 0x002D, 0x0057, 0x0061, 0x0079, 0x002D, 0x305D, 0x308C, 0x305E, 0x308C,
            0x306E, 0x5834, 0x6240,
        ],
        "Hello-Another-Way--fc4qua05auwb3674vfr0b",
    ),
    (
        &[
            0x3072, 0x3068, 0x3064, 0x5C4B, 0x6839, 0x306E, 0x4E0B, 0x0032,
        ],
        "2-u9tlzr9756bt3uc0v",
    ),
    (
        &[
            0x004D, 0x0061, 0x006A, 0x0069, 0x3067, 0x004B, 0x006F, 0x0069, 0x3059, 0x308B, 0x0035,
            0x79D2, 0x524D,
        ],
        "MajiKoi5-783gue6qz075azm5e",
    ),
    (
        &[
            0x30D1, 0x30D5, 0x30A3, 0x30FC, 0x0064, 0x0065, 0x30EB, 0x30F3, 0x30D0,
        ],
        "de-jg4avhby1noc0d",
    ),
    (
        &[0x305D, 0x306E, 0x30B9, 0x30D4, 0x30FC, 0x30C9, 0x3067],
        "d9juau41awczczp",
    ),
    (
        &[
            0x002D, 0x003E, 0x0020, 0x0024, 0x0031, 0x002E, 0x0030, 0x0030, 0x0020, 0x003C, 0x002D,
        ],
        "-> $1.00 <--",
    ),
];

#[test]
fn rfc3492_samples() {
    for (cps, puny) in SAMPLES {
        let s: String = cps.iter().map(|&c| char::from_u32(c).unwrap()).collect();
        // The RFC's encoder output uses lowercase digits; mixed case only marks case of basics.
        assert_eq!(
            encode(&s).unwrap().to_lowercase(),
            puny.to_lowercase(),
            "encode {s}"
        );
        assert_eq!(decode(puny).unwrap(), s, "decode {puny}");
    }
}

#[test]
fn errors() {
    assert_eq!(decode("-"), Err(PunycodeError::BadInput)); // RFC sample decoder: '-' at 0 is a digit
    assert_eq!(decode("0"), Err(PunycodeError::Truncated));
    assert_eq!(decode("a-!"), Err(PunycodeError::BadInput));
    assert_eq!(decode("ü-a"), Err(PunycodeError::BadInput));
    assert_eq!(decode(""), Ok(String::new()));
    // overflow: huge deltas
    assert_eq!(decode("99999999999999999999"), Err(PunycodeError::Overflow));
    assert_eq!(decode("zzzz"), Err(PunycodeError::Truncated)); // last digit must be < t
    // Every 1-4 digit input decodes or fails cleanly, and some land on a
    // surrogate or beyond U+10FFFF.
    let digits: Vec<char> = "abcdefghijklmnopqrstuvwxyz0123456789".chars().collect();
    let mut not_scalar = 0;
    let mut ok = 0;
    for len in 1..=4u32 {
        for mut k in 0..36usize.pow(len) {
            let mut s = String::new();
            for _ in 0..len {
                s.push(digits[k % 36]);
                k /= 36;
            }
            match decode(&s) {
                Ok(d) => {
                    ok += 1;
                    assert_eq!(encode(&d).unwrap(), s, "canonical decode of {s}");
                }
                Err(PunycodeError::NotScalar) => not_scalar += 1,
                Err(_) => {}
            }
        }
    }
    assert!(not_scalar > 0 && ok > 0, "{not_scalar} {ok}");
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn char(&mut self) -> char {
        loop {
            let r = self.next();
            let cp = match r % 4 {
                0 => (r >> 8) as u32 % 0x80,
                1 => (r >> 8) as u32 % 0x800,
                2 => (r >> 8) as u32 % 0x10000,
                _ => (r >> 8) as u32 % 0x110000,
            };
            if let Some(c) = char::from_u32(cp) {
                return c;
            }
        }
    }
}

#[test]
fn round_trip_random() {
    let mut rng = Rng(0x9E3779B97F4A7C15);
    for _ in 0..200_000 {
        let n = (rng.next() % 24) as usize;
        let s: String = (0..n).map(|_| rng.char()).collect();
        let p = encode(&s).unwrap();
        assert!(p.is_ascii());
        assert_eq!(decode(&p).unwrap(), s, "{s:?} -> {p}");
    }
}

// RFC 3492's own steps (sections 6.2 and 6.3, with the overflow checks of 6.4), as
// the library took them for every length before it took a faster way for labels
// longer than 64 code points: the decoder inserts each code point where it goes,
// the encoder passes over the whole input once per distinct code point.

fn adapt(mut delta: u32, numpoints: u32, first: bool) -> u32 {
    delta = if first { delta / 700 } else { delta / 2 };
    delta += delta / numpoints;
    let mut k = 0;
    while delta > 35 * 26 / 2 {
        delta /= 35;
        k += 36;
    }
    k + 36 * delta / (delta + 38)
}

fn threshold(k: u32, bias: u32) -> u32 {
    if k <= bias {
        1
    } else if k >= bias + 26 {
        26
    } else {
        k - bias
    }
}

fn rfc_decode(input: &str, out: &mut Vec<char>) -> Result<(), PunycodeError> {
    if !input.is_ascii() {
        return Err(PunycodeError::BadInput);
    }
    let input = input.as_bytes();
    let b = input.iter().rposition(|&c| c == b'-').unwrap_or(0);
    let start = out.len();
    out.extend(input[..b].iter().map(|&c| c as char));
    let (mut n, mut i, mut bias) = (128u32, 0u32, 72u32);
    let mut pos = if b > 0 { b + 1 } else { 0 };
    while pos < input.len() {
        let (oldi, mut w, mut k) = (i, 1u32, 36u32);
        loop {
            let c = *input.get(pos).ok_or(PunycodeError::Truncated)?;
            let digit = match c {
                b'0'..=b'9' => (c - b'0') as u32 + 26,
                b'A'..=b'Z' => (c - b'A') as u32,
                b'a'..=b'z' => (c - b'a') as u32,
                _ => return Err(PunycodeError::BadInput),
            };
            pos += 1;
            i = digit
                .checked_mul(w)
                .and_then(|x| i.checked_add(x))
                .ok_or(PunycodeError::Overflow)?;
            let t = threshold(k, bias);
            if digit < t {
                break;
            }
            w = w.checked_mul(36 - t).ok_or(PunycodeError::Overflow)?;
            k += 36;
        }
        let count = (out.len() - start) as u32 + 1;
        bias = adapt(i - oldi, count, oldi == 0);
        n = n.checked_add(i / count).ok_or(PunycodeError::Overflow)?;
        i %= count;
        out.insert(
            start + i as usize,
            char::from_u32(n).ok_or(PunycodeError::NotScalar)?,
        );
        i += 1;
    }
    Ok(())
}

/// How many times `rfc_encode` overflowed while stepping over a smaller code point.
static STEPPED_OVER: AtomicUsize = AtomicUsize::new(0);

fn rfc_encode(input: &[char], out: &mut String) -> Result<(), PunycodeError> {
    let basic = input.iter().filter(|c| c.is_ascii()).count() as u32;
    out.extend(input.iter().filter(|c| c.is_ascii()));
    if basic > 0 {
        out.push('-');
    }
    let (mut n, mut delta, mut bias, mut h) = (128u32, 0u32, 72u32, basic);
    while (h as usize) < input.len() {
        let m = input
            .iter()
            .map(|&c| c as u32)
            .filter(|&c| c >= n)
            .min()
            .unwrap();
        delta = (m - n)
            .checked_mul(h + 1)
            .and_then(|x| delta.checked_add(x))
            .ok_or(PunycodeError::Overflow)?;
        n = m;
        for &c in input {
            if (c as u32) < n {
                delta = delta.checked_add(1).ok_or_else(|| {
                    STEPPED_OVER.fetch_add(1, Ordering::Relaxed);
                    PunycodeError::Overflow
                })?;
            }
            if c as u32 == n {
                let (mut q, mut k) = (delta, 36u32);
                loop {
                    let t = threshold(k, bias);
                    if q < t {
                        break;
                    }
                    let d = t + (q - t) % (36 - t);
                    out.push(if d < 26 {
                        (b'a' + d as u8) as char
                    } else {
                        (b'0' + (d - 26) as u8) as char
                    });
                    q = (q - t) / (36 - t);
                    k += 36;
                }
                out.push(if q < 26 {
                    (b'a' + q as u8) as char
                } else {
                    (b'0' + (q - 26) as u8) as char
                });
                bias = adapt(delta, h + 1, h == basic);
                delta = 0;
                h += 1;
            }
        }
        delta = delta.checked_add(1).ok_or(PunycodeError::Overflow)?;
        n += 1;
    }
    Ok(())
}

#[test]
fn long_labels_take_the_rfc_steps() {
    use idnaguard::punycode::{decode_chars, decode_to_vec, encode_into, encode_slice};
    let mut rng = Rng(0x2026_1210_1D4A_0001);
    let (mut decoded, mut failed, mut overflowed) = (0, 0, 0);
    for case in 0..6_000 {
        // Decoding, around and well past 64 characters: what is returned, and what
        // is left after the code points already in the buffer, also on an error.
        let len = (rng.next() % 400) as usize;
        let alphabet: &[u8] = match case % 4 {
            0 => b"abcdefghijk",
            1 => b"abcdefghijklmnopqrstuvwxyz0123456789-",
            2 => b"ab-9zB",
            _ => b"aaaaab-",
        };
        let s: String = (0..len)
            .map(|_| alphabet[(rng.next() % alphabet.len() as u64) as usize] as char)
            .collect();
        let (mut got, mut want) = (vec!['Q'], vec!['Q']);
        let r = decode_to_vec(&s, &mut got);
        assert_eq!(
            (r, &got),
            (rfc_decode(&s, &mut want), &want),
            "decode_to_vec {s}"
        );
        if r.is_ok() && got.len() > 65 {
            decoded += 1;
        } else if r.is_err() && got.len() > 65 {
            failed += 1;
        }
        let chars: Vec<char> = s.chars().collect();
        let (mut got, mut want) = (vec!['Z', 'Y'], vec!['Z', 'Y']);
        let r = decode_chars(&chars, &mut got);
        assert_eq!(
            (r, &got),
            (rfc_decode(&s, &mut want), &want),
            "decode_chars {s}"
        );

        // Encoding: few or many distinct code points, sometimes a jump so large
        // that `delta` overflows after part of the output is written.
        let len = (rng.next() % 400) as usize;
        let distinct = 1 + (rng.next() % if case % 2 == 0 { 4 } else { 400 }) as usize;
        let pool: Vec<char> = (0..distinct).map(|_| rng.char()).collect();
        let mut v: Vec<char> = (0..len)
            .map(|_| pool[(rng.next() % pool.len() as u64) as usize])
            .collect();
        if case % 5 == 0 {
            // `basic` letters, an é, and a code point c so high that the pass for c
            // starts with `delta` just under 2^32: (c - U+00EA) * (basic + 2) plus
            // what is left of the pass for é. Stepping over the code points before
            // c overflows it, or not, or the start of the pass does.
            let basic = 3_900 + (rng.next() % 2_000) as u32;
            let c = u32::MAX / (basic + 2) + 0xEA - (rng.next() % 3) as u32;
            v = vec!['a'; basic as usize];
            v.insert((rng.next() % (basic as u64 + 1)) as usize, '\u{E9}');
            v.insert(
                (rng.next() % (basic as u64 + 2)) as usize,
                char::from_u32(c).unwrap(),
            );
        }
        let mut want = String::from("x");
        let wr = rfc_encode(&v, &mut want);
        overflowed += usize::from(wr.is_err());
        let mut got = String::from("x");
        assert_eq!(
            (encode_slice(&v, &mut got), &got),
            (wr, &want),
            "encode_slice {v:?}"
        );
        let mut got = String::from("x");
        assert_eq!(
            (encode_into(v.iter().copied(), &mut got), &got),
            (wr, &want),
            "encode_into {v:?}"
        );
        // And back. Near 2^32 the decoder can overflow where the encoder did not
        // (its sum starts at the last insertion point): RFC 3492 section 6.4.
        let p = &want[1..];
        let (mut got, mut back) = (Vec::new(), Vec::new());
        let r = decode_to_vec(p, &mut got);
        assert_eq!((r, &got), (rfc_decode(p, &mut back), &back), "decode {p}");
        if wr.is_ok() && r.is_ok() {
            assert_eq!(got, v);
        }
    }
    // long labels that decode, long ones that fail part of the way, encodings that
    // overflow, some of them while stepping over code points (which the faster
    // way adds up in one step)
    let stepped_over = STEPPED_OVER.load(Ordering::Relaxed);
    assert!(
        decoded > 500 && failed > 100 && overflowed > 100 && stepped_over > 50,
        "{decoded} {failed} {overflowed} {stepped_over}"
    );
}
