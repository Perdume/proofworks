//! Differential runner against the `git` binary.
//!
//!   cargo run --release --example oracle -- check [FAMILY]
//!       run git on every gate case, compare with gitconfig, show mismatches
//!   cargo run --release --example oracle -- record OUT
//!       run git on every gate case, write one digest per block of cases
//!   cargo run --release --example oracle -- fresh N SEED
//!       N random cases from a seed that was never recorded; 0 mismatches
//!   cargo run --release --example oracle -- inc-check [FAMILY]
//!   cargo run --release --example oracle -- inc-record OUT
//!   cargo run --release --example oracle -- inc-fresh N SEED
//!       the same for `--includes`: directory trees with includes, run as
//!       `git config -f TOP --includes --show-origin --list [-z]`
//!
//! git runs with no system, global or repository config, in a scratch
//! directory per worker thread. Set GIT=/path/to/git to pick a binary.

#[path = "../tests/common/mod.rs"]
mod common;

use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::inc::{self, IncOutcome, Scene};
use common::*;

fn git_bin() -> String {
    std::env::var("GIT").unwrap_or_else(|_| "git".into())
}

fn run_git(dir: &Path, case: &Case) -> Outcome {
    let file = dir.join("c");
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(dir.join("c.lock"));
    if let Some(d) = &case.doc {
        std::fs::write(&file, d).expect("write case");
    }
    let mut cmd = Command::new(git_bin());
    cmd.arg("config").arg("-f").arg(&file);
    for a in case.git_args() {
        cmd.arg(std::ffi::OsStr::from_bytes(&a));
    }
    cmd.current_dir(dir)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CEILING_DIRECTORIES", dir.parent().unwrap_or(dir))
        .env("LC_ALL", "C");
    let out = cmd.output().expect("run git");
    let status = match out.status.code() {
        Some(c) => c,
        None => 128 + out.status.signal().unwrap_or(0),
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    let bad_line = stderr
        .find("bad config line ")
        .and_then(|i| stderr[i + 16..].split(' ').next())
        .and_then(|n| n.parse().ok());
    let file_after = std::fs::read(&file).ok();
    let url_err = match case.op {
        Op::UrlMatch { .. } => url::URL_ERRORS
            .iter()
            .find(|m| stderr.contains(&format!("fatal: {m}")))
            .map(|m| m.to_string()),
        _ => None,
    };
    Outcome {
        status,
        stdout: out.stdout,
        file: file_after,
        bad_line,
        url_err,
    }
}

fn scratch(worker: usize) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("gitconfig-oracle-{}", std::process::id()))
        .join(format!("w{worker}"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// Run `f(worker_dir, job)` for jobs 0..n on all cores.
fn parallel<T: Send>(n: usize, f: impl Fn(&Path, usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<T>>> = Mutex::new((0..n).map(|_| None).collect());
    std::thread::scope(|s| {
        for w in 0..threads() {
            let (next, results, f) = (&next, &results, &f);
            s.spawn(move || {
                let dir = scratch(w);
                loop {
                    let j = next.fetch_add(1, Ordering::Relaxed);
                    if j >= n {
                        break;
                    }
                    let r = f(&dir, j);
                    results.lock().unwrap()[j] = Some(r);
                }
            });
        }
    });
    results
        .into_inner()
        .unwrap()
        .into_iter()
        .map(|r| r.unwrap())
        .collect()
}

fn show(case: &Case, git: &Outcome, ours: &Outcome) {
    eprintln!("--- mismatch");
    eprintln!(
        "doc:  {}",
        case.doc.as_deref().map_or("<absent>".into(), esc)
    );
    eprintln!(
        "args: {:?}",
        case.git_args().iter().map(|a| esc(a)).collect::<Vec<_>>()
    );
    eprintln!(
        "git:  status {} line {:?} stdout {} file {}",
        git.status,
        git.bad_line,
        esc(&git.stdout),
        git.file.as_deref().map_or("<absent>".into(), esc)
    );
    eprintln!(
        "ours: status {} line {:?} stdout {} file {}",
        ours.status,
        ours.bad_line,
        esc(&ours.stdout),
        ours.file.as_deref().map_or("<absent>".into(), esc)
    );
}

fn check(only: Option<&str>) -> usize {
    let mut total_bad = 0;
    for fam in families() {
        if only.is_some_and(|o| o != fam.name) {
            continue;
        }
        let t = std::time::Instant::now();
        let bad = Mutex::new(Vec::new());
        let statuses = parallel(fam.len, |dir, i| {
            let case = (fam.make)(i, RECORD_SEED);
            let git = run_git(dir, &case);
            let ours = predict(&case);
            let st = git.status;
            if git != ours {
                bad.lock().unwrap().push((i, case, git, ours));
            }
            st
        });
        let mut hist = std::collections::BTreeMap::new();
        for s in statuses {
            *hist.entry(s).or_insert(0usize) += 1;
        }
        let mut bad = bad.into_inner().unwrap();
        bad.sort_by_key(|b| b.0);
        for (_, case, git, ours) in bad.iter().take(8) {
            show(case, git, ours);
        }
        println!(
            "{:<11} {:>6} cases  {:>5} mismatches  {:.1}s  git exit codes {:?}",
            fam.name,
            fam.len,
            bad.len(),
            t.elapsed().as_secs_f64(),
            hist
        );
        total_bad += bad.len();
    }
    total_bad
}

fn record(out: &str) {
    let mut lines = Vec::new();
    let ver = Command::new(git_bin())
        .arg("--version")
        .output()
        .expect("git --version");
    lines.push(format!("# gitconfig differential record: one FNV-1a digest of git's outcomes per block of {BLOCK} cases"));
    lines.push(format!(
        "# oracle: {}",
        String::from_utf8_lossy(&ver.stdout).trim()
    ));
    lines.push("# family block cases digest".to_string());
    for fam in families() {
        let t = std::time::Instant::now();
        let outcomes = parallel(fam.len, |dir, i| run_git(dir, &(fam.make)(i, RECORD_SEED)));
        let mut ok = 0;
        for (b, chunk) in outcomes.chunks(BLOCK).enumerate() {
            let mut h = FNV0;
            for o in chunk {
                o.digest(&mut h);
                ok += usize::from(o.status == 0);
            }
            lines.push(format!("{} {} {} {:016x}", fam.name, b, chunk.len(), h));
        }
        lines.push(format!(
            "# {} {} cases, git exit 0 on {}",
            fam.name, fam.len, ok
        ));
        eprintln!(
            "{:<11} {:>6} cases recorded in {:.1}s",
            fam.name,
            fam.len,
            t.elapsed().as_secs_f64()
        );
    }
    let mut f = std::fs::File::create(out).expect("create record");
    for l in lines {
        writeln!(f, "{l}").unwrap();
    }
}

fn fresh(n: usize, seed: u64) -> usize {
    let t = std::time::Instant::now();
    let bad = Mutex::new(Vec::new());
    let stats = parallel(n, |dir, i| {
        let mut r = Rng::new(seed, i as u64);
        let case = match r.below(5) {
            4 => url::random_case(&mut r),
            0 => Case {
                doc: Some(grammar_doc(&mut r)),
                op: Op::List,
            },
            1 => {
                let src = grammar_doc(&mut r);
                Case {
                    doc: Some(mutate(&mut r, &src)),
                    op: Op::List,
                }
            }
            2 => get_case(&mut r),
            _ => edit_case(&mut r),
        };
        let git = run_git(dir, &case);
        let ours = predict(&case);
        let ok = git.status == 0;
        if git != ours {
            bad.lock().unwrap().push((i, case, git, ours));
        }
        ok
    });
    let mut bad = bad.into_inner().unwrap();
    bad.sort_by_key(|b| b.0);
    for (_, case, git, ours) in bad.iter().take(8) {
        show(case, git, ours);
    }
    println!(
        "fresh: {n} cases from seed {seed:#x}, git exit 0 on {}, {} mismatches, {:.1}s",
        stats.iter().filter(|&&s| s).count(),
        bad.len(),
        t.elapsed().as_secs_f64()
    );
    bad.len()
}

// ---------------------------------------------------------------- includes

/// Build the scene in `dir/s`, run git on it, then gitconfig on the same
/// tree. Returns (git, ours).
fn run_inc(dir: &Path, scene: &Scene) -> (IncOutcome, IncOutcome) {
    let root = inc::materialize(scene, &dir.join(inc::ROOT_NAME));
    let cwd = inc::os(&root).join(inc::os(&scene.cwd));
    let mut cmd = Command::new(git_bin());
    cmd.arg("config")
        .arg("-f")
        .arg(inc::os(&inc::subst(&scene.top, inc::ROOT, &root)))
        .args(["--includes", "--show-origin", "--list"]);
    if scene.nul {
        cmd.arg("-z");
    }
    cmd.current_dir(&cwd)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CEILING_DIRECTORIES", inc::os(&root))
        .env("LC_ALL", "C");
    if let Some(h) = &scene.home {
        cmd.env("HOME", inc::os(&inc::subst(h, inc::ROOT, &root)));
    }
    if let Some(p) = &scene.pwd {
        cmd.env("PWD", inc::os(&inc::subst(p, inc::ROOT, &root)));
    }
    let out = cmd.output().expect("run git");
    let status = match out.status.code() {
        Some(c) => c,
        None => 128 + out.status.signal().unwrap_or(0),
    };
    let git = IncOutcome {
        status,
        stdout: inc::unroot(&out.stdout, &root),
        err: inc::unroot(&inc::classify_git(status, &out.stderr), &root),
    };
    let ours = inc::predict_inc(scene, &root);
    (git, ours)
}

fn show_inc(scene: &Scene, git: &IncOutcome, ours: &IncOutcome) {
    eprintln!("--- mismatch\n{}", inc::show_scene(scene));
    eprintln!(
        "git:  status {} err {} stdout {}",
        git.status,
        esc(&git.err),
        esc(&git.stdout)
    );
    eprintln!(
        "ours: status {} err {} stdout {}",
        ours.status,
        esc(&ours.err),
        esc(&ours.stdout)
    );
}

fn inc_check(only: Option<&str>) -> usize {
    let mut total_bad = 0;
    for fam in inc::inc_families() {
        if only.is_some_and(|o| o != fam.name) {
            continue;
        }
        let t = std::time::Instant::now();
        let bad = Mutex::new(Vec::new());
        let statuses = parallel(fam.len, |dir, i| {
            let scene = (fam.make)(i, RECORD_SEED);
            let (git, ours) = run_inc(dir, &scene);
            let got = git.stdout.windows(4).filter(|w| w == b"got.").count();
            let st = (
                git.status,
                git.err.split(|&c| c == b' ').next().unwrap_or(b"").to_vec(),
                got,
            );
            if git != ours {
                bad.lock().unwrap().push((i, scene, git, ours));
            }
            st
        });
        let mut hist = std::collections::BTreeMap::new();
        let (mut with_got, mut got_total) = (0usize, 0usize);
        for (s, e, got) in statuses {
            let e = String::from_utf8_lossy(&e);
            let k = if e.is_empty() {
                s.to_string()
            } else {
                format!("{s}:{e}")
            };
            *hist.entry(k).or_insert(0usize) += 1;
            with_got += usize::from(got > 0);
            got_total += got;
        }
        let mut bad = bad.into_inner().unwrap();
        bad.sort_by_key(|b| b.0);
        for (_, scene, git, ours) in bad.iter().take(6) {
            show_inc(scene, git, ours);
        }
        println!(
            "{:<13} {:>6} cases  {:>5} mismatches  {:.1}s  git outcomes {:?}, \
             {with_got} cases include a conditional/target file ({got_total} inclusions)",
            fam.name,
            fam.len,
            bad.len(),
            t.elapsed().as_secs_f64(),
            hist
        );
        total_bad += bad.len();
    }
    total_bad
}

fn inc_record(out: &str) {
    let mut lines = Vec::new();
    let ver = Command::new(git_bin())
        .arg("--version")
        .output()
        .expect("git --version");
    lines.push(format!("# gitconfig --includes differential record: one FNV-1a digest of git's outcomes per block of {BLOCK} trees"));
    lines.push(format!(
        "# oracle: {}",
        String::from_utf8_lossy(&ver.stdout).trim()
    ));
    lines.push("# family block cases digest".to_string());
    for fam in inc::inc_families() {
        let t = std::time::Instant::now();
        let outcomes = parallel(fam.len, |dir, i| {
            run_inc(dir, &(fam.make)(i, RECORD_SEED)).0
        });
        let mut ok = 0;
        for (b, chunk) in outcomes.chunks(BLOCK).enumerate() {
            let mut h = FNV0;
            for o in chunk {
                o.digest(&mut h);
                ok += usize::from(o.status == 0);
            }
            lines.push(format!("{} {} {} {:016x}", fam.name, b, chunk.len(), h));
        }
        lines.push(format!(
            "# {} {} cases, git exit 0 on {}",
            fam.name, fam.len, ok
        ));
        eprintln!(
            "{:<13} {:>6} cases recorded in {:.1}s",
            fam.name,
            fam.len,
            t.elapsed().as_secs_f64()
        );
    }
    let mut f = std::fs::File::create(out).expect("create record");
    for l in lines {
        writeln!(f, "{l}").unwrap();
    }
}

fn inc_fresh(n: usize, seed: u64) -> usize {
    let t = std::time::Instant::now();
    let bad = Mutex::new(Vec::new());
    let stats = parallel(n, |dir, i| {
        let scene = inc::any_scene(&mut Rng::new(seed, i as u64));
        let (git, ours) = run_inc(dir, &scene);
        let ok = git.status == 0;
        if git != ours {
            bad.lock().unwrap().push((i, scene, git, ours));
        }
        ok
    });
    let mut bad = bad.into_inner().unwrap();
    bad.sort_by_key(|b| b.0);
    for (_, scene, git, ours) in bad.iter().take(6) {
        show_inc(scene, git, ours);
    }
    println!(
        "inc-fresh: {n} trees from seed {seed:#x}, git exit 0 on {}, {} mismatches, {:.1}s",
        stats.iter().filter(|&&s| s).count(),
        bad.len(),
        t.elapsed().as_secs_f64()
    );
    bad.len()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("check") => usize::from(check(args.get(1).map(String::as_str)) > 0),
        Some("record") => {
            record(args.get(1).expect("record OUT"));
            0
        }
        Some("fresh") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20_000);
            let seed = args
                .get(2)
                .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
                .unwrap_or(1);
            usize::from(fresh(n, seed) > 0)
        }
        Some("inc-dump") => {
            // inc-dump FAMILY LO HI: print git's outcomes (debugging aid)
            let fam = inc::inc_families()
                .into_iter()
                .find(|f| Some(f.name) == args.get(1).map(String::as_str))
                .expect("family");
            let lo: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
            let hi: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(fam.len);
            let outs = parallel(hi - lo, |dir, i| {
                run_inc(dir, &(fam.make)(lo + i, RECORD_SEED)).0
            });
            for (i, o) in outs.iter().enumerate() {
                println!("{} {} {} {}", lo + i, o.status, esc(&o.err), esc(&o.stdout));
            }
            0
        }
        Some("inc-check") => usize::from(inc_check(args.get(1).map(String::as_str)) > 0),
        Some("inc-record") => {
            inc_record(args.get(1).expect("inc-record OUT"));
            0
        }
        Some("inc-fresh") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10_000);
            let seed = args
                .get(2)
                .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
                .unwrap_or(1);
            usize::from(inc_fresh(n, seed) > 0)
        }
        _ => {
            eprintln!(
                "usage: oracle check [FAMILY] | record OUT | fresh N SEEDHEX\n       \
                 oracle inc-check [FAMILY] | inc-record OUT | inc-fresh N SEEDHEX"
            );
            2
        }
    };
    let _ = std::fs::remove_dir_all(
        std::env::temp_dir().join(format!("gitconfig-oracle-{}", std::process::id())),
    );
    std::process::exit(code as i32);
}
