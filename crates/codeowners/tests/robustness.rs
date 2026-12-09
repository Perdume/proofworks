//! Robustness: parsing arbitrary input never panics, and resolution is total
//! and deterministic, with the divergence flag consistent with the two
//! dialects' owner sets.

use codeowners::{Dialect, Ruleset};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % (n as u64)) as usize
    }
}

const PAT_CHARS: &[u8] = b"ab*?/.-_@xy\\ \t#";
const PATH_CHARS: &[u8] = b"abx./-";

fn rand_pattern(rng: &mut Rng) -> String {
    let n = 1 + rng.below(10);
    let mut s = String::new();
    for _ in 0..n {
        s.push(PAT_CHARS[rng.below(PAT_CHARS.len())] as char);
    }
    s
}

fn rand_codeowners(rng: &mut Rng) -> String {
    let lines = 1 + rng.below(5);
    let mut s = String::new();
    for _ in 0..lines {
        s.push_str(&rand_pattern(rng));
        // maybe some owners
        let owners = rng.below(3);
        for _ in 0..owners {
            s.push(' ');
            s.push('@');
            for _ in 0..(1 + rng.below(3)) {
                s.push((b'a' + (rng.below(26) as u8)) as char);
            }
        }
        s.push('\n');
    }
    s
}

fn rand_path(rng: &mut Rng) -> String {
    let n = rng.below(14);
    let mut s = String::new();
    for _ in 0..n {
        s.push(PATH_CHARS[rng.below(PATH_CHARS.len())] as char);
    }
    s
}

#[test]
fn parsing_arbitrary_input_never_panics() {
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for _ in 0..120_000 {
        let text = rand_codeowners(&mut rng);
        // Must not panic; either Ok or Err is fine.
        let _ = Ruleset::parse(&text);
    }
    println!("robustness: 120000 random CODEOWNERS files parsed without panic");
}

#[test]
fn resolution_is_total_and_deterministic() {
    let mut rng = Rng(0xfeed_face_cafe_babe);
    let mut divergent = 0usize;
    for _ in 0..120_000 {
        // Build a ruleset likely to parse (clean patterns + owners).
        let rules = 1 + rng.below(4);
        let mut text = String::new();
        for r in 0..rules {
            // clean pattern from a safe alphabet
            let segs = 1 + rng.below(4);
            let mut pat = String::new();
            if rng.below(3) == 0 {
                pat.push('/');
            }
            for s in 0..segs {
                if s > 0 {
                    pat.push('/');
                }
                let piece = ["a", "b", "x", "*", "**", "?", "a*", "*.js", "a?c"]
                    [rng.below(9)];
                pat.push_str(piece);
            }
            if rng.below(4) == 0 {
                pat.push('/');
            }
            // guard against the degenerate empty / triple-star / // cases
            if pat.is_empty() || pat == "/" || pat.contains("***") || pat.contains("//") {
                pat = String::from("a");
            }
            text.push_str(&pat);
            text.push_str(&format!(" @o{}\n", r + 1));
        }
        let rs = match Ruleset::parse(&text) {
            Ok(rs) => rs,
            Err(_) => continue,
        };
        let path = rand_path(&mut rng);
        let gh1 = rs.owners_string(Dialect::GitHub, &path);
        let gh2 = rs.owners_string(Dialect::GitHub, &path);
        let gi1 = rs.owners_string(Dialect::Gitignore, &path);
        let gi2 = rs.owners_string(Dialect::Gitignore, &path);
        assert_eq!(gh1, gh2, "GitHub resolution nondeterministic for {:?}", path);
        assert_eq!(gi1, gi2, "gitignore resolution nondeterministic for {:?}", path);
        // The divergence flag must agree with the two dialects' owner sets.
        assert_eq!(
            rs.is_divergent(&path),
            gh1 != gi1,
            "divergence flag inconsistent for path {:?}\n{}",
            path,
            text
        );
        if gh1 != gi1 {
            divergent += 1;
        }
    }
    println!(
        "robustness: 120000 random rulesets resolved deterministically ({} divergent), flag consistent",
        divergent
    );
}
