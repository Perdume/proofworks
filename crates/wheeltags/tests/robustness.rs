//! Arbitrary input never panics and never runs away.

use wheeltags::env::{parse_pip_python_version, pip_widen_platforms};
use wheeltags::{
    Checker, Environment, Machine, PipTarget, Python, Target, Version, parse_wheel_name,
};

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

const PIECES: &[&str] = &[
    "-",
    ".",
    "_",
    "0",
    "1",
    "2",
    "17",
    "99",
    "100",
    "4294967296",
    "cp",
    "py",
    "pp",
    "312",
    "3",
    "abi3",
    "abi3t",
    "none",
    "any",
    "manylinux",
    "manylinux_",
    "musllinux_",
    "macosx_",
    "ios_",
    "android_",
    "linux_",
    "win_amd64",
    "x86_64",
    "arm64",
    "aarch64",
    "t",
    "d",
    "m",
    "u",
    "+",
    "!",
    "a",
    "rc",
    "post",
    "dev",
    "é",
    "\u{3000}",
    "\n",
    "١",
    ".whl",
    "İ",
    "ß",
    " ",
    "v",
];

fn random(rng: &mut Rng) -> String {
    let n = (rng.next() % 12) as usize;
    (0..n).map(|_| rng.pick(PIECES)).collect()
}

#[test]
fn no_panics() {
    let mut rng = Rng(0x9e3779b97f4a7c15);
    let env = Environment {
        python: Python::parse("3.13t", "cp").unwrap(),
        abis: None,
        machine: Machine::from_tag("manylinux_2_39_x86_64"),
    };
    let checker = Checker::new(Target::Machine(env));
    let mut parsed = 0;
    for _ in 0..200_000 {
        let s = random(&mut rng);
        let _ = Version::parse(&s);
        let _ = Python::parse(&s, "cp");
        let _ = parse_pip_python_version(&s);
        let m = Machine::from_tag(&s);
        assert!(m.platforms().len() < 200_000, "{s:?}");
        assert!(
            pip_widen_platforms(std::slice::from_ref(&s)).len() < 200_000,
            "{s:?}"
        );
        let name = format!(
            "{}-{}-{}-{}.whl",
            random(&mut rng),
            random(&mut rng),
            random(&mut rng),
            random(&mut rng)
        );
        if let Ok(w) = parse_wheel_name(&name) {
            parsed += 1;
            let _ = checker.check(&w);
        }
    }
    // Huge version numbers are taken literally instead of expanded.
    assert_eq!(
        Machine::from_tag("macosx_4000000000_0_x86_64").platforms(),
        ["macosx_4000000000_0_x86_64"]
    );
    assert_eq!(
        Machine::from_tag("manylinux_400_0_x86_64").platforms(),
        ["manylinux_400_0_x86_64"]
    );
    let t = PipTarget {
        python_version: Some(vec![3, 12]),
        implementation: None,
        abis: None,
        platforms: vec!["macosx_99999_0_arm64".into()],
        host: Default::default(),
    };
    assert_eq!(t.supported().platforms, ["macosx_99999_0_arm64"]);
    println!(
        "robustness: 200000 random inputs, {parsed} valid random wheel names checked, no panic"
    );
}
