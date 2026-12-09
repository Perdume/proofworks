//! UTS #46 processing is idempotent and ToASCII/ToUnicode reach a fixed point:
//! for every input ToASCII accepts, a = ToASCII(x) satisfies ToASCII(a) == a,
//! ToUnicode(a) has no error and ToASCII(ToUnicode(a)) == a.
use idnaguard::uts46::{self, Config, Error};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

const POOL: &str = "abcxyz019-.ABCXYZàéößÿÀÉÖẞ\u{300}\u{301}\u{308}\u{327}αβγσςΣΌάΐабвЁЙאבגשת\u{5b0}ابتة\u{64b}\u{660}\u{661}\u{6f0}कखग\u{94d}\u{93c}\u{200c}\u{200d}\u{ad}\u{200b}\u{3002}\u{ff0e}가각例え日本テスト・ー\u{30fb}ＡＢｃ１－ﬁ㎏①ǅ\u{b7}l\u{375}☕😀\u{370}\u{1e9e}";

#[test]
fn to_ascii_to_unicode_fixed_point() {
    let pool: Vec<char> = POOL.chars().collect();
    let mut rng = Rng(20261209);
    let mut accepted = 0;
    for _ in 0..300_000 {
        let n = 1 + (rng.next() % 10) as usize;
        let x: String = (0..n)
            .map(|_| pool[(rng.next() % pool.len() as u64) as usize])
            .collect();
        for cfg in [Config::BROWSER, Config::STRICT] {
            let Ok(a) = uts46::to_ascii(&x, &cfg) else {
                continue;
            };
            accepted += 1;
            assert_eq!(
                uts46::to_ascii(&a, &cfg).as_deref(),
                Ok(a.as_str()),
                "ToASCII not idempotent on {x:?}"
            );
            let (u, mut e) = uts46::to_unicode(&a, &cfg);
            // X4_2 (empty label) is a ToUnicode-only status; ToASCII without
            // VerifyDnsLength accepts empty labels.
            e.remove(Error::EmptyLabel);
            assert!(e.is_empty(), "ToUnicode({a}) = {u:?} {e} for {x:?}");
            assert_eq!(
                uts46::to_ascii(&u, &cfg).as_deref(),
                Ok(a.as_str()),
                "{x:?} -> {a} -> {u:?}"
            );
            // ToUnicode of the original agrees with the decoded form
            let (u2, mut e2) = uts46::to_unicode(&x, &cfg);
            e2.remove(Error::EmptyLabel);
            assert!(e2.is_empty() && u2 == u, "{x:?}: {u2:?} {e2} vs {u:?}");
        }
    }
    assert!(accepted > 10_000, "only {accepted} accepted inputs");
}
