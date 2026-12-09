//! Random patterns and paths: no dialect panics, and asking twice gives the
//! same answers (minimatch 11 keeps per-matcher state between calls).

use globdiff::{Dialect, Options, PatternList, compare};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[(self.next() % xs.len() as u64) as usize]
    }
}

const PAT: &[&str] = &[
    "a", "b", "é", "😀", ".", "/", "*", "**", "?", "[", "]", "!", "^", "-", "{", "}", ",", "..", "(", ")", "|", "@", "+",
    "\\", "#", "[:alpha:]", "[!", "{1..3}", "!(", "*(", "?(", "+(", "@(", "\\\\", " ", "$", "~", "[^", "\\d",
    "\\Q", "{2}", "{1,}", "\n", "\u{feff}", "[[:alnum:]]",
];
const PATH: &[&str] = &["a", "b", "é", "😀", ".", "/", "-", "(", ")", "[", "]", "{", "}", ",", "!", "#", "1", "A"];

#[test]
fn random_never_panics_and_is_stable() {
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let mut answers = 0usize;
    for _ in 0..20000 {
        let n = 1 + r.next() % 8;
        let pattern: String = (0..n).map(|_| r.pick(PAT)).collect();
        let o = Options {
            dot: r.next() % 2 == 0,
            nocase: r.next() % 3 == 0,
            match_base: r.next() % 4 == 0,
            posix: r.next() % 3 == 0,
            is_dir: r.next() % 5 == 0,
        };
        for _ in 0..4 {
            let m = 1 + r.next() % 6;
            let path: String = (0..m).map(|_| r.pick(PATH)).collect();
            let a = compare(&pattern, &path, &o);
            let b = compare(&pattern, &path, &o);
            assert_eq!(a, b, "{pattern:?} {path:?} {o:?}");
            answers += a.len();
        }
        for d in [Dialect::Gitignore, Dialect::Dockerignore] {
            let list = PatternList::new(d, &[pattern.as_str(), "!a"]);
            let x = list.decide("a/b", &o);
            assert_eq!(x, list.decide("a/b", &o), "{d:?} {pattern:?}");
        }
    }
    println!("robustness: {answers} answers over 20000 random patterns, no panic, stable");
}

/// The library example of README.md.
#[test]
fn readme_example() {
    use globdiff::matches;
    let o = Options::default();
    assert_eq!(matches(Dialect::Minimatch10, "a/**", "a", &o), Ok(false));
    assert_eq!(matches(Dialect::Picomatch4, "a/**", "a", &o), Ok(true));
    assert!(compare("*.js", "a.js", &o).iter().all(|(_, r)| *r == Ok(true)));
    let no: Vec<&str> =
        compare("**/*.js", "a.js", &o).into_iter().filter(|(_, r)| *r != Ok(true)).map(|(d, _)| d.id()).collect();
    assert_eq!(no, ["fnmatch", "pathlib311", "pathlib312", "pathlib313", "gopath", "gofilepath"]);
    let list = PatternList::new(Dialect::Gitignore, &["*.log", "!keep.log"]);
    assert!(!list.decide("keep.log", &o).unwrap().selected);
    assert!(list.decide("a.log", &o).unwrap().selected);
    assert!(matches!(matches(Dialect::Minimatch10, "[[:alpha:]]#", "a#", &o), Err(globdiff::PatternError::Rejected(_))));
}
