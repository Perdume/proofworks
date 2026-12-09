//! `Loaded::includes`, the record of every `include.path` and
//! `includeIf.<condition>.path` git met, checked against what the same load
//! did on every tree of the recorded include corpus (tests/includes.rs
//! replays git's verdicts for these trees): the files read after the top
//! file are exactly the targets recorded as read, in order; the skipped
//! missing files are exactly the targets recorded as missing; a false
//! condition has no target; a load that completed has no failed include,
//! and one that stopped has at most one, at the entry the error names;
//! every entry from an included file comes from a file recorded as read.

mod common;

use common::inc::{self, inc_families, os, subst, ROOT};
use common::*;
use gitconfig::include::{self, IncludeOutcome, Options, StdEnv};

fn check(scene: &inc::Scene, root: &[u8]) -> Result<usize, String> {
    let cwd = os(root).join(os(&scene.cwd));
    let pwd = scene.pwd.as_ref().map(|p| subst(p, ROOT, root));
    let home = scene.home.as_ref().map(|p| subst(p, ROOT, root));
    let mut env = StdEnv::new(&cwd)
        .unwrap()
        .with_pwd(pwd.as_deref())
        .with_home(home.as_deref())
        .discover_below(&[os(root)]);
    let top = subst(&scene.top, ROOT, root);
    if matches!(include::Env::fetch(&mut env, &top), include::Fetch::Missing) {
        return Ok(0);
    }
    let loaded = include::load(&mut env, &[&top], Options::git(DIALECT, true));
    let recs = loaded.includes();
    let read: Vec<&[u8]> = recs
        .iter()
        .filter(|r| r.outcome == IncludeOutcome::Read)
        .map(|r| r.target.as_deref().unwrap())
        .collect();
    let opened: Vec<&[u8]> = loaded.files().iter().skip(1).map(|f| f.as_slice()).collect();
    if read != opened {
        return Err(format!(
            "read {:?} but opened {:?}",
            read.iter().map(|p| String::from_utf8_lossy(p)).collect::<Vec<_>>(),
            opened.iter().map(|p| String::from_utf8_lossy(p)).collect::<Vec<_>>()
        ));
    }
    let missing: Vec<(&[u8], usize, &[u8])> = loaded.missing().collect();
    let rec_missing: Vec<(&[u8], usize, &[u8])> = recs
        .iter()
        .filter(|r| r.outcome == IncludeOutcome::Missing)
        .map(|r| (r.file.as_slice(), r.line, r.target.as_deref().unwrap()))
        .collect();
    if missing != rec_missing {
        return Err(format!("missing {missing:?} but recorded {rec_missing:?}"));
    }
    for r in recs {
        if r.held != (r.outcome != IncludeOutcome::ConditionFalse) {
            return Err(format!("held {} with outcome {:?}", r.held, r.outcome));
        }
        if !r.held && r.target.is_some() {
            return Err("a false condition with a target".into());
        }
        if r.condition.is_none() && (!r.held || r.pattern.is_some()) {
            return Err("include.path recorded with a condition".into());
        }
    }
    let failed = recs.iter().filter(|r| r.outcome == IncludeOutcome::Failed).count();
    match loaded.result() {
        Ok(()) if failed > 0 => return Err("a failed include in a load that completed".into()),
        Err(e) if failed > 1 => return Err(format!("{failed} failed includes for one error {e}")),
        Err(e) if failed == 1 => {
            let r = recs.iter().find(|r| r.outcome == IncludeOutcome::Failed).unwrap();
            if (r.file.as_slice(), r.line) != (e.file.as_slice(), e.line) {
                return Err(format!("failed include at {} but the error is {e}", r.line));
            }
        }
        _ => {}
    }
    // Every entry delivered from an included file comes from a file some
    // record read.
    for e in loaded.entries().filter(|e| e.included) {
        if !read.contains(&e.path) {
            return Err(format!(
                "entry from {} that no include read",
                String::from_utf8_lossy(e.path)
            ));
        }
    }
    Ok(recs.len())
}

#[test]
fn include_records_agree_with_the_load() {
    let fams = inc_families();
    let base = std::env::temp_dir().join(format!("gitconfig-increc-{}", std::process::id()));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let jobs: Vec<(usize, usize)> = fams
        .iter()
        .enumerate()
        .flat_map(|(fi, f)| (0..f.len).map(move |i| (fi, i)))
        .collect();
    let failed = std::sync::Mutex::new(Vec::new());
    let (trees, records) = (
        std::sync::atomic::AtomicUsize::new(0),
        std::sync::atomic::AtomicUsize::new(0),
    );
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for w in 0..threads {
            let (next, jobs, fams, failed, trees, records, base) =
                (&next, &jobs, &fams, &failed, &trees, &records, &base);
            s.spawn(move || {
                let dir = base.join(format!("w{w}")).join(inc::ROOT_NAME);
                loop {
                    let j = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&(fi, i)) = jobs.get(j) else { break };
                    let scene = (fams[fi].make)(i, RECORD_SEED);
                    let root = inc::materialize(&scene, &dir);
                    match check(&scene, &root) {
                        Ok(n) => {
                            trees.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            records.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
                        }
                        Err(e) => failed.lock().unwrap().push(format!(
                            "{} case {i}: {e}\n{}",
                            fams[fi].name,
                            inc::show_scene(&scene)
                        )),
                    }
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(&base);
    let failed = failed.into_inner().unwrap();
    assert!(failed.is_empty(), "{} trees: {}", failed.len(), failed[..failed.len().min(3)].join("\n"));
    println!(
        "include records: {} include entries in {} directory trees agree with the files loaded",
        records.into_inner(),
        trees.into_inner()
    );
}
