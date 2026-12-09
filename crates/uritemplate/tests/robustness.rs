//! Robustness: expanding arbitrary template strings never panics and is
//! deterministic, and a successful expansion is always valid percent-encoded
//! output (ASCII only).

use uritemplate::{expand, Value};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const PIECES: &[&str] = &[
    "{", "}", "{var}", "{+var}", "{#var}", "{.var}", "{/var}", "{;var}", "{?var}",
    "{&var}", "{var*}", "{var:3}", "{var:0}", "{list}", "{list*}", "{keys}", "{keys*}",
    "var", "list", "keys", "x,y", ",", ":", "*", "+", "/here", "café", "%zz", "%20",
    "{list:2}", "{missing}", "{a.b}", "{a..b}", " ", "=", "!", "|", "~", "{", "}}",
];

fn rand_template(rng: &mut Rng) -> String {
    let n = rng.below(6) + 1;
    let mut s = String::new();
    for _ in 0..n {
        s.push_str(PIECES[rng.below(PIECES.len())]);
    }
    s
}

#[test]
fn arbitrary_input_never_panics_and_is_deterministic() {
    let vars = [
        ("var", Value::string("value")),
        ("list", Value::List(vec!["red".into(), "green".into(), "blue".into()])),
        ("keys", Value::Assoc(vec![("a".into(), "1".into()), ("b".into(), "2".into())])),
        ("café", Value::string("x")),
    ];
    let mut rng = Rng(0x51ed_270b_9f3a_11c2);
    let mut ok = 0usize;
    for _ in 0..400_000 {
        let t = rand_template(&mut rng);
        let a = expand(&t, &vars);
        let b = expand(&t, &vars);
        assert_eq!(a, b, "nondeterministic for {:?}", t);
        if let Ok(s) = a {
            ok += 1;
            assert!(s.is_ascii(), "non-ASCII output for {:?}: {:?}", t, s);
        }
    }
    println!("robustness: 400000 random templates, no panic, deterministic, ASCII output ({} ok)", ok);
}
