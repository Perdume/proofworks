//! The three profile programs agree: pair-state DP, convolution (weighted-sum
//! schemes) and brute-force enumeration.
use checkdigit::profile::{ErrorClass, Layout};
use checkdigit::{Lengths, Scheme, ALL};

const CLASSES: [ErrorClass; 6] = ErrorClass::ALL;

#[test]
fn pairs_equal_brute_force() {
    let mut checked = 0;
    for &s in ALL {
        if s == Scheme::Iban {
            continue;
        }
        let ns: Vec<usize> = match s.lengths() {
            Lengths::Fixed(n) => vec![n],
            Lengths::Range(a, _) => (a..a + 4).collect(),
        };
        for n in ns {
            let l = Layout::new(s, n).unwrap();
            let Ok(b) = l.profile_brute(&CLASSES, 2_000_000) else { continue };
            if l.states() > 128 {
                // the pair table would be large; the affine path is compared below
                continue;
            }
            let p = l.profile_pairs(&CLASSES).unwrap();
            assert_eq!(p, b, "{} n={n}", s.name());
            checked += 1;
        }
    }
    println!("robustness: pair-state DP == brute force on {checked} (scheme, length) cases");
}

#[test]
fn affine_equals_pairs_and_brute() {
    let mut checked = 0;
    for &s in &[Scheme::Mod11_2, Scheme::Mod37_2, Scheme::Mod97_10, Scheme::Mod661_26, Scheme::Mod1271_36] {
        for n in 2..9 {
            let Ok(l) = Layout::new(s, n) else { continue };
            let a = l.profile_affine(&CLASSES).unwrap();
            if l.states() <= 128 {
                assert_eq!(a, l.profile_pairs(&CLASSES).unwrap(), "{} n={n}", s.name());
            }
            if let Ok(b) = l.profile_brute(&CLASSES, 3_000_000) {
                assert_eq!(a, b, "{} n={n} brute", s.name());
            }
            checked += 1;
        }
    }
    for (cc, bban) in [("DE", "4n"), ("GB", "1a2n"), ("NL", "2a1n"), ("XK", "3n")] {
        let l = Layout::iban(cc, bban).unwrap();
        let a = l.profile_affine(&CLASSES).unwrap();
        assert_eq!(a, l.profile_pairs(&CLASSES).unwrap(), "iban {cc}");
        assert_eq!(a, l.profile_brute(&CLASSES, 3_000_000).unwrap(), "iban {cc} brute");
        checked += 1;
    }
    println!("robustness: convolution == pair DP / brute force on {checked} cases");
}

#[test]
fn iban_layout_matches_direct_validation() {
    // the fixed-width automaton accepts exactly the strings the direct
    // rearrange-and-mod-97 validation accepts
    let l = Layout::iban("GB", "4a6n").unwrap();
    let mut x: u64 = 0x9e3779b97f4a7c15;
    let mut agree = 0;
    for _ in 0..20000 {
        let mut s = Vec::new();
        for i in 0..l.n {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let a = l.allowed(i);
            s.push(a[(x % a.len() as u64) as usize]);
        }
        let text = String::from_utf8(s.clone()).unwrap();
        assert_eq!(l.accepts(&s), Scheme::Iban.validate(&text).is_ok(), "{text}");
        agree += 1;
    }
    // and valid ones are found: complete() output is accepted
    let full = Scheme::Iban.complete("GBWEST123456").unwrap();
    assert!(l.accepts(full.as_bytes()));
    println!("robustness: IBAN layout automaton == direct validation on {agree} random strings");
}

#[test]
fn known_facts() {
    let p = |s: Scheme, n: usize| Layout::new(s, n).unwrap().profile(&CLASSES).unwrap();
    // Luhn misses exactly 09 <-> 90 among adjacent transpositions: 2 of 90 ordered pairs
    let l = p(Scheme::Luhn, 8);
    assert_eq!(l.classes[0].undetected, 0);
    let t = l.classes[1];
    assert_eq!(t.undetected * 90, t.total * 2, "luhn transpositions {t:?}");
    // Verhoeff and Damm catch every single error and adjacent transposition
    for s in [Scheme::Verhoeff, Scheme::Damm] {
        for n in 3..10 {
            let r = p(s, n);
            assert_eq!(r.classes[0].undetected, 0, "{} single", s.name());
            assert_eq!(r.classes[1].undetected, 0, "{} transposition", s.name());
        }
    }
    // ISBN-10 (prime modulus, distinct weights) catches every single error and transposition
    let r = p(Scheme::Isbn10, 10);
    assert_eq!((r.classes[0].undetected, r.classes[1].undetected, r.classes[3].undetected), (0, 0, 0));
    // cd36 catches the five classes at every length; cd32 too
    for s in [Scheme::Cd32, Scheme::Cd36] {
        for n in 2..13 {
            let r = p(s, n);
            for c in &r.classes[..5] {
                assert_eq!(c.undetected, 0, "{} n={n} {:?}", s.name(), c.class);
            }
        }
    }
    // q10-l3 catches the five classes
    let r = p(Scheme::Q10L3, 3);
    assert!(r.classes[..5].iter().all(|c| c.undetected == 0), "{r:?}");
    assert_eq!(r.words, 100);
    // q10-l4 catches single errors, transpositions and twin errors (Verhoeff 1969's 4-digit question)
    let r = p(Scheme::Q10L4, 4);
    assert_eq!(r.words, 1000);
    assert!(r.classes[..3].iter().all(|c| c.undetected == 0), "{r:?}");
    assert!(r.classes[3].undetected > 0 && r.classes[4].undetected > 0);
    println!("documented: Luhn 2/90 transpositions, Verhoeff/Damm/ISBN-10 facts, cd32/cd36 all five classes n=2..12, q10-l3 all five, q10-l4 single+transposition+twin");
}
