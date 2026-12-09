//! Robustness: the JSON parser must never panic on random/adversarial input,
//! parsing is deterministic and round-trips (parse -> serialize -> parse is a
//! fixed point), and applying random patches to random documents never panics
//! and never corrupts (the result always re-serializes to parseable JSON).

use jsonpatch::{parse, patch, to_string, Json};

fn xorshift(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

const ALPHABET: &[u8] = b"{}[]\":,0123456789-.eEtfnaul /~\\\t\n ";

fn random_text(state: &mut u64, max: u64) -> alloc::string::String {
    let len = (xorshift(state) % max) as usize;
    let mut v = alloc::vec::Vec::with_capacity(len);
    for _ in 0..len {
        v.push(ALPHABET[(xorshift(state) as usize) % ALPHABET.len()]);
    }
    v.iter().map(|&b| b as char).collect()
}

#[test]
fn parser_never_panics_and_round_trips() {
    let mut state = 0x51ed_c0de_1234_5678u64;
    let rounds = 500_000;
    let mut parsed = 0u64;
    for _ in 0..rounds {
        let text = random_text(&mut state, 40);
        let a = parse(&text);
        let b = parse(&text);
        assert_eq!(a.is_ok(), b.is_ok());
        if let Ok(v) = a {
            parsed += 1;
            // serialize -> parse is a fixed point.
            let s = to_string(&v);
            let v2 = parse(&s).expect("serialized JSON must re-parse");
            assert!(v.deep_eq(&v2), "round-trip changed value: {s}");
            assert_eq!(to_string(&v2), s, "serialization not idempotent");
        }
    }
    println!("robustness: {rounds} random texts, parser no panic, deterministic, serialize round-trips ({parsed} parsed)");
}

fn random_value(state: &mut u64, depth: u32) -> Json {
    let pick = xorshift(state) % if depth >= 3 { 4 } else { 6 };
    match pick {
        0 => Json::Null,
        1 => Json::Bool(xorshift(state) & 1 == 0),
        2 => Json::Number((xorshift(state) % 1000) as f64),
        3 => Json::String(["", "a", "b", "x/y", "~"][(xorshift(state) % 5) as usize].into()),
        4 => {
            let n = (xorshift(state) % 4) as usize;
            Json::Array((0..n).map(|_| random_value(state, depth + 1)).collect())
        }
        _ => {
            let n = (xorshift(state) % 4) as usize;
            Json::Object(
                (0..n)
                    .map(|i| {
                        let k = ["a", "b", "c", "d"][i % 4];
                        (k.into(), random_value(state, depth + 1))
                    })
                    .collect(),
            )
        }
    }
}

fn random_patch(state: &mut u64) -> Json {
    let n = (xorshift(state) % 4) as usize;
    let ops = ["add", "remove", "replace", "move", "copy", "test"];
    let paths = ["", "/a", "/a/b", "/0", "/a/0", "/-", "/x~1y", "/2"];
    let mut v = alloc::vec::Vec::new();
    for _ in 0..n {
        let op = ops[(xorshift(state) as usize) % ops.len()];
        let mut m: alloc::vec::Vec<(alloc::string::String, Json)> = alloc::vec::Vec::new();
        m.push(("op".into(), Json::String(op.into())));
        m.push(("path".into(), Json::String(paths[(xorshift(state) as usize) % paths.len()].into())));
        if matches!(op, "move" | "copy") {
            m.push(("from".into(), Json::String(paths[(xorshift(state) as usize) % paths.len()].into())));
        }
        if matches!(op, "add" | "replace" | "test") {
            m.push(("value".into(), random_value(state, 2)));
        }
        v.push(Json::Object(m));
    }
    Json::Array(v)
}

#[test]
fn patch_engine_never_panics() {
    let mut state = 0xdead_beef_cafe_0001u64;
    let rounds = 300_000;
    let mut applied = 0u64;
    for _ in 0..rounds {
        let doc = random_value(&mut state, 0);
        let p = random_patch(&mut state);
        match patch(doc, &p) {
            Ok(result) => {
                applied += 1;
                // A successful patch always yields parseable, round-tripping JSON.
                let s = to_string(&result);
                let back = parse(&s).expect("patched doc must serialize to valid JSON");
                assert!(result.deep_eq(&back));
            }
            Err(_) => {}
        }
    }
    println!("robustness: {rounds} random patches on random docs, no panic ({applied} applied cleanly)");
}

extern crate alloc;
