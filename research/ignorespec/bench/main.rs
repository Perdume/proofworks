//! ignorespec against the `ignore` crate (ripgrep, fd) on the Linux kernel's
//! .gitignore files.
//!
//!   ignorespec-bench TREE PATHS [REPS] [GIT_ANSWERS]
//!
//! TREE holds every .gitignore at its place (kernel.sh), PATHS one path per
//! line (files, relative to TREE). Two measurements, best of REPS runs each:
//!
//!   top      the top-level .gitignore alone, each path matched directly
//!            ignorespec PatternList::last_match  vs  ignore Gitignore::matched
//!   tree     every .gitignore, git's decision (a path inside an excluded
//!            directory is excluded; deeper files win)
//!            ignorespec Ignore::decide  vs  the same walk over one ignore
//!            Gitignore per directory (Gitignore::matched on each leading
//!            directory, deepest file first)
//!
//! GIT_ANSWERS (optional): the paths git reports as ignored, one per line
//! (`git check-ignore --stdin` in TREE); both implementations are compared
//! with it.
//!
//! Exit status 1 unless ignorespec is at least as fast as `ignore` in both
//! measurements and (with GIT_ANSWERS) gives git's answer for every path.
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use ignore::Match;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn gitignores(tree: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let dir = tree.join(&rel);
        for e in std::fs::read_dir(&dir).unwrap() {
            let e = e.unwrap();
            let name = e.file_name().into_string().unwrap();
            if name == ".git" {
                continue;
            }
            if e.file_type().unwrap().is_dir() {
                stack.push(rel.join(&name));
            } else if name == ".gitignore" {
                out.push((rel.to_str().unwrap().to_string(), std::fs::read(e.path()).unwrap()));
            }
        }
    }
    out.sort();
    out
}

fn best<F: FnMut() -> usize>(reps: usize, mut f: F) -> (f64, usize) {
    let mut t = f64::MAX;
    let mut n = 0;
    for _ in 0..reps {
        let s = Instant::now();
        n = f();
        t = t.min(s.elapsed().as_secs_f64());
    }
    (t, n)
}

fn build_ignore(tree: &Path, dir: &str, text: &[u8]) -> Gitignore {
    let mut b = GitignoreBuilder::new(tree.join(dir));
    for l in std::str::from_utf8(text).unwrap().lines() {
        b.add_line(None, l).unwrap();
    }
    b.build().unwrap()
}

/// git's walk with the `ignore` crate as the matcher.
fn ignore_decide(lists: &HashMap<&str, Gitignore>, abs: &str, rel_at: usize) -> bool {
    let rel = &abs[rel_at..];
    let mut active: Vec<&Gitignore> = Vec::with_capacity(8);
    if let Some(g) = lists.get("") {
        active.push(g);
    }
    for (k, c) in rel.bytes().enumerate() {
        if c != b'/' {
            continue;
        }
        let anc = Path::new(&abs[..rel_at + k]);
        for g in active.iter().rev() {
            match g.matched(anc, true) {
                Match::Ignore(_) => return true,
                Match::Whitelist(_) => break,
                Match::None => {}
            }
        }
        if let Some(g) = lists.get(&rel[..k]) {
            active.push(g);
        }
    }
    for g in active.iter().rev() {
        match g.matched(Path::new(abs), false) {
            Match::Ignore(_) => return true,
            Match::Whitelist(_) => return false,
            Match::None => {}
        }
    }
    false
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let tree = std::fs::canonicalize(&a[1]).unwrap();
    let paths: Vec<String> = std::fs::read_to_string(&a[2]).unwrap().lines().map(String::from).collect();
    let reps: usize = a.get(3).map_or(5, |s| s.parse().unwrap());
    let git: Option<HashSet<String>> =
        a.get(4).map(|f| std::fs::read_to_string(f).unwrap().lines().map(String::from).collect());
    let files = gitignores(&tree);
    let lines: usize = files.iter().map(|(_, t)| t.split(|&c| c == b'\n').count()).sum();
    println!("{} paths, {} .gitignore files ({} lines), best of {}", paths.len(), files.len(), lines, reps);

    let root = format!("{}/", tree.to_str().unwrap());
    let abs: Vec<String> = paths.iter().map(|p| format!("{root}{p}")).collect();
    let top = &files.iter().find(|(d, _)| d.is_empty()).unwrap().1;

    // top: one list, direct match
    let list = ignorespec::PatternList::parse(".gitignore", b"", top);
    let mode = ignorespec::Mode::default();
    let (t_is, n_is) = best(reps, || {
        paths
            .iter()
            .filter(|p| {
                let p = p.as_bytes();
                let bn = p.iter().rposition(|&c| c == b'/').map_or(0, |i| i + 1);
                list.last_match(p, bn, false, mode).is_some_and(|i| !list.patterns()[i].negative())
            })
            .count()
    });
    let g = build_ignore(&tree, "", top);
    let (t_ig, n_ig) = best(reps, || abs.iter().filter(|p| g.matched(Path::new(p.as_str()), false).is_ignore()).count());
    let mut ok = t_is <= t_ig;
    println!(
        "top   ignorespec {:7.1} ns/path ({} ignored)   ignore {:7.1} ns/path ({} ignored)   ratio {:.2}x",
        t_is * 1e9 / paths.len() as f64,
        n_is,
        t_ig * 1e9 / paths.len() as f64,
        n_ig,
        t_ig / t_is
    );

    // tree: every .gitignore, git's decision
    let s = Instant::now();
    let mut ig = ignorespec::Ignore::new();
    for (d, t) in &files {
        ig.add_gitignore(d.as_bytes(), t);
    }
    let b_is = s.elapsed().as_secs_f64();
    let s = Instant::now();
    let lists: HashMap<&str, Gitignore> = files.iter().map(|(d, t)| (d.as_str(), build_ignore(&tree, d, t))).collect();
    let b_ig = s.elapsed().as_secs_f64();
    let (t_is, n_is) = best(reps, || paths.iter().filter(|p| ig.is_ignored(p.as_bytes(), false)).count());
    let (t_ig, n_ig) = best(reps, || abs.iter().filter(|p| ignore_decide(&lists, p, root.len())).count());
    ok &= t_is <= t_ig;
    println!(
        "tree  ignorespec {:7.1} ns/path ({} ignored)   ignore {:7.1} ns/path ({} ignored)   ratio {:.2}x",
        t_is * 1e9 / paths.len() as f64,
        n_is,
        t_ig * 1e9 / paths.len() as f64,
        n_ig,
        t_ig / t_is
    );
    println!("build ignorespec {:.2} ms   ignore {:.2} ms", b_is * 1e3, b_ig * 1e3);

    if let Some(git) = git {
        let mut d_is = 0;
        let mut d_ig = 0;
        let mut shown = 0;
        for (p, ab) in paths.iter().zip(&abs) {
            let want = git.contains(p);
            if ig.is_ignored(p.as_bytes(), false) != want {
                d_is += 1;
            }
            if ignore_decide(&lists, ab, root.len()) != want {
                d_ig += 1;
                if shown < 5 {
                    shown += 1;
                    println!("  ignore differs: {p} (git: {})", if want { "ignored" } else { "not ignored" });
                }
            }
        }
        println!("vs git ({} ignored): ignorespec {} differ, ignore {} differ", git.len(), d_is, d_ig);
        ok &= d_is == 0;
    }
    println!("bench gate: {}", if ok { "PASS" } else { "FAIL" });
    std::process::exit(if ok { 0 } else { 1 });
}
