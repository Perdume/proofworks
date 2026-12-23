//! Any string: no panic, a cheapest sequence that covers exactly the scored
//! characters, findings inside the password and known, JSON that is one valid
//! line; and a cost bounded by the 100 characters scored, also on inputs
//! built to be slow.
mod common;

use common::*;
use pwko::{LIMIT, Profile, Pwko, RULES, Report};
use std::time::{Duration, Instant};

fn invariants(pw: &Pwko, s: &str) -> Report {
    let r = pw.check(s);
    let chars: Vec<char> = s.chars().collect();
    assert_eq!(r.chars, chars.len());
    assert_eq!(r.analyzed, chars.len().min(LIMIT));
    assert!(r.score <= 4, "{s:?}");
    assert!(r.guesses >= 1.0 && r.guesses.is_finite(), "{s:?}: guesses {}", r.guesses);
    assert!(r.guesses_log10 >= 0.0 && r.guesses_log10.is_finite(), "{s:?}");
    let mut at = 0;
    for m in &r.sequence {
        assert_eq!(m.i, at, "{s:?}: gap or overlap in the sequence");
        assert!(m.j >= m.i && m.guesses >= 1.0, "{s:?}");
        assert_eq!(m.token, chars[m.i..=m.j].iter().collect::<String>(), "{s:?}");
        at = m.j + 1;
    }
    assert_eq!(at, r.analyzed, "{s:?}: the sequence does not cover the password");
    for min in [0, 3, 4] {
        let fs = r.findings(min);
        for f in &fs {
            assert!(RULES.iter().any(|(rule, _, _)| *rule == f.rule), "{s:?}: unknown rule {}", f.rule);
            assert!(!f.message.is_empty() && !f.message.contains('\n'));
            if let Some((a, b)) = f.span {
                assert!(a < b && b <= r.analyzed, "{s:?}: span {a}..{b}");
                assert_eq!(f.token, chars[a..b].iter().collect::<String>());
            }
        }
        assert_eq!(fs.iter().filter(|f| f.rule == "pwko/weak").count(), usize::from(r.score < min));
    }
    let j = r.json();
    assert!(!j.contains('\n') && !j.contains('\r') && json_ok(&j), "{s:?}: bad JSON {j}");
    for f in r.findings(4) {
        assert!(json_ok(&pwko::json::finding(&f)), "{s:?}");
    }
    r
}

const PIECES: &[&str] = &[
    "dkssud",
    "tkfkdgo",
    "rlaalstn",
    "Rlaalsgp",
    "gksrmf",
    "qlalfqjsgh",
    "ㅂㅈㄷㄱ",
    "ㅁㄴㅇㄹ",
    "사랑해",
    "안녕",
    "김민수",
    "kim",
    "minsu",
    "lee",
    "park",
    "saranghae",
    "1q2w3e4r",
    "qwer",
    "asdf",
    "zxcv",
    "1234",
    "0000",
    "010",
    "-",
    ".",
    "/",
    " ",
    "년",
    "월",
    "일",
    "생일",
    "950315",
    "19881225",
    "1988",
    "88",
    "0315",
    "01012345678",
    "02-123-4567",
    "9503151234567",
    "가나다",
    "ㅋㅋㅋ",
    "하하",
    "일이삼",
    "P@ss",
    "w0rd",
    "!@#$",
    "4@3$",
    "Ab",
    "ㄳ",
    "ㅘ",
    "\u{1100}\u{1161}",
    "e\u{301}",
    "😀",
    "\u{0}",
    "\t",
    "\n",
    "\u{2028}",
    "\"",
    "\\",
    "İ",
    "ß",
    "Σ",
    "ǅ",
    "\u{ffff}",
    "\u{10ffff}",
    "가\u{11a8}",
    "Ｑ",
    "١٢٣",
];

fn random_password(rng: &mut Rng) -> String {
    let mut s = String::new();
    let n = rng.range(0, 12);
    for _ in 0..n {
        match rng.below(10) {
            0 => s.push(char::from_u32(rng.range(0x20, 0x7e) as u32).unwrap()),
            1 => s.push(char::from_u32(rng.range(0xAC00, 0xD7A3) as u32).unwrap()),
            2 => s.push(char::from_u32(rng.range(0x3131, 0x3163) as u32).unwrap()),
            3 => {
                let c = rng.range(0, 0x10FFFF) as u32;
                s.push(char::from_u32(c).unwrap_or('?'));
            }
            4 => s.push_str(&rng.range(0, 99_999_999).to_string()),
            _ => s.push_str(rng.pick(PIECES)),
        }
    }
    s
}

