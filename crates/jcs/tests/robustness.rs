//! Robustness: the parser never panics on random/adversarial text,
//! canonicalization is deterministic and idempotent, and number formatting
//! never panics and always yields a string that parses back to the same double.

use jcs::{canonicalize, format_number, parse, Error, Json, MAX_DEPTH};

fn xorshift(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

const ALPHABET: &[u8] = b"{}[]\":,0123456789-.eEtfnaul \\/uxAZ\t\n";

#[test]
fn parser_never_panics_and_canonicalize_is_idempotent() {
    let mut state = 0xa5a5_1234_dead_c0deu64;
    let rounds = 500_000;
    let mut ok = 0u64;
    for _ in 0..rounds {
        let len = (xorshift(&mut state) % 40) as usize;
        let mut v = alloc::vec::Vec::with_capacity(len);
        for _ in 0..len {
            v.push(ALPHABET[(xorshift(&mut state) as usize) % ALPHABET.len()]);
        }
        let text: alloc::string::String = v.iter().map(|&b| b as char).collect();

        let a = canonicalize(&text);
        let b = canonicalize(&text);
        assert_eq!(a, b, "canonicalization is deterministic");

        if let Ok(c1) = a {
            ok += 1;
            // Canonical output is valid JSON and canonicalizing it is a fixed point.
            assert!(parse(&c1).is_ok(), "canonical output must re-parse: {c1}");
            let c2 = canonicalize(&c1).expect("canonical output must canonicalize");
            assert_eq!(c1, c2, "canonicalization not idempotent: {c1}");
        }
    }
    println!("robustness: {rounds} random texts, parser no panic, deterministic, canonicalization idempotent ({ok} canonicalized)");
}

#[test]
fn number_formatting_never_panics_and_round_trips() {
    let mut state = 0x0123_4567_89ab_cdefu64;
    let rounds = 1_000_000;
    for _ in 0..rounds {
        let bits = xorshift(&mut state);
        let x = f64::from_bits(bits);
        let s = format_number(x);
        // For finite values, the emitted decimal must parse back to the same bits.
        if bits & 0x7ff0_0000_0000_0000 != 0x7ff0_0000_0000_0000 {
            let back: f64 = s.parse().expect("number string must parse");
            assert_eq!(back.to_bits(), x.to_bits(), "number {s} did not round-trip");
        } else {
            assert_eq!(s, "null");
        }
    }
    println!("robustness: {rounds} random doubles formatted, no panic, finite values round-trip exactly");
}

extern crate alloc;

/// At most `MAX_DEPTH` arrays and objects are open at once. One more is an
/// error of its own, not "not JSON", and takes no more stack than the limit
/// does: five million brackets are answered on a thread with 256 KiB.
#[test]
fn nesting_is_limited_and_says_so() {
    let nested = |open: &str, levels: usize, inside: &str, close: &str| {
        alloc::format!("{}{inside}{}", open.repeat(levels), close.repeat(levels))
    };
    for (open, close) in [("[", "]"), ("{\"a\":", "}"), (" [ ", " ] ")] {
        let at_the_limit = nested(open, MAX_DEPTH, "1", close);
        assert_eq!(canonicalize(&at_the_limit).as_deref(), Ok(nested(open.trim(), MAX_DEPTH, "1", close.trim()).as_str()));
        let one_more = nested(open, MAX_DEPTH + 1, "1", close);
        assert_eq!(parse(&one_more), Err(Error::TooDeep));
        assert_eq!(canonicalize(&one_more), Err(Error::TooDeep));
    }
    // arrays and objects in turn count alike
    let both = |pairs: usize| nested("[{\"k\":", pairs, "null", "}]");
    assert!(parse(&both(MAX_DEPTH / 2)).is_ok());
    assert_eq!(parse(&both(MAX_DEPTH / 2 + 1)), Err(Error::TooDeep));
    // open at once, not one after another: any number side by side
    let side_by_side = alloc::format!("[{}[]]", "[[]],".repeat(100_000));
    assert!(matches!(parse(&side_by_side), Ok(Json::Array(items)) if items.len() == 100_001));
    let last_is_deep = alloc::format!("[{}{}]", "[],".repeat(1000), nested("[", MAX_DEPTH, "", "]"));
    assert_eq!(parse(&last_is_deep), Err(Error::TooDeep));
    // what is wrong before the limit is still "not JSON"; past it nothing is looked at
    assert_eq!(parse(&alloc::format!("{}x", "[".repeat(MAX_DEPTH))), Err(Error::Json));
    assert_eq!(parse(&alloc::format!("{}x", "[".repeat(MAX_DEPTH + 1))), Err(Error::TooDeep));
    assert_eq!(parse(&"[".repeat(MAX_DEPTH)), Err(Error::Json));
    assert_eq!(alloc::format!("{} / {}", Error::Json, Error::TooDeep), "not well-formed JSON / nested deeper than 128 levels");

    let worker = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            const BRACKETS: usize = 5_000_000;
            for doc in [
                "[".repeat(BRACKETS),
                nested("[", BRACKETS, "", "]"),
                nested("{\"a\":", BRACKETS, "1", "}"),
                nested("[{\"a\":", BRACKETS / 2, "", "}]"),
            ] {
                assert_eq!(canonicalize(&doc), Err(Error::TooDeep));
            }
            // and the deepest document it reads comes back, is written and is dropped there
            let deepest = nested("[{\"a\":", MAX_DEPTH / 2 - 1, "[1,{\"b\":2}]", "}]");
            assert_eq!(canonicalize(&deepest).as_deref(), Ok(deepest.as_str()));
        })
        .unwrap();
    worker.join().expect("an answer, not a stack overflow");
    println!("robustness: nesting read up to {MAX_DEPTH} levels, TooDeep beyond; 5,000,000 brackets answered on a 256 KiB stack");
}

