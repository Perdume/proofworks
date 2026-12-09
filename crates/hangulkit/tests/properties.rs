//! Properties: every syllable round-trips, particles are deterministic, number words read
//! back, the official-document amount matches its shared vectors (and the gongmun engine's),
//! NFD matches Node's over every scalar value, romanization follows the official examples of
//! 「국어의 로마자 표기법」 wherever es-hangul does, and nothing panics on random input.

use std::panic::{AssertUnwindSafe, catch_unwind};

use hangulkit::*;

/// xorshift64*, seeded: the same inputs on every run.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize]
    }
    fn ch(&mut self) -> char {
        match self.below(10) {
            0..=3 => char::from_u32(0xAC00 + self.below(11172) as u32).unwrap(),
            4 | 5 => char::from_u32(0x3131 + self.below(51) as u32).unwrap(),
            6 => char::from_u32(0x1100 + self.below(256) as u32).unwrap(),
            7 => self.pick(&['a', 'Z', '1', ' ', '\t', '\u{3000}', '\u{FEFF}', '.', '/', ',']),
            8 => self.pick(&['é', '\u{301}', '😀', '𝄞', '漢', 'ﬁ', '①', '\u{1E0A}', 'Ω', '\u{0}']),
            _ => char::from_u32(self.below(0x11_0000) as u32).unwrap_or('?'),
        }
    }
    fn text(&mut self, max: u64) -> String {
        let n = self.below(max + 1);
        (0..n).map(|_| self.ch()).collect()
    }
}

#[test]
fn every_syllable_round_trips() {
    let mut n = 0;
    for cp in 0xAC00u32..=0xD7A3 {
        let c = char::from_u32(cp).unwrap();
        let s = c.to_string();
        // disassemble -> assemble
        let d = disassemble(&s);
        assert_eq!(assemble_str(&d).unwrap(), s, "{s}: {d}");
        // parts -> combine
        let p = disassemble_complete_character(&s).unwrap();
        assert_eq!(combine_character(&p.choseong.to_string(), p.jungseong, p.jongseong).unwrap(), c);
        // the extractors agree with the parts
        assert_eq!(get_choseong(&s, false), p.choseong.to_string());
        assert_eq!(get_jungseong(&s), combine_vowels(p.jungseong, ""));
        let jong = JONGSEONGS.iter().position(|j| *j == p.jongseong).unwrap();
        assert_eq!(get_jongseong(&s), JONGSEONG_JAMO[jong]);
        // removing the last jamo and typing it again gives the syllable back
        let last = d.chars().last().unwrap().to_string();
        assert_eq!(binary_assemble(&remove_last_character(&s), &last).unwrap(), s, "{s}");
        n += 1;
    }
    assert_eq!(n, 11172);
    println!(
        "properties: all 11,172 syllables round-trip (disassemble/assemble, parts/combine, extractors, remove-last/retype)"
    );
}

#[test]
fn josa_is_deterministic_and_well_formed() {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let mut n = 0;
    for _ in 0..20_000 {
        let w = r.text(6);
        for j in Josa::ALL {
            let a = josa(&w, j);
            assert_eq!(a, josa(&w, j));
            let (x, y) = j.forms();
            if w.is_empty() {
                assert_eq!(a, "");
            } else {
                let tail = &a[w.len()..];
                assert!(a.starts_with(&w) && (tail == x || tail == y), "{w:?} {j}: {a:?}");
                if !w.bytes().all(|b| b.is_ascii_uppercase()) {
                    assert_eq!(tail, josa_pick(&w, j));
                }
            }
            n += 1;
        }
    }
    println!("properties: {n} josa calls on random text deterministic and well-formed");
}

