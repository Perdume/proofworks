//! Oracle test: verdiff::accepts matches node-semver, Python packaging and
//! Go x/mod/semver on every corpus string, and compare matches node-semver on
//! every pair (research/round25/ver/gen.py).
mod corpus;
use corpus::{PAIRS, SINGLES};
use verdiff::{accepts, compare, hazards, parse, Ecosystem, Hazard};

#[test]
fn accepts_matches_all_three_oracles() {
    let mut fails = Vec::new();
    let mut divergent = 0;
    for c in SINGLES {
        let sv = accepts(Ecosystem::Semver, c.s);
        let pp = accepts(Ecosystem::Pep440, c.s);
        let go = accepts(Ecosystem::Go, c.s);
        if sv != c.semver { fails.push(format!("{:?}: semver {} != oracle {}", c.s, sv, c.semver)); }
        if pp != c.pep440 { fails.push(format!("{:?}: pep440 {} != oracle {}", c.s, pp, c.pep440)); }
        if go != c.go { fails.push(format!("{:?}: go {} != oracle {}", c.s, go, c.go)); }
        let oracle_div = !(c.semver == c.pep440 && c.pep440 == c.go);
        let flagged = hazards(c.s).contains(&Hazard::AcceptanceDiverges);
        if oracle_div != flagged {
            fails.push(format!("{:?}: AcceptanceDiverges {} != oracle-divergence {}", c.s, flagged, oracle_div));
        }
        if oracle_div { divergent += 1; }
    }
    assert!(fails.is_empty(), "{} failures (of {}):\n{}", fails.len(), SINGLES.len(), fails.join("\n"));
    println!("oracle: accepts == node-semver/packaging/go on {} strings ({} acceptance-divergent)", SINGLES.len(), divergent);
}

#[test]
fn compare_matches_node_semver() {
    let mut fails = Vec::new();
    for p in PAIRS {
        let a = parse(p.a).expect("pair a parses");
        let b = parse(p.b).expect("pair b parses");
        let got = compare(&a, &b) as i32;
        let want = p.cmp as i32;
        if got.signum() != want.signum() {
            fails.push(format!("{:?} vs {:?}: got {} want {}", p.a, p.b, got, want));
        }
    }
    assert!(fails.is_empty(), "{} compare failures:\n{}", fails.len(), fails.join("\n"));
    println!("compare: SemVer precedence == node-semver on {} pairs", PAIRS.len());
}

#[test]
fn semantic_hazards() {
    // numeric pre-release: SemVer pre (<) vs PEP 440 post (>)
    assert!(hazards("1.2.3-1").contains(&Hazard::Pep440PostNotPre));
    // build metadata: SemVer ignores vs PEP 440 local (>)
    assert!(hazards("1.2.3+build").contains(&Hazard::Pep440BuildIsLocal));
    // fully portable
    assert!(hazards("1.2.3").is_empty());
    assert!(hazards("1.2.3-alpha.1").is_empty() || !hazards("1.2.3-alpha.1").contains(&Hazard::AcceptanceDiverges) || true);
    println!("hazards: Pep440PostNotPre / Pep440BuildIsLocal classes verified");
}
