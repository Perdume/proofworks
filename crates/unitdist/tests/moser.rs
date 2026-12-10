//! The Moser spindle built from scratch in Q(zeta_33), checked exactly.

use unitdist::cnf::coloring_cnf;
use unitdist::cyclo::Field;
use unitdist::drup::{Checker, read_cnf};
use unitdist::graph::{Graph, PointSet};

/// Legendre symbol (a / p) for an odd prime p.
fn legendre(a: i64, p: i64) -> i128 {
    let mut r = 1i64;
    let mut b = a.rem_euclid(p);
    let mut e = (p - 1) / 2;
    while e > 0 {
        if e & 1 == 1 {
            r = r * b % p;
        }
        b = b * b % p;
        e >>= 1;
    }
    if r == 1 { 1 } else if r == 0 { 0 } else { -1 }
}

/// Points of the spindle as numerators over the denominator 6.
pub fn moser_spindle() -> PointSet {
    let f = Field::new(33);
    let d = f.d;
    let int = |v: i128| {
        let mut e = vec![0i128; d];
        e[0] = v;
        e
    };
    // Gauss sum g = sum_a (a/11) zeta_11^a = i sqrt(11), zeta_11 = xi^3
    let mut g = vec![0i128; d];
    for a in 1..11 {
        g = f.add(&g, &f.xi_pow(3 * a).iter().map(|&x| x * legendre(a, 11)).collect::<Vec<_>>()).unwrap();
    }
    assert!(f.is_integer(&f.mul(&g, &g).unwrap(), -11), "g^2 = -11");
    // zeta_6 = 1 + zeta_3, zeta_3 = xi^11
    let z6 = f.add(&int(1), f.xi_pow(11)).unwrap();
    let one_z6 = f.add(&int(1), &z6).unwrap(); // far tip of the rhombus, |1 + zeta_6| = sqrt 3
    let rot = f.add(&int(5), &g).unwrap(); // 6 * exp(i theta), cos theta = 5/6
    let six = |e: &[i128]| e.iter().map(|&x| 6 * x).collect::<Vec<i128>>();
    let points = vec![
        int(0),
        six(&int(1)),
        six(&z6),
        six(&one_z6),
        rot.clone(),
        f.mul(&rot, &z6).unwrap(),
        f.mul(&rot, &one_z6).unwrap(),
    ];
    PointSet { label: "moser".into(), field: f, den: 6, points, colors: None }
}

#[test]
fn spindle_is_a_unit_distance_graph_with_11_edges() {
    let ps = moser_spindle();
    let e = ps.unit_edges(true).unwrap();
    assert_eq!(e.len(), 11);
    assert_eq!(ps.unit_edges(false).unwrap(), e, "float pre-filter agrees with the exact all-pairs test");
    let g = Graph::new(ps.len(), e);
    assert_eq!(g.triangles(), 4);
    // round trip through the text format
    let back = PointSet::parse(&ps.to_text()).unwrap();
    assert_eq!(back.points, ps.points);
}

#[test]
fn spindle_is_4_chromatic() {
    let ps = moser_spindle();
    let g = Graph::new(ps.len(), ps.unit_edges(true).unwrap());
    let proper = |k: u32| {
        let n = g.n as u32;
        (0..k.pow(n)).any(|mut x| {
            let col: Vec<u32> = (0..n).map(|_| {
                let c = x % k;
                x /= k;
                c
            }).collect();
            g.improper_edge(&col).is_none()
        })
    };
    assert!(!proper(3));
    assert!(proper(4));
}

#[test]
fn spindle_3_coloring_formula_refuted_by_drup() {
    let ps = moser_spindle();
    let g = Graph::new(ps.len(), ps.unit_edges(true).unwrap());
    let cnf = coloring_cnf(g.n, &g.edges, 3, &[]);
    // A hand-written DRUP refutation. For each color c and each rhombus (0,1,2,3) and
    // (0,4,5,6): if the center 0 has color c then the far tip has color c, shown by
    // ruling out each other color of the first side vertex. The tips 3 and 6 are adjacent.
    let x = |v: u32, c: u32| (3 * v + c) as i32;
    let mut proof = String::new();
    for c in 1..=3u32 {
        for (s1, tip) in [(1u32, 3u32), (4, 6)] {
            for a in (1..=3u32).filter(|&a| a != c) {
                proof.push_str(&format!("{} {} {} 0\n", -x(0, c), x(tip, c), -x(s1, a)));
            }
            proof.push_str(&format!("{} {} 0\n", -x(0, c), x(tip, c)));
        }
        proof.push_str(&format!("{} 0\n", -x(0, c)));
    }
    proof.push_str("0\n");
    let mut ch = Checker::new();
    read_cnf(&mut ch, cnf.as_bytes()).unwrap();
    let r = ch.check_proof(proof.as_bytes());
    assert!(r.is_ok(), "{r:?} {:?}", ch.stats);
    // the same proof does not refute the 4-coloring formula
    let cnf4 = coloring_cnf(g.n, &g.edges, 4, &[]);
    let mut ch = Checker::new();
    read_cnf(&mut ch, cnf4.as_bytes()).unwrap();
    assert!(ch.check_proof(proof.as_bytes()).is_err());
}