#[test]
fn number_words_read_back() {
    let mut r = Rng(42);
    let mut n = 0;
    for i in 0..30_000u64 {
        let v: u128 = match i % 4 {
            0 => r.below(10_000) as u128,
            1 => r.below(1 << 53) as u128,
            2 => (r.next() as u128 * r.next() as u128) % (GONGMUN_MAX + 1),
            _ => 10u128.pow(r.below(20) as u32) * (1 + r.below(9) as u128),
        };
        let v = v.min(GONGMUN_MAX);
        let g = gongmun_words(v).unwrap();
        assert_eq!(hangul_to_number(&g), Some(v as i128), "gongmun {v}: {g}");
        assert_eq!(
            hangul_to_number(&gongmun_amount(v).unwrap().split('(').next().unwrap().replace(',', "")),
            Some(v as i128)
        );
        let a = amount_to_hangul(&v.to_string()).unwrap();
        assert_eq!(hangul_to_number(&a), Some(v as i128), "amount {v}: {a}");
        if v < (1 << 53) {
            for spacing in [false, true] {
                let w = number_to_hangul(v as f64, spacing).unwrap();
                assert_eq!(hangul_to_number(&w), Some(v as i128), "number {v} {spacing}: {w}");
                let m = number_to_hangul_mixed(v as f64, spacing).unwrap();
                assert_eq!(hangul_to_number(&m), Some(v as i128), "mixed {v} {spacing}: {m}");
                let neg = number_to_hangul(-(v as f64), spacing).unwrap();
                assert_eq!(hangul_to_number(&neg), Some(-(v as i128)), "negative {v}: {neg}");
            }
        }
        n += 1;
    }
    // Groups of inner 1s keep their unit; without it the words would name another amount.
    for (v, want, unitless) in [
        (110_000_000i128, "일억천만", "일억천"),
        (210_000_000, "이억천만", "이억천"),
        (101_000_000, "일억백만", "일억백"),
        (
            5_130_010_089_266_335,
            "오천백삼십조백억팔천구백이십육만육천삼백삼십오",
            "오천백삼십조백팔천구백이십육만육천삼백삼십오",
        ),
    ] {
        let a = amount_to_hangul(&v.to_string()).unwrap();
        assert_eq!(a, want);
        assert_eq!(hangul_to_number(&a), Some(v), "{a}");
        assert_ne!(hangul_to_number(unitless), Some(v), "{unitless}");
    }
    for bad in ["", "점", "천천", "만억", "일이", "십백", "abc", "금원", "1만12345", "영일"] {
        assert_eq!(hangul_to_number(bad), None, "{bad}");
    }
    println!("properties: {n} numbers read back from gongmun, amount, number and mixed words");
}

fn tsv(text: &str) -> Vec<(u128, String)> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let (n, w) = l.split_once('\t').unwrap();
            (n.parse().unwrap(), w.to_string())
        })
        .collect()
}

#[test]
fn gongmun_vectors() {
    let ours = tsv(include_str!("data/amount_gongmun.tsv"));
    for (n, w) in &ours {
        assert_eq!(gongmun_words(*n).as_deref(), Some(w.as_str()), "{n}");
    }
    assert_eq!(gongmun_words(GONGMUN_MAX + 1), None);
    assert_eq!(gongmun_amount(113_560).unwrap(), "금113,560원(금일십일만삼천오백육십원)");
    // The gongmun engine (crates/gongmun) keeps its own copy; both must agree.
    let theirs =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../gongmun/tests/data/amount_gongmun.tsv"))
            .map(|t| tsv(&t))
            .unwrap_or_default();
    for (n, w) in &theirs {
        assert_eq!(gongmun_words(*n).as_deref(), Some(w.as_str()), "gongmun vector {n}");
    }
    // Where no 1 sits inside a group, es-hangul's amountToHangul and the official spelling agree.
    let mut r = Rng(7);
    let mut same = 0;
    for _ in 0..50_000 {
        let v = (r.next() as u128 * r.next() as u128) % (GONGMUN_MAX + 1) / 10u128.pow(r.below(20) as u32);
        let s = v.to_string();
        let inner_one = s.bytes().enumerate().any(|(i, b)| b == b'1' && i > 0 && (s.len() - 1 - i) % 4 != 0);
        if !inner_one {
            assert_eq!(amount_to_hangul(&s).unwrap(), gongmun_words(v).unwrap(), "{v}");
            same += 1;
        }
    }
    println!(
        "properties: {} shared gongmun vectors, {} from crates/gongmun, {same} amounts equal to es-hangul's amountToHangul where no 1 sits inside a group",
        ours.len(),
        theirs.len()
    );
}