/// A key that comes again keeps its first place and takes the last value
/// when the document is parsed, in a small object and in one of hundreds of
/// thousands of members alike, and the big one is not read in the square of
/// its size. Such a document has no canonical form.
#[test]
fn repeated_keys_in_small_and_big_objects() {
    let Ok(Json::Object(members)) = parse(r#"{"b":1,"a":2,"b":3}"#) else { panic!("an object") };
    assert_eq!(members, [("b".into(), Json::Number(3.0)), ("a".into(), Json::Number(2.0))]);
    assert_eq!(jcs::canonicalize_value(&Json::Object(members)), r#"{"a":2,"b":3}"#);
    for repeats in [
        r#"{"b":1,"a":2,"b":3}"#,
        r#"{"a":1,"a":1}"#,
        r#"[1,{"x":{"k":null,"k":null}}]"#,
        r#"{"":0,"":0}"#,
        // the same name, written two ways
        r#"{"a":1,"\u0061":2}"#,
        r#"{"\ud83d\ude00":1,"😀":2}"#,
    ] {
        assert!(parse(repeats).is_ok(), "{repeats}");
        assert_eq!(canonicalize(repeats), Err(Error::DuplicateName), "{repeats}");
    }
    for unique in [
        r#"{"a":1,"A":2}"#,
        r#"{"a":{"k":1},"b":{"k":1}}"#,
        r#"[{"k":1},{"k":1}]"#,
        // not the same name: no normalization (RFC 8785, section 3.2.3)
        "{\"\u{e9}\":1,\"e\u{301}\":2}",
        r#"{"1":1,"1.0":2,"01":3}"#,
    ] {
        assert!(canonicalize(unique).is_ok(), "{unique}");
    }
    // the two other things I-JSON has no place for have errors of their own
    for (doc, error) in [
        ("1e999", Error::NotADouble),
        ("[-1E400]", Error::NotADouble),
        (r#"{"a":"\ud800"}"#, Error::LoneSurrogate),
        (r#""\ud800x""#, Error::LoneSurrogate),
        (r#""\ud800\u0041""#, Error::LoneSurrogate),
        (r#""\udc00""#, Error::LoneSurrogate),
        (r#""\ude00\ud83d""#, Error::LoneSurrogate),
        // not a surrogate at all: the escape itself is malformed
        (r#""\ud80""#, Error::Json),
        (r#""\ud800\u00""#, Error::Json),
    ] {
        assert_eq!(parse(doc), Err(error), "{doc}");
        assert_eq!(canonicalize(doc), Err(error), "{doc}");
    }
    assert_eq!(canonicalize(r#""\ud83d\ude00""#).as_deref(), Ok("\"\u{1f600}\""));
    assert_eq!(canonicalize("[1e308,-1e-400,9007199254740993]").as_deref(), Ok("[1e+308,0,9007199254740992]"));
    assert_eq!(
        alloc::format!("{} / {} / {}", Error::DuplicateName, Error::NotADouble, Error::LoneSurrogate),
        "an object names a member more than once (RFC 8785 takes I-JSON, where names are unique) / a number outside the range of doubles (I-JSON numbers are IEEE 754 doubles) / a \\u escape for a surrogate without its pair (I-JSON strings are Unicode text)"
    );
    // what is wrong with the document is said before what is doubtful in it
    assert_eq!(canonicalize(r#"{"a":1,"a":2"#), Err(Error::Json));
    assert_eq!(canonicalize(&alloc::format!(r#"{{"a":1,"a":{}}}"#, "[".repeat(MAX_DEPTH))), Err(Error::TooDeep));

    // Around the size at which the members are indexed: every key again, backwards.
    for keys in [1usize, 2, 31, 32, 33, 34, 64, 100] {
        let mut doc = alloc::string::String::from("{");
        for k in 0..keys {
            doc.push_str(&alloc::format!("\"k{k}\":{k},"));
        }
        for k in (0..keys).rev() {
            doc.push_str(&alloc::format!("\"k{k}\":\"again {k}\","));
        }
        doc.push_str("\"new\":null}");
        let Ok(Json::Object(members)) = parse(&doc) else { panic!("an object of {keys} keys") };
        assert_eq!(members.len(), keys + 1);
        for (k, (key, value)) in members[..keys].iter().enumerate() {
            assert_eq!((key.as_str(), value), (alloc::format!("k{k}").as_str(), &Json::String(alloc::format!("again {k}"))));
        }
        assert_eq!(members[keys], ("new".into(), Json::Null));
    }

    const KEYS: usize = 200_000;
    let mut doc = alloc::string::String::with_capacity(KEYS * 40);
    doc.push('{');
    for k in 0..KEYS {
        doc.push_str(&alloc::format!("\"k{k}\":{k},"));
    }
    for k in 0..KEYS {
        doc.push_str(&alloc::format!("\"k{k}\":-{k},"));
    }
    doc.push_str("\"last\":true}");
    let started = std::time::Instant::now();
    let Ok(Json::Object(members)) = parse(&doc) else { panic!("an object") };
    let took = started.elapsed();
    assert_eq!(members.len(), KEYS + 1);
    assert!(members[..KEYS].iter().enumerate().all(|(k, (key, value))| *key == alloc::format!("k{k}") && *value == Json::Number(-(k as f64))));
    // Comparing each new key with every member, canonicalizing this document
    // took 106 seconds here; with the index it takes a fifth of a second. The
    // bound is far from both.
    assert!(took < std::time::Duration::from_secs(30), "{took:?} for {} members", 2 * KEYS + 1);
    assert_eq!(canonicalize(&doc), Err(Error::DuplicateName));
    println!("robustness: an object of {} members with every key repeated read in {took:.2?}: first place, last value", 2 * KEYS + 1);
    println!("robustness: outside I-JSON there is no canonical form: a repeated name, a number outside the doubles, a lone surrogate (15 documents)");
}
