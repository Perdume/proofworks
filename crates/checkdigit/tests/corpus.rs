//! Differential against the Python oracle (research/checkdigit/oracle/gen.py):
//! python-stdnum 2.2 validators where it has the scheme, formulas written
//! independently in Python for the rest, and profile counts from brute-force
//! enumeration over those validators and from a forward pair-state program
//! over Python automata.
use checkdigit::profile::{ErrorClass, Layout};
use checkdigit::Scheme;

const ORACLE: &str = include_str!("data/oracle.tsv");
const PROFILES: &str = include_str!("data/profiles.tsv");

fn scheme(name: &str) -> Scheme {
    Scheme::from_name(name).unwrap_or_else(|| panic!("unknown scheme {name}")).0
}

#[test]
fn validation_matches_oracle() {
    let (mut rows, mut computed) = (0, 0);
    for line in ORACLE.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let s = scheme(f[0]);
        let valid = f[2] == "1";
        assert_eq!(s.validate(f[1]).is_ok(), valid, "{} {:?}: {:?}", f[0], f[1], s.validate(f[1]));
        if f[3] != "-" {
            let c = s.compute(f[3]).unwrap_or_else(|e| panic!("{} {}: {e}", f[0], f[3]));
            assert_eq!(c.as_str(), f[4], "{} payload {}", f[0], f[3]);
            computed += 1;
        }
        rows += 1;
    }
    println!("oracle: {rows} strings validated and {computed} check computations match python-stdnum / gen.py");
}

#[test]
fn profiles_match_oracle() {
    let mut n_rows = 0;
    let mut cache: Option<((String, usize), checkdigit::profile::Profile)> = None;
    for line in PROFILES.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let (name, n) = (f[0].to_string(), f[1].parse::<usize>().unwrap());
        let key = (name.clone(), n);
        if cache.as_ref().map(|c| &c.0) != Some(&key) {
            let l = Layout::new(scheme(&name), n).unwrap();
            let p = l.profile(&ErrorClass::ALL).unwrap();
            cache = Some((key, p));
        }
        let p = &cache.as_ref().unwrap().1;
        let class = ErrorClass::from_name(f[3]).unwrap();
        let c = p.classes.iter().find(|c| c.class == class).unwrap();
        assert_eq!(p.words.to_string(), f[2], "{name} n={n} words");
        assert_eq!((c.total.to_string(), c.undetected.to_string()), (f[4].to_string(), f[5].to_string()), "{name} n={n} {}", f[3]);
        n_rows += 1;
    }
    println!("oracle: {n_rows} profile counts (scheme, length, class) match the Python brute force / pair DP");
}