/// FNV-1a 64 over the UTF-8 NFD of every scalar value, each followed by 0xFF: the same digest
/// research/hangulkit/nfd_digest.mjs computes with Node's `String.prototype.normalize`.
/// The examples of 「국어의 로마자 표기법」 (tests/data/romaja-official.tsv, from the National
/// Institute of Korean Language): hangulkit must give es-hangul's answer for each, and each row's
/// class must follow from the official romanization and that answer. Rows that differ carry the
/// rule es-hangul does not model (parts of speech, names, place-name units, transliteration).
#[test]
fn romanization_follows_official_examples() {
    let data = include_str!("data/romaja-official.tsv");
    let (mut same, mut hyphen, mut differs) = (0, 0, 0);
    let mut reasons = std::collections::BTreeMap::<&str, usize>::new();
    for line in data.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        let [article, word, _pron, official, es, class, reason] = f[..] else { panic!("bad row {line:?}") };
        let got = match romanize(word) {
            Ok(s) => s,
            Err(e) => format!("!{}", e.message()),
        };
        assert_eq!(got, es, "romanize({word:?}) differs from es-hangul");
        let lower = official.to_lowercase();
        let want = if lower == es {
            "same"
        } else if lower.replace('-', "") == es {
            "same-hyphen"
        } else {
            "differs"
        };
        assert_eq!(class, want, "{word}: class");
        match class {
            "same" => same += 1,
            "same-hyphen" => hyphen += 1,
            _ => {
                assert!(reason.len() > 10, "{word}: a difference needs a reason");
                differs += 1;
                *reasons.entry(article).or_default() += 1;
            }
        }
    }
    assert!(same + hyphen + differs >= 90);
    let by: Vec<String> = reasons.iter().map(|(a, n)| format!("{a} {n}")).collect();
    println!(
        "romaja: {} official examples: {same} identical, {hyphen} identical without the optional hyphen, {differs} differ with a recorded rule ({})",
        same + hyphen + differs,
        by.join(", ")
    );
}

#[test]
fn nfd_matches_node_on_every_scalar() {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut changed = 0;
    let mut buf = [0u8; 4];
    for cp in 0..=0x10_FFFFu32 {
        let Some(c) = char::from_u32(cp) else { continue };
        let s = c.encode_utf8(&mut buf);
        let d = nfd::nfd(s);
        if d != *s {
            changed += 1;
        }
        for b in d.bytes().chain([0xFF]) {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    let want = include_str!("data/nfd-digest.txt").trim();
    assert_eq!(format!("{h:016x}"), want, "NFD differs from Node's (Unicode {:?})", nfd::UNICODE_VERSION);
    println!("properties: NFD of all 1,112,064 scalar values equals Node's ({changed} change), digest {want}");
}

#[test]
fn nothing_panics() {
    let mut r = Rng(0xDEAD_BEEF);
    let mut calls = 0u64;
    let n: u64 = std::env::var("HANGULKIT_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
    for _ in 0..n {
        let a = r.text(12);
        let b = r.text(4);
        let x = f64::from_bits(r.next());
        let y = r.pick(&[0.0, 1.0, 30.0, 99.0, 100.0, 1e21, -1.0, 0.5, f64::NAN, f64::INFINITY, 123456789.0]);
        let q = r.next() as u128 * r.next() as u128;
        let res = catch_unwind(AssertUnwindSafe(|| {
            let _ = disassemble(&a);
            let _ = disassemble_to_groups(&a);
            let _ = disassemble_complete_character(&a);
            let _ = assemble(&[a.as_str(), b.as_str()]);
            let _ = combine_character(&a, &b, &b);
            let _ = combine_vowels(&a, &b);
            let _ = binary_assemble(&a, &b);
            let _ = binary_assemble_characters(&a, &b);
            let _ = get_choseong(&a, true);
            let _ = get_choseong(&a, false);
            let _ = get_jungseong(&a);
            let _ = get_jongseong(&a);
            let _ = has_batchim(&a, BatchimKind::Single);
            let _ = remove_last_character(&a);
            for j in Josa::ALL {
                let _ = josa(&a, j);
            }
            let _ = convert_qwerty_to_hangul(&a);
            let _ = convert_hangul_to_qwerty(&a);
            let _ = amount_to_hangul(&a);
            let _ = amount_to_hangul_number(x);
            let _ = number_to_hangul(x, true);
            let _ = number_to_hangul_mixed(x, false);
            let _ = days(y);
            let _ = susa(y, true);
            let _ = seosusa(y);
            let _ = seosusa(x);
            let _ = gongmun_words(q);
            let _ = hangul_to_number(&a);
            let _ = standardize_pronunciation(&a, true);
            let _ = romanize(&a);
            let _ = choseong_includes(&a, &b);
            let _ = hangul_includes(&a, &b);
        }));
        assert!(res.is_ok(), "panic on {a:?} / {b:?} / {x:?} / {y:?} / {q}");
        calls += 1;
    }
    println!("properties: {calls} rounds of every function on random text and numbers, no panic");
}
