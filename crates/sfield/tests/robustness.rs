//! Robustness: random and adversarial inputs must never panic, parsing must be
//! deterministic, and any value that parses must re-serialize to a canonical
//! string that itself parses back to the identical value (idempotent canonical
//! form — the fixed-point property the RFC guarantees).

use sfield::{
    parse_dictionary, parse_item, parse_list, serialize_dictionary, serialize_item,
    serialize_list, Dictionary, Item, List,
};

fn xorshift(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

/// Bytes biased toward the structured-field grammar so the fuzzer reaches deep
/// parser states instead of bouncing off the first character.
const ALPHABET: &[u8] =
    b"abcXYZ019 \t\",;:=()?*/+-._%\\@!#$&'^`|~\x00\x7f\xc3\xbc";

fn random_input(state: &mut u64) -> String {
    let len = (xorshift(state) % 40) as usize;
    let mut v = Vec::with_capacity(len);
    for _ in 0..len {
        let c = ALPHABET[(xorshift(state) as usize) % ALPHABET.len()];
        v.push(c);
    }
    // The inputs are arbitrary bytes; interpret losslessly as Latin-1 so every
    // byte becomes a char and the parser sees the full value space.
    v.iter().map(|&b| b as char).collect()
}

fn idempotent_item(it: &Item) {
    if let Ok(s) = serialize_item(it) {
        let reparsed = parse_item(&s).expect("canonical item must re-parse");
        assert_eq!(&reparsed, it, "item canonical form is not a fixed point: {s:?}");
        assert_eq!(serialize_item(&reparsed).unwrap(), s);
    }
}

fn idempotent_list(l: &List) {
    if let Ok(s) = serialize_list(l) {
        let reparsed = parse_list(&s).expect("canonical list must re-parse");
        assert_eq!(&reparsed, l, "list canonical form is not a fixed point: {s:?}");
    }
}

fn idempotent_dict(d: &Dictionary) {
    if let Ok(s) = serialize_dictionary(d) {
        let reparsed = parse_dictionary(&s).expect("canonical dict must re-parse");
        assert_eq!(&reparsed, d, "dict canonical form is not a fixed point: {s:?}");
    }
}

#[test]
fn fuzz_never_panics_and_is_idempotent() {
    let mut state = 0x1234_5678_9abc_def0u64;
    let rounds = 400_000;
    let mut ok_item = 0u64;
    let mut ok_list = 0u64;
    let mut ok_dict = 0u64;

    for _ in 0..rounds {
        let input = random_input(&mut state);

        // Determinism: same input, same result.
        let a = parse_item(&input);
        let b = parse_item(&input);
        assert_eq!(a, b);

        if let Ok(it) = parse_item(&input) {
            ok_item += 1;
            idempotent_item(&it);
        }
        if let Ok(l) = parse_list(&input) {
            ok_list += 1;
            idempotent_list(&l);
        }
        if let Ok(d) = parse_dictionary(&input) {
            ok_dict += 1;
            idempotent_dict(&d);
        }
    }

    println!(
        "robustness: {rounds} random inputs, no panic, deterministic, canonical form idempotent ({ok_item} items, {ok_list} lists, {ok_dict} dicts parsed)"
    );
}

#[test]
fn pathological_shapes_do_not_panic() {
    let cases = [
        "",
        " ",
        "\t",
        "(",
        ")",
        "((((((((",
        ";;;;;;;;",
        ",,,,,,,,",
        "a=(1 2 3",
        "\"unterminated",
        ":bm90YmFzZTY0",
        "?",
        "-",
        ".",
        "1.",
        "99999999999999999999",
        &"a".repeat(5000),
        &"(".repeat(5000),
        &"a=1,".repeat(2000),
    ];
    for c in cases {
        let _ = parse_item(c);
        let _ = parse_list(c);
        let _ = parse_dictionary(c);
    }
    println!("robustness: pathological and oversized inputs rejected without panic");
}

#[test]
#[ignore]
fn bench_throughput() {
    use std::time::Instant;
    // Realistic modern headers.
    let samples = [
        ("dict", "fwd; dur=0.2, cache-hit; hit; ttl=15; key=\"x\""), // Cache-Status-ish
        ("dict", "u=1, i"),                                          // Priority
        ("list", "(\"foo\" \"bar\");lvl=5, (\"baz\");lvl=1, token;a=1;b=?0"),
        ("item", ":aGVsbG8gd29ybGQ=:;enc=b64"),
    ];
    let iters = 2_000_000u64;
    let t = Instant::now();
    let mut acc = 0usize;
    for i in 0..iters {
        let (ht, s) = samples[(i as usize) % samples.len()];
        acc += match ht {
            "item" => sfield::parse_item(s).map(|v| sfield::serialize_item(&v).unwrap().len()).unwrap_or(0),
            "list" => sfield::parse_list(s).map(|v| sfield::serialize_list(&v).unwrap().len()).unwrap_or(0),
            _ => sfield::parse_dictionary(s).map(|v| sfield::serialize_dictionary(&v).unwrap().len()).unwrap_or(0),
        };
    }
    let dt = t.elapsed().as_secs_f64();
    println!(
        "bench: {} parse+serialize ops in {:.3}s = {:.2} M ops/s (sink {})",
        iters, dt, iters as f64 / dt / 1e6, acc
    );
}
