//! Agreement with reference implementations: tests/data/oracle.tsv is written
//! by research/secretscan/oracle.py (CPython zlib, the RFC 4880 CRC-24
//! routine, BIP-173/350 vectors and reference code, CPython int and base64,
//! pymacaroons 0.13.0). `make verify-full` re-derives the file and diffs it.
//!
//! Token-shaped values are stored without their prefix; the prefix is added
//! here, at run time.
use secretscan::bignum::Big;
use secretscan::check::{Crc62, b64_decode, bech32_bytes, bech32_ok, crc24, crc62_check};
use secretscan::{Kind, Options, Verdict, scan};

fn unhex(s: &str) -> Vec<u8> {
    assert!(s.len() % 2 == 0, "{s}");
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn big(s: &str) -> Big {
    let s = if s.len() % 2 == 1 {
        format!("0{s}")
    } else {
        s.to_string()
    };
    Big::from_be(&unhex(&s))
}

fn hex(b: &Big) -> String {
    let s: String = b.to_be().iter().map(|x| format!("{x:02x}")).collect();
    let t = s.trim_start_matches('0');
    if t.is_empty() { "0".into() } else { t.into() }
}

fn one(doc: &str) -> (Kind, Verdict, &'static str, String) {
    let f = scan(doc, &Options::default());
    assert_eq!(f.len(), 1, "{doc}");
    assert_eq!(f[0].span, 0..doc.len(), "{doc}");
    (f[0].kind, f[0].verdict, f[0].code, f[0].why.clone())
}

#[test]
fn oracle_agreement() {
    let data = include_str!("data/oracle.tsv");
    let mut n = std::collections::BTreeMap::<&str, usize>::new();
    let (mut ok, mut edit, mut bad) = (0, 0, 0);
    for line in data.lines().filter(|l| !l.starts_with('#')) {
        let c: Vec<&str> = line.split('\t').collect();
        *n.entry(c[0]).or_default() += 1;
        match c[0] {
            "crc62" => {
                let s = c[1].as_bytes();
                let repairs: Vec<&str> = c[3].split(',').filter(|x| !x.is_empty()).collect();
                let got = crc62_check(s);
                match (c[2], got) {
                    ("ok", Crc62::Ok) => ok += 1,
                    ("edit", Crc62::OneEdit(p, ch)) => {
                        let r = format!("{p}:{}", ch as char);
                        assert!(
                            repairs.contains(&r.as_str()),
                            "{}: {r} not in {repairs:?}",
                            c[1]
                        );
                        edit += 1;
                    }
                    ("bad", Crc62::Bad) => bad += 1,
                    (want, got) => panic!("{}: oracle {want}, crc62_check {got:?}", c[1]),
                }
                let (code, verdict) = match c[2] {
                    "ok" => ("crc32", Verdict::Valid),
                    "edit" => ("one-edit", Verdict::Unverifiable),
                    _ => ("crc32-mismatch", Verdict::Invalid),
                };
                for (pre, kind) in [("ghp_", Kind::Github), ("npm_", Kind::Npm)] {
                    let t = format!("{pre}{}", c[1]);
                    let (k, v, cd, _) = one(&t);
                    assert_eq!((k, v, cd), (kind, verdict, code), "{t}");
                }
            }
            "crc24" => {
                let want = u32::from_str_radix(c[2], 16).unwrap();
                assert_eq!(crc24(&unhex(c[1])), want, "crc24 {}", c[1]);
            }
            "bech32" => {
                let want = match c[3] {
                    "nochar" => None,
                    "bad" => Some(false),
                    _ => Some(true),
                };
                assert_eq!(
                    bech32_ok(c[1].as_bytes(), c[2].as_bytes()),
                    want,
                    "{}1{}",
                    c[1],
                    c[2]
                );
            }
            "age" => {
                let part = c[1];
                assert_eq!(
                    bech32_ok(b"age-secret-key-", part.as_bytes()),
                    Some(true),
                    "{part}"
                );
                assert_eq!(
                    bech32_bytes(&part.as_bytes()[..part.len() - 6]).unwrap(),
                    unhex(c[2]),
                    "{part}"
                );
                let t = format!("AGE-SECRET-KEY-1{part}");
                let (k, v, cd, _) = one(&t);
                assert_eq!((k, v, cd), (Kind::Age, Verdict::Valid, "bech32"), "{t}");
            }
            "mul" => assert_eq!(hex(&big(c[1]).mul(&big(c[2]))), c[3], "{line}"),
            "sub" => assert_eq!(hex(&big(c[1]).sub(&big(c[2])).unwrap()), c[3], "{line}"),
            "divrem" => {
                let (q, r) = big(c[1]).divrem(&big(c[2])).unwrap();
                assert_eq!(
                    (hex(&q), hex(&r)),
                    (c[3].to_string(), c[4].to_string()),
                    "{line}"
                );
            }
            "modpow" => assert_eq!(
                hex(&big(c[1]).modpow(&big(c[2]), &big(c[3]))),
                c[4],
                "{line}"
            ),
            "b64" => assert_eq!(b64_decode(c[1].as_bytes()), Some(unhex(c[2])), "{line}"),
            "mac" => {
                let t = format!("pypi-{}", c[1]);
                let (k, v, cd, why) = one(&t);
                assert_eq!(
                    (k, v, cd),
                    (Kind::Pypi, Verdict::Unverifiable, "macaroon"),
                    "{t}"
                );
                let want = format!("발급처 {}, 제한 조건 {}개", c[2], c[3]);
                assert!(why.contains(&want), "{why} / {want}");
            }
            other => panic!("unknown oracle section {other}"),
        }
    }
    let g = |k: &str| n.get(k).copied().unwrap_or(0);
    assert!(g("crc62") >= 800 && g("mac") >= 40 && g("age") >= 60 && g("bech32") >= 60);
    println!(
        "oracle: {} CRC-32/base62 bodies agree with CPython zlib ({ok} valid, {edit} one-edit with the repair \
         brute force found, {bad} beyond one edit), {} CRC-24 (RFC 4880), {} BIP-173/350 vectors + {} age keys, \
         {} bignum ops (CPython int), {} base64, {} pymacaroons 0.13.0 PyPI macaroons: 0 mismatches",
        g("crc62"),
        g("crc24"),
        g("bech32"),
        g("age"),
        g("mul") + g("sub") + g("divrem") + g("modpow"),
        g("b64"),
        g("mac")
    );
}
