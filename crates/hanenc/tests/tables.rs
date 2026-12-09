//! The CP949 and normalization tables against digests of the references
//! (research/hanenc/oracle.py: WHATWG index = Chromium TextDecoder, Node ICU 78).
mod common;
use common::{Sha256, put_chars, recorded, scalars};
use hanenc::{cp437, cp949, normalize};

fn check(name: &str, items: usize, h: Sha256) {
    let (n, digest) = recorded(name);
    assert_eq!(items, n, "{name}: item count");
    assert_eq!(h.hex(), digest, "{name}: digest differs from the reference");
    println!("tables: {name}: {items} items match the reference digest");
}

#[test]
fn cp949_decode_all_pairs() {
    let mut h = Sha256::new();
    let mut n = 0;
    for lead in 0x81..=0xFEu8 {
        for trail in 0..=0xFFu8 {
            put_chars(&mut h, &cp949::decode(&[lead, trail]).text);
            n += 1;
        }
    }
    check("cp949-decode-pairs", n, h);
}

#[test]
fn cp949_decode_single_bytes() {
    let mut h = Sha256::new();
    for b in 0..=0xFFu8 {
        put_chars(&mut h, &cp949::decode(&[b]).text);
    }
    check("cp949-decode-single", 256, h);
}

#[test]
fn cp949_encode_every_scalar() {
    let mut h = Sha256::new();
    let mut n = 0;
    let mut mapped = 0;
    for c in scalars() {
        match cp949::encode_char(c) {
            None => h.update(&[0]),
            Some((b, len)) => {
                h.update(&[len as u8]);
                h.update(&b[..len]);
                mapped += 1;
            }
        }
        n += 1;
    }
    assert_eq!(mapped, 128 + cp949::MAPPED_CODES);
    check("cp949-encode-scalars", n, h);
}

#[test]
fn cp949_round_trip_every_code() {
    let mut codes = 0;
    for lead in 0x81..=0xFEu8 {
        for trail in 0x41..=0xFEu8 {
            if let Some(c) = cp949::decode_pair(lead, trail) {
                assert_eq!(cp949::encode_char(c), Some(([lead, trail], 2)));
                codes += 1;
            }
        }
    }
    assert_eq!(codes, 17048);
    let hangul = ('\u{AC00}'..='\u{D7A3}').filter(|&c| cp949::can_encode(c)).count();
    let ksx = ('\u{AC00}'..='\u{D7A3}').filter(|&c| cp949::is_ksx1001(c)).count();
    assert_eq!((hangul, ksx), (11172, 2350));
    println!("tables: cp949 round trip: 17048 codes; 11172 Hangul syllables, 2350 of them in KS X 1001");
}

#[test]
fn cp437_every_byte() {
    let mut h = Sha256::new();
    for b in 0..=0xFFu8 {
        let c = cp437::decode_byte(b);
        put_chars(&mut h, &c.to_string());
        assert_eq!(cp437::encode_char(c), Some(b));
    }
    check("cp437-decode-single", 256, h);
}

fn norm_digest(name: &str, f: fn(&str) -> String) {
    let mut h = Sha256::new();
    let mut n = 0;
    let mut buf = [0u8; 4];
    for c in scalars() {
        put_chars(&mut h, &f(c.encode_utf8(&mut buf)));
        n += 1;
    }
    check(name, n, h);
}

#[test]
fn nfc_every_scalar() {
    norm_digest("nfc-scalars", normalize::nfc);
}
#[test]
fn nfd_every_scalar() {
    norm_digest("nfd-scalars", normalize::nfd);
}
#[test]
fn nfkc_every_scalar() {
    norm_digest("nfkc-scalars", normalize::nfkc);
}
#[test]
fn nfkd_every_scalar() {
    norm_digest("nfkd-scalars", normalize::nfkd);
}
