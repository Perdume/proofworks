//! Robustness: random byte strings must never panic the decoder, decoding must
//! be deterministic, and whenever a value decodes its Core-Deterministic
//! re-encoding must (a) decode back to an equal value and (b) be a byte-exact
//! fixed point of encode(decode(..)). Also: every deterministic encoding must
//! decode back to the identical value (encode is injective enough to round-trip).

use cbor::{decode, decode_prefix, encode, Value};

fn xorshift(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

fn random_bytes(state: &mut u64) -> Vec<u8> {
    let len = (xorshift(state) % 24) as usize;
    let mut v = Vec::with_capacity(len);
    for _ in 0..len {
        v.push((xorshift(state) & 0xff) as u8);
    }
    v
}

#[test]
fn fuzz_decoder_never_panics() {
    let mut state = 0x0bad_f00d_dead_beefu64;
    let rounds = 500_000;
    let mut decoded = 0u64;

    for _ in 0..rounds {
        let input = random_bytes(&mut state);

        // Determinism: equal results compared via canonical bytes (Value's
        // derived PartialEq treats NaN != NaN, so bytes are the stable witness).
        let a = decode(&input);
        let b = decode(&input);
        assert_eq!(a.is_ok(), b.is_ok());
        if let (Ok(va), Ok(vb)) = (&a, &b) {
            assert_eq!(encode(va), encode(vb));
        }

        // decode_prefix must never consume more than it is given.
        if let Ok((_, n)) = decode_prefix(&input) {
            assert!(n <= input.len());
        }

        if let Ok(v) = decode(&input) {
            decoded += 1;
            // Deterministic encoding is a byte-exact fixed point.
            let c1 = encode(&v);
            let v2 = decode(&c1).expect("canonical bytes must decode");
            let c2 = encode(&v2);
            assert_eq!(c1, c2, "canonical encoding not idempotent");
        }
    }

    println!(
        "robustness: {rounds} random byte strings, no panic, deterministic, canonical encoding idempotent ({decoded} decoded)"
    );
}

#[test]
fn constructed_values_round_trip() {
    // A spread of constructed values exercises the encoder's width selection
    // and map sorting; each must survive encode -> decode unchanged, and the
    // re-encoding must be a fixed point.
    let mut state = 0xf00dd00dc0ffee11u64;
    let rounds = 200_000;
    for _ in 0..rounds {
        let v = random_value(&mut state, 0);
        let bytes = encode(&v);
        let back = decode(&bytes).expect("constructed value must decode");
        let bytes2 = encode(&back);
        assert_eq!(bytes, bytes2, "re-encode differs for {v:?}");
    }
    println!("robustness: {rounds} constructed values survive encode -> decode -> encode unchanged");
}

fn random_value(state: &mut u64, depth: u32) -> Value {
    let pick = xorshift(state) % if depth >= 3 { 9 } else { 13 };
    match pick {
        0 => Value::Unsigned(xorshift(state)),
        1 => Value::Negative(xorshift(state)),
        2 => Value::ByteString((0..(xorshift(state) % 6)).map(|_| (xorshift(state) & 0xff) as u8).collect()),
        3 => Value::text(["", "a", "key", "water", "a long-ish string"][(xorshift(state) % 5) as usize]),
        4 => Value::Bool(xorshift(state) & 1 == 0),
        5 => Value::Null,
        6 => Value::Undefined,
        7 => Value::Simple((xorshift(state) & 0xff) as u8),
        8 => {
            // A float whose magnitude ranges across half/single/double widths.
            let bits = xorshift(state);
            Value::Float(f64::from_bits(bits))
        }
        9 => {
            let n = (xorshift(state) % 4) as usize;
            Value::Array((0..n).map(|_| random_value(state, depth + 1)).collect())
        }
        10 => {
            let n = (xorshift(state) % 4) as usize;
            Value::Map((0..n).map(|_| (random_value(state, depth + 1), random_value(state, depth + 1))).collect())
        }
        11 => Value::Tag(xorshift(state) % 100, alloc::boxed::Box::new(random_value(state, depth + 1))),
        _ => Value::Unsigned((xorshift(state) % 24) as u64),
    }
}

extern crate alloc;