fn mutate(rng: &mut Rng, s: &str) -> String {
    let mut c: Vec<char> = s.chars().collect();
    for _ in 0..1 + rng.below(4) {
        let at = rng.below(c.len() as u64 + 1) as usize;
        match rng.below(4) {
            0 if !c.is_empty() => {
                c.remove(at.min(c.len() - 1));
            }
            1 => {
                let p: Vec<char> = rng.pick(PIECES).chars().collect();
                c.splice(at..at, p);
            }
            2 if !c.is_empty() => {
                let i = at.min(c.len() - 1);
                c[i] = if c[i].is_ascii_lowercase() { c[i].to_ascii_uppercase() } else { 'x' };
            }
            _ => c.truncate(at),
        }
    }
    c.into_iter().collect()
}

#[test]
fn random_and_mutated_passwords_keep_the_invariants() {
    let n = env_usize("PWKO_FUZZ", 20_000);
    let korean = Pwko::new();
    let zx = Pwko::zxcvbn();
    let mut rng = Rng(env_usize("PWKO_SEED", 11) as u64);
    let mut last = String::from("dkssud950315");
    for i in 0..n {
        let s = if i % 3 == 0 { mutate(&mut rng, &last) } else { random_password(&mut rng) };
        let a = invariants(&korean, &s);
        invariants(&zx, &s);
        // the same password gives the same report
        if i % 97 == 0 {
            assert_eq!(korean.check(&s), a);
        }
        last = s;
    }
    assert_eq!(korean.profile(), Profile::Korean);
    println!(
        "robustness: {n} random and mutated passwords in both profiles: no panic, sequence covers the scored characters, findings inside, JSON one valid line"
    );
}

#[test]
fn empty_and_edge_passwords() {
    let pw = Pwko::new();
    let r = invariants(&pw, "");
    assert_eq!((r.score, r.guesses, r.sequence.len()), (0, 1.0, 0));
    for s in ["\u{0}", " ", "\n", "가", "ㄱ", "a", "\u{10ffff}", "\u{301}", "😀😀😀"] {
        invariants(&pw, s);
    }
    // Only the first LIMIT characters are scored; the rest is reported.
    let long: String = "가".repeat(LIMIT + 5);
    let r = invariants(&pw, &long);
    assert_eq!((r.chars, r.analyzed), (LIMIT + 5, LIMIT));
    assert!(r.findings(3).iter().any(|f| f.rule == "pwko/truncated"));
}

fn best_of_3(f: &mut dyn FnMut()) -> Duration {
    (0..3)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed()
        })
        .min()
        .unwrap()
}

#[test]
fn cost_is_bounded_by_the_scored_characters() {
    let pw = Pwko::new();
    let slow: Vec<String> = vec![
        "a".repeat(LIMIT),
        "1".repeat(LIMIT),
        "ab".repeat(LIMIT / 2),
        "가".repeat(LIMIT),
        "ㅋ".repeat(LIMIT),
        "qwerty".repeat(17),
        "1q2w3e4r".repeat(13),
        "19881225".repeat(13),
        "4@8({[<3^6!|170$5+7%2".repeat(5),
        "dkssud".repeat(17),
        "rlaalstn".repeat(13),
        "RLAALSTN".repeat(13),
        "kimminsu".repeat(13),
        "010".repeat(34),
        "1.2.3.4.5.6.7.8.9.".repeat(6),
        "가나다라마바사아자차카타파하".repeat(8),
        "사랑해".repeat(34),
        (0..LIMIT).map(|i| char::from_u32(0xAC00 + (i as u32 * 7919) % 11172).unwrap()).collect(),
        (0..LIMIT).map(|i| char::from(b'0' + (i * 7 % 10) as u8)).collect(),
    ];
    let mut worst = (Duration::ZERO, String::new());
    for s in &slow {
        let t = best_of_3(&mut || {
            invariants(&pw, s);
        });
        if t > worst.0 {
            worst = (t, s.chars().take(12).collect());
        }
    }
    let bound = if cfg!(debug_assertions) { Duration::from_secs(5) } else { Duration::from_millis(250) };
    assert!(worst.0 < bound, "{:?} takes {:?}", worst.1, worst.0);

    // One huge password costs what its first LIMIT characters cost, plus a
    // pass to count characters.
    let huge: String = "dkssud950315가".repeat(8 << 20 >> 4);
    let head: String = huge.chars().take(LIMIT).collect();
    let t_head = best_of_3(&mut || {
        pw.check(&head);
    });
    let t_count = best_of_3(&mut || {
        assert!(huge.chars().count() > LIMIT);
    });
    let t_huge = best_of_3(&mut || {
        pw.check(&huge);
    });
    assert!(
        t_huge < 3 * (t_head + t_count) + Duration::from_millis(5),
        "huge {t_huge:?}, head {t_head:?}, count {t_count:?}"
    );
    println!(
        "robustness: {} inputs built to be slow, the slowest {:?} ({:?}…); one {} MB password {:?} = first {LIMIT} characters {:?} + counting {:?}",
        slow.len(),
        worst.0,
        worst.1,
        huge.len() >> 20,
        t_huge,
        t_head,
        t_count
    );
}
