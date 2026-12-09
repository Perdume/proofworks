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
fn pep440_parse_matches_packaging() {
    // pep440::parse agrees with accepts, and its Display is str(Version(s)),
    // which spells out epoch, release, pre, post, dev and local.
    let mut fails = Vec::new();
    let mut post = 0;
    for c in SINGLES {
        let got = verdiff::pep440::parse(c.s);
        if got.is_some() != accepts(Ecosystem::Pep440, c.s) {
            fails.push(format!("{:?}: parse {} != accepts", c.s, got.is_some()));
        }
        let norm = got.as_ref().map(|v| v.to_string());
        if norm.as_deref() != c.pep440_norm {
            fails.push(format!("{:?}: normalized {:?} != packaging {:?}", c.s, norm, c.pep440_norm));
        }
        if got.is_some_and(|v| v.is_postrelease()) {
            post += 1;
        }
    }
    assert!(fails.is_empty(), "{} failures:\n{}", fails.len(), fails.join("\n"));
    println!("oracle: pep440::parse == packaging str(Version) on {} strings ({} post-releases)", SINGLES.len(), post);
}

#[test]
fn semantic_hazards() {
    // numeric pre-release: SemVer pre (<) vs PEP 440 post (>)
    assert!(hazards("1.2.3-1").contains(&Hazard::Pep440PostNotPre));
    // every post-release spelling SemVer also accepts as a pre-release
    for s in ["1.2.3-post.1", "1.2.3-post1", "1.2.3-post", "1.2.3-rev1", "1.2.3-rev.2", "1.2.3-r1", "1.2.3-r", "1.2.3-1.dev", "v1.2.3-post.1"] {
        assert!(hazards(s).contains(&Hazard::Pep440PostNotPre), "{s}: {:?}", hazards(s));
    }
    // pre-releases and dev releases sort before the release in both: no flip
    for s in ["1.2.3-rc.1", "1.2.3-alpha", "1.2.3-a.1", "1.2.3-dev", "1.2.3-dev.1", "1.2.3-0a"] {
        assert!(!hazards(s).contains(&Hazard::Pep440PostNotPre), "{s}: {:?}", hazards(s));
    }
    // a Go tag prefix is not a divergence
    assert!(hazards("v1.2.3").is_empty(), "{:?}", hazards("v1.2.3"));
    assert!(hazards("V1.2.3").contains(&Hazard::AcceptanceDiverges));
    // build metadata: SemVer ignores vs PEP 440 local (>)
    assert!(hazards("1.2.3+build").contains(&Hazard::Pep440BuildIsLocal));
    // fully portable
    assert!(hazards("1.2.3").is_empty());
    assert!(!hazards("1.2.3-alpha.1").contains(&Hazard::Pep440PostNotPre));
    println!("hazards: Pep440PostNotPre / Pep440BuildIsLocal classes verified");
}
