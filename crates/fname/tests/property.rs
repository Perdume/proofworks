//! The gate's property test: 100,000 random names (Hangul, emoji, combining marks, NFD,
//! forbidden and control characters, device names, copy marks, long names) in random plans.
//!
//! For every plan and every target:
//! - every new name (and every temporary name a step uses) passes the target's error rules;
//! - new names are distinct on the target and clear of the folder's other names;
//! - the steps run on a model file system (under the plan's order key, and under every finer
//!   one) without landing on a name in use, and leave exactly the planned names: a bijection
//!   with as many files as before;
//! - the undo steps run on the result and give back every original name byte for byte;
//! - without input-order numbering, shuffling the input changes nothing;
//! - with no rules, names that are already fine are left alone.

mod common;

use std::collections::BTreeSet;

use common::Rng;
use fname::{FileIn, Os, Rules, is_valid, key, plan, simulate};

const TARGETS: [Os; 5] = [Os::Windows, Os::MacOs, Os::Linux, Os::OneDrive, Os::All];

#[derive(Default)]
struct Stats {
    names: usize,
    plans: usize,
    changed: usize,
    steps: usize,
    temps: usize,
    cycles: usize,
    collisions: usize,
    fixes: usize,
    shuffles: usize,
    order_keys: [usize; 3],
}

fn check_plan(files: &[FileIn], rules: &Rules, target: Os, st: &mut Stats, r: &mut Rng, allow_shuffle: bool) {
    let p = plan(files, rules, target);
    let ctx = || {
        format!(
            "target {target:?}, files {:?}, rules {:?}",
            files.iter().map(|f| &f.name).collect::<Vec<_>>(),
            rules.rules
        )
    };
    assert_eq!(p.files.len(), files.len());
    assert!(!p.issues.iter().any(|i| i.code == fname::Code::InputDuplicate), "{}", ctx());
    // Valid and distinct on the target, clear of existing names.
    let mut keys = BTreeSet::new();
    let file_names: BTreeSet<&str> = files.iter().map(|f| f.name.as_str()).collect();
    let existing: Vec<String> = rules
        .existing
        .iter()
        .filter(|e| !file_names.contains(e.as_str()))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    for e in &existing {
        keys.insert(key(e, target));
    }
    for (f, rn) in p.files.iter().enumerate() {
        assert_eq!(rn.from, files[f].name);
        assert!(is_valid(&rn.to, target), "invalid new name {:?} for {:?}; {}", rn.to, rn.from, ctx());
        assert!(keys.insert(key(&rn.to, target)), "new name {:?} not distinct; {}", rn.to, ctx());
    }
    for s in &p.steps {
        assert!(is_valid(&s.to, target), "step to invalid name {:?}; {}", s.to, ctx());
        if rules.via_temp {
            assert_ne!(key(&s.from, p.order_key), key(&s.to, p.order_key), "in-place rename {:?}; {}", s, ctx());
        }
    }
    // Run it, then undo it.
    let orig: Vec<String> = files.iter().map(|f| f.name.clone()).collect();
    let finals: Vec<String> = p.files.iter().map(|rn| rn.to.clone()).collect();
    let fs_list: Vec<Os> = match p.order_key {
        Os::All => vec![Os::All, Os::MacOs, Os::Windows, Os::Linux],
        Os::Linux => vec![Os::Linux],
        t => vec![t, Os::Linux],
    };
    for fs in fs_list {
        let after = simulate(&orig, &existing, &p.steps, fs).unwrap_or_else(|e| panic!("{e:?} on {fs:?}; {}", ctx()));
        assert_eq!(after, finals, "{}", ctx());
        let back = simulate(&after, &existing, &p.undo().steps, fs).unwrap_or_else(|e| panic!("undo {e:?}; {}", ctx()));
        assert_eq!(back, orig, "{}", ctx());
    }
    st.order_keys[match p.order_key {
        Os::All => 0,
        Os::Linux => 2,
        _ => 1,
    }] += 1;
    // Shuffled input: same mapping.
    if allow_shuffle && r.chance(30) {
        let mut idx: Vec<usize> = (0..files.len()).collect();
        for i in (1..idx.len()).rev() {
            let j = r.below(i + 1);
            idx.swap(i, j);
        }
        let shuffled: Vec<FileIn> = idx.iter().map(|&i| files[i].clone()).collect();
        let q = plan(&shuffled, rules, target);
        for (k, &i) in idx.iter().enumerate() {
            assert_eq!(q.files[k].to, p.files[i].to, "shuffle changed the plan; {}", ctx());
        }
        st.shuffles += 1;
    }
    st.plans += 1;
    st.changed += p.changed();
    st.steps += p.steps.len();
    st.temps += p.steps.iter().filter(|s| s.temp).count();
    st.cycles += p.issues.iter().filter(|i| i.code == fname::Code::Cycle).count();
    st.collisions += p
        .issues
        .iter()
        .filter(|i| {
            matches!(i.code, fname::Code::DuplicateName | fname::Code::ExistingConflict | fname::Code::InputCollision)
        })
        .count();
    st.fixes +=
        p.issues.iter().filter(|i| i.os.is_none() && i.level == fname::Level::Warning && i.file.is_some()).count();
}

#[test]
fn random_plans() {
    let total: usize = std::env::var("FNAME_PROPERTY_NAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(100_000);
    let seed: u64 = std::env::var("FNAME_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0x5EED_F11E);
    let mut r = Rng(seed | 1);
    let mut st = Stats::default();
    while st.names < total {
        let cap = if r.chance(10) { 400 } else { 60 };
        let n = 1 + r.below(cap);
        let files = common::batch(&mut r, n);
        let allow_input = r.chance(20);
        let rules = common::rules(&mut r, &files, allow_input);
        let target = TARGETS[r.below(TARGETS.len())];
        check_plan(&files, &rules, target, &mut st, &mut r, !allow_input);
        st.names += n;
    }
    // No rules: valid, distinct names stay put.
    let mut idle = 0;
    for _ in 0..300 {
        let n = 1 + r.below(30);
        let files = common::batch(&mut r, n);
        for target in TARGETS {
            let mut seen = BTreeSet::new();
            let fine = files
                .iter()
                .all(|f| is_valid(&f.name, target) && fname::is_nfc(&f.name) && seen.insert(key(&f.name, target)));
            if fine {
                let p = plan(&files, &Rules::default(), target);
                assert!(p.steps.is_empty(), "{:?}", p.steps);
                idle += 1;
            }
        }
    }
    println!(
        "property: {} names in {} plans (seed {seed:#x}): all new names valid, distinct and clear of existing names; \
         steps run and undo restores every name on the model file system; {} renamed, {} steps ({} via temporary names, \
         {} cycles), {} collisions numbered, {} fixes; order key all/target/exact {}/{}/{}; {} shuffled plans identical; \
         {} idle plans with no steps",
        st.names,
        st.plans,
        st.changed,
        st.steps,
        st.temps,
        st.cycles,
        st.collisions,
        st.fixes,
        st.order_keys[0],
        st.order_keys[1],
        st.order_keys[2],
        st.shuffles,
        idle
    );
}
