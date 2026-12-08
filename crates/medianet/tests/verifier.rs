//! The verifier itself: it must accept every shipped kernel, reject every single-instruction
//! deletion of the plain median networks, and the column composition must agree with a
//! brute-force check of the flattened program.
use medianet::compose::compose_columns;
use medianet::kernels;
use medianet::program::Program;
use medianet::verify::verify;

#[test]
fn every_shipped_kernel_verifies_and_claims_its_live_count() {
    for (name, p) in kernels::all() {
        let rep = verify(&p).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(rep.ok(), "{name}: counterexample {:?}", rep.counterexample);
        assert_eq!(p.claimed_live, Some(rep.live_ops), "{name}: header live count");
    }
}

fn deletions_caught(p: &Program) -> (usize, usize) {
    let live = p.liveness();
    let (mut caught, mut total) = (0, 0);
    for (k, &lv) in live.iter().enumerate() {
        if lv == (false, false) {
            continue;
        }
        total += 1;
        let mut q = p.clone();
        q.instrs.remove(k);
        if q.check().is_err() {
            caught += 1; // reads a register nobody wrote: rejected before running
            continue;
        }
        if !verify(&q).unwrap().ok() {
            caught += 1;
        }
    }
    (caught, total)
}

#[test]
fn single_deletions_of_median_networks_are_caught() {
    for name in ["median3", "median5", "median7", "median9", "median25"] {
        let p = kernels::get(name).unwrap();
        let (c, t) = deletions_caught(&p);
        assert_eq!(c, t, "{name}: {c}/{t} deletions caught");
    }
}

#[test]
fn counterexample_is_a_real_failure() {
    let mut p = kernels::get("median9").unwrap();
    p.instrs.pop();
    let rep = verify(&p).unwrap();
    let c = rep.counterexample.expect("must fail");
    let got = p.eval(&c.input, |a, b| a.min(b), |a, b| a.max(b))[c.output];
    let mut s = c.input.clone();
    s.sort();
    assert_eq!(got, c.got);
    assert_eq!(s[s.len() / 2], c.want);
    assert_ne!(got, c.want);
}

#[test]
fn text_round_trip() {
    for (name, p) in kernels::all() {
        let q = Program::parse(&p.to_text()).unwrap();
        assert_eq!(p.instrs, q.instrs, "{name}");
        assert_eq!(p.outputs, q.outputs, "{name}");
    }
}

#[test]
fn composition_matches_brute_force() {
    // 3x3 and 5x5: the flattened sort-columns + select program is verified on all 2^9 /
    // 2^25 plain inputs, cross-checking the composition argument used for 7x7.
    for (sort, sel) in [("sort3", "sel3x3"), ("sort5", "sel5x5")] {
        let full = compose_columns(&kernels::get(sort).unwrap(), &kernels::get(sel).unwrap()).unwrap();
        let rep = verify(&full).unwrap();
        assert!(rep.ok(), "{sort}+{sel}");
        assert_eq!(rep.vectors, 1u64 << full.n);
    }
}

#[test]
fn malformed_programs_are_rejected() {
    for bad in [
        "",
        "medianet 2\nn 3\nout 1\n",
        "medianet 1\nn 3\ncx 0 0\nout 1\n",
        "medianet 1\nn 3\nmin 3 0 4\nout 3\n",
        "medianet 1\nn 4\nspec median\ncx 0 1\nout 1\n",
        "medianet 1\nn 9\npre cols 2 4\nout 1\n",
        "medianet 1\nn 3\ncx 0 1\n",
        "medianet 1\nn 3\nout 7\n",
    ] {
        assert!(Program::parse(bad).is_err(), "accepted: {bad:?}");
    }
}
