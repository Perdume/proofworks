//! `sortnet search ...` subcommands (prefix generation, CNF encoding, model decoding).
//!
//! ```text
//! sortnet search outputs <net.txt>
//! sortnet search dump <spec> --out <file> [--fix c=1,..]   (outputs as raw little-endian u64)
//! sortnet search prefix <spec> [--beam B] [--keep K] [--asym] [--threads T] [--out DIR]
//!     [--extend-last] [--nowithin "0-7,22-29;8-21"]
//!     spec: green<d> | vv16 | vv16x2 | file:<path> | stack:<specA>+<specB>
//! sortnet search encode <prefix.txt> --depth D [--asym] [--noend] [--both] [--fix c=1,..]
//!     [--merge-last] [--sym-layers K] [--idle c,..] [--first-nowithin "0-7,22-29;8-21"]
//!     [--groups] --out <base>
//!     writes <base>.lits (raw i32 clauses), <base>.map, with --dimacs <base>.cnf, and with
//!     --groups <base>.groups (first clause index and vector of each encoded vector)
//! sortnet search decode <prefix.txt> <base.map> <model.txt> --out <net.txt>
//!     model: whitespace-separated signed literals (DIMACS "v" lines accepted)
//! ```
use super::*;
use crate::verify::verify_with;
use std::process::ExitCode;

fn die(msg: &str) -> ! {
    eprintln!("sortnet search: {msg}");
    std::process::exit(2)
}

fn opt(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

/// "0-7,22-29" -> channels (dies on a bad item or a channel >= n).
fn parse_channels(spec: &str, n: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for item in spec.split(',').filter(|x| !x.is_empty()) {
        let (a, b) = match item.split_once('-') {
            Some((a, b)) => (a, b),
            None => (item, item),
        };
        let (a, b): (usize, usize) = match (a.trim().parse(), b.trim().parse()) {
            (Ok(a), Ok(b)) if a <= b && b < n => (a, b),
            _ => die(&format!("bad channel list item {item:?}")),
        };
        out.extend(a..=b);
    }
    out
}

fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn positional(args: &[String]) -> Vec<String> {
    let takes = [
        "--beam",
        "--keep",
        "--threads",
        "--out",
        "--depth",
        "--tau",
        "--first-k",
        "--from",
        "--fix",
        "--sym-layers",
        "--idle",
        "--first-nowithin",
        "--nowithin",
    ];
    let mut out = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
            continue;
        }
        if a.starts_with("--") {
            skip = takes.contains(&a.as_str());
            continue;
        }
        out.push(a.clone());
    }
    out
}

fn load(path: &str) -> Network {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| die(&format!("{path}: {e}")));
    Network::parse(&text, None).unwrap_or_else(|e| die(&format!("{path}: {e}")))
}

/// Parse an involution: `refl` (c -> n-1-c), `hyper<k>` (hypercube involution with k bit swaps),
/// or an explicit comma-separated list.
pub fn tau_spec(spec: &str, n: usize) -> Vec<u8> {
    if spec == "refl" {
        return reflection(n);
    }
    if let Some(k) = spec.strip_prefix("hyper") {
        let d = n.trailing_zeros();
        let k: usize = k.parse().unwrap_or_else(|_| die("hyper<k>"));
        let t = hypercube_involutions(d)
            .get(k)
            .unwrap_or_else(|| die("too many swaps"))
            .1
            .clone();
        check_tau(&t, n);
        return t;
    }
    let t: Vec<u8> = spec
        .split(',')
        .map(|x| x.parse().unwrap_or_else(|_| die("bad --tau")))
        .collect();
    check_tau(&t, n);
    t
}

/// An involution usable as a mirror: `tau(tau(c)) = c` and at most `n % 2` fixed points (it must
/// be conjugate to the reflection).
fn check_tau(t: &[u8], n: usize) {
    if t.len() != n || (0..n).any(|c| t[t[c] as usize] as usize != c) {
        die("--tau must be an involution on all channels");
    }
    let fixed = (0..n).filter(|&c| t[c] as usize == c).count();
    if fixed > n % 2 {
        die(&format!(
            "--tau has {fixed} fixed channels; a mirror may fix at most {}",
            n % 2
        ));
    }
}

/// `--fix c=1,d=0`, if given.
fn fixed_opt(rest: &[String], n: usize) -> Vec<(usize, bool)> {
    opt(rest, "--fix")
        .map(|s| parse_fixed(&s, n).unwrap_or_else(|e| die(&e)))
        .unwrap_or_default()
}

/// Outputs of `net` with the `--fix` inputs, closed under `tau` when a symmetric suffix is wanted.
fn fixed_outputs(net: &Network, fixed: &[(usize, bool)], tau: Option<&[u8]>) -> VecSet {
    let o = outputs_fixed(net, fixed);
    match tau {
        Some(t) if !fixed.is_empty() => close_under(&o, net.channels(), t),
        _ => o,
    }
}

/// Build a prefix from a spec string.
pub fn prefix_spec(spec: &str) -> Network {
    if let Some(rest) = spec.strip_prefix("head") {
        // head<k>:<spec> = first k layers of <spec>
        if let Some((k, inner)) = rest.split_once(':') {
            if let Ok(k) = k.parse::<usize>() {
                let net = prefix_spec(inner);
                let layers = net.layers().iter().take(k).cloned().collect();
                return Network::from_layers(net.channels(), layers).unwrap();
            }
        }
    }
    if let Some(rest) = spec.strip_prefix("nest:") {
        let (a, b) = rest
            .split_once('+')
            .unwrap_or_else(|| die("nest:<outer>+<inner>"));
        return nest(&prefix_spec(a), &prefix_spec(b));
    }
    if let Some(rest) = spec.strip_prefix("stack:") {
        let (a, b) = rest.split_once('+').unwrap_or_else(|| die("stack:<a>+<b>"));
        return stack(&prefix_spec(a), &prefix_spec(b));
    }
    if let Some(path) = spec.strip_prefix("file:") {
        return load(path);
    }
    if let Some(d) = spec.strip_prefix("green") {
        return green(d.parse().unwrap_or_else(|_| die("green<d>")));
    }
    match spec {
        "vv16" => van_voorhis16_prefix(),
        "vv16x2" => stack(&van_voorhis16_prefix(), &van_voorhis16_prefix()),
        _ => die(&format!("unknown prefix spec {spec}")),
    }
}

/// Entry point for `sortnet search`.
pub fn run(args: &[String]) -> ExitCode {
    let Some(cmd) = args.first() else {
        die("outputs|prefix|encode|decode")
    };
    let rest = &args[1..];
    let pos = positional(rest);
    let threads: usize = opt(rest, "--threads")
        .map(|t| t.parse().unwrap_or_else(|_| die("--threads")))
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|p| p.get())
                .unwrap_or(1)
        });
    match cmd.as_str() {
        "outputs" => {
            let net = prefix_spec(&format!(
                "file:{}",
                pos.first().unwrap_or_else(|| die("outputs <net>"))
            ));
            let t = std::time::Instant::now();
            let o = outputs(&net);
            let n = net.channels();
            let uns = o.iter().filter(|&&v| !is_sorted_vec(v, n)).count();
            println!(
                "n={n} depth={} outputs={} unsorted={} ({:.2}s)",
                net.depth(),
                o.len(),
                uns,
                t.elapsed().as_secs_f64()
            );
            ExitCode::SUCCESS
        }
        "dump" => {
            // sortnet search dump <spec> --out <file> [--fix ..]: outputs as raw little-endian u64
            let spec = pos
                .first()
                .unwrap_or_else(|| die("dump <spec> --out <file>"));
            let net = prefix_spec(spec);
            let fixed = fixed_opt(rest, net.channels());
            let o = outputs_fixed(&net, &fixed);
            let out = opt(rest, "--out").unwrap_or_else(|| die("--out"));
            let bytes: Vec<u8> = o.iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(&out, bytes).unwrap_or_else(|e| die(&e.to_string()));
            println!("n={} outputs={} -> {out}", net.channels(), o.len());
            ExitCode::SUCCESS
        }
        "prefix" => {
            let spec = pos.first().unwrap_or_else(|| die("prefix <spec>"));
            let base = prefix_spec(spec);
            let n = base.channels();
            let beam: usize = opt(rest, "--beam")
                .map(|b| b.parse().unwrap())
                .unwrap_or(64);
            let keep: usize = opt(rest, "--keep").map(|b| b.parse().unwrap()).unwrap_or(8);
            let tau: Option<Vec<u8>> = if flag(rest, "--asym") {
                None
            } else {
                Some(
                    opt(rest, "--tau")
                        .map(|t| tau_spec(&t, n))
                        .unwrap_or_else(|| reflection(n)),
                )
            };
            let t = std::time::Instant::now();
            let fixed = fixed_opt(rest, n);
            let o = fixed_outputs(&base, &fixed, tau.as_deref());
            println!(
                "base {spec}: n={n} depth={} outputs={} fixed={:?} ({:.2}s)",
                base.depth(),
                o.len(),
                fixed,
                t.elapsed().as_secs_f64()
            );
            if let Some(t) = &tau {
                if !closed_under(&o, n, t) {
                    die("base outputs are not closed under the chosen involution");
                }
            }
            // --extend-last: the spec's last layer is partial; the beam completes it instead of
            // adding a new layer. --nowithin "A;B": only comparators between different groups.
            let extend = flag(rest, "--extend-last");
            let start: Vec<Comparator> = if extend {
                base.layers().last().cloned().unwrap_or_default()
            } else {
                Vec::new()
            };
            let group: Option<Vec<u8>> = opt(rest, "--nowithin").map(|spec| {
                let mut g = vec![0u8; n];
                for (k, part) in spec.split(';').filter(|p| !p.is_empty()).enumerate() {
                    for c in parse_channels(part, n) {
                        g[c] = (k + 1) as u8;
                    }
                }
                g
            });
            let res = beam_layer_from(
                n,
                &o,
                beam,
                tau.as_deref(),
                threads,
                &start,
                group.as_deref(),
            );
            let base = if extend {
                Network::from_layers(n, base.layers()[..base.depth() - 1].to_vec()).unwrap()
            } else {
                base
            };
            println!(
                "beam={beam} tau={:?}: {:.2}s",
                opt(rest, "--tau").unwrap_or_else(|| if tau.is_some() {
                    "refl".into()
                } else {
                    "none".into()
                }),
                t.elapsed().as_secs_f64()
            );
            let out = opt(rest, "--out");
            if let Some(dir) = &out {
                std::fs::create_dir_all(dir).unwrap_or_else(|e| die(&format!("{dir}: {e}")));
            }
            for (rank, p) in res.iter().take(keep).enumerate() {
                let mut layers = base.layers().to_vec();
                layers.push(p.layer.clone());
                let net = Network::from_layers(n, layers).unwrap();
                let uns = p.set.iter().filter(|&&v| !is_sorted_vec(v, n)).count();
                println!(
                    "  #{rank}: outputs={} unsorted={} layer({} cmp)={:?}",
                    p.set.len(),
                    uns,
                    p.layer.len(),
                    p.layer
                );
                if let Some(dir) = &out {
                    let path = format!("{dir}/p{rank:02}_o{}.txt", p.set.len());
                    std::fs::write(
                        &path,
                        format!(
                            "# prefix {spec} + beam layer, outputs={}\n{net}",
                            p.set.len()
                        ),
                    )
                    .unwrap_or_else(|e| die(&format!("{path}: {e}")));
                }
            }
            ExitCode::SUCCESS
        }
        "orient" => {
            // sortnet search orient <prefix.txt> --tau T: relabel so that the involution T becomes
            // the plain reflection (pairs {c, T(c)} -> {p, n-1-p}); prints the (possibly
            // generalized) relabelled prefix.
            let net = load(pos.first().unwrap_or_else(|| die("orient <prefix>")));
            let n = net.channels();
            let tau = tau_spec(&opt(rest, "--tau").unwrap_or_else(|| die("--tau")), n);
            let o = outputs(&net);
            if !closed_under(&o, n, &tau) {
                die("prefix outputs are not closed under --tau");
            }
            let mut perm = vec![0u8; n];
            let mut pos_top = 0usize;
            for c in 0..n {
                let m = tau[c] as usize;
                if m > c {
                    perm[c] = pos_top as u8;
                    perm[m] = (n - 1 - pos_top) as u8;
                    pos_top += 1;
                } else if m == c {
                    perm[c] = (n / 2) as u8;
                }
            }
            let rel = net.relabel(&perm);
            assert!(closed_under(&outputs(&rel), n, &reflection(n)));
            print!("{rel}");
            ExitCode::SUCCESS
        }
        "grow" => {
            // sortnet search grow <n> --depth D --beam B [--asym] [--keep K] [--out DIR]
            let from = opt(rest, "--from").map(|f| prefix_spec(&f));
            let n: usize = match &from {
                Some(f) => f.channels(),
                None => pos
                    .first()
                    .unwrap_or_else(|| die("grow <n>"))
                    .parse()
                    .unwrap(),
            };
            let depth: usize = opt(rest, "--depth")
                .map(|d| d.parse().unwrap())
                .unwrap_or(5);
            let beam: usize = opt(rest, "--beam")
                .map(|b| b.parse().unwrap())
                .unwrap_or(16);
            let keep: usize = opt(rest, "--keep").map(|b| b.parse().unwrap()).unwrap_or(8);
            let tau = if flag(rest, "--asym") {
                None
            } else {
                Some(reflection(n))
            };
            let t = std::time::Instant::now();
            let res = match (from, opt(rest, "--first-k")) {
                (Some(f), _) => grow_from(f, depth, beam, tau.as_deref(), threads),
                (None, k) => match k {
                    Some(k) => grow_from(
                        symmetric_first_layer(n, k.parse().unwrap()),
                        depth,
                        beam,
                        tau.as_deref(),
                        threads,
                    ),
                    None => grow_prefixes(n, depth, beam, tau.as_deref(), threads),
                },
            };
            println!(
                "grow n={n} depth={depth} beam={beam} symmetric={}: {:.1}s",
                tau.is_some(),
                t.elapsed().as_secs_f64()
            );
            if let Some(dir) = opt(rest, "--out") {
                std::fs::create_dir_all(&dir).unwrap();
                for (rank, (net, set)) in res.iter().take(keep).enumerate() {
                    let tag = opt(rest, "--first-k")
                        .map(|k| format!("_k{k}"))
                        .unwrap_or_default();
                    std::fs::write(
                        format!("{dir}/n{n}_d{depth}{tag}_r{rank:02}_o{}.txt", set.len()),
                        net.to_string(),
                    )
                    .unwrap();
                }
            }
            for (rank, (net, set)) in res.iter().take(keep).enumerate() {
                println!("  #{rank}: outputs={} size={}", set.len(), net.size());
            }
            ExitCode::SUCCESS
        }
        "encode" => {
            let prefix = load(pos.first().unwrap_or_else(|| die("encode <prefix>")));
            let n = prefix.channels();
            let depth: usize = opt(rest, "--depth")
                .unwrap_or_else(|| die("--depth"))
                .parse()
                .unwrap();
            let base = opt(rest, "--out").unwrap_or_else(|| die("--out"));
            let opts = EncodeOptions {
                depth,
                symmetric: !flag(rest, "--asym"),
                end_constraints: !flag(rest, "--noend"),
                both_directions: flag(rest, "--both"),
                dual_reduction: !flag(rest, "--nodual"),
                first_blocked: Vec::new(),
                first_group: Vec::new(),
                sym_layers: opt(rest, "--sym-layers")
                    .map(|k| k.parse().unwrap_or_else(|_| die("--sym-layers"))),
            };
            let mut opts = opts;
            let merge_last = flag(rest, "--merge-last");
            let t = std::time::Instant::now();
            // the involution the suffix must be symmetric under (in prefix channels)
            let tau: Option<Vec<u8>> = if !opts.symmetric {
                None
            } else if let Some(spec) = opt(rest, "--tau") {
                Some(tau_spec(&spec, n))
            } else {
                Some(reflection(n))
            };
            let fixed = fixed_opt(rest, n);
            let o = fixed_outputs(&prefix, &fixed, tau.as_deref());
            if let Some(t) = &tau {
                if !closed_under(&o, n, t) {
                    die(
                        "prefix outputs are not closed under the chosen involution; use --asym or another --tau",
                    );
                }
            }
            let perm = if flag(rest, "--noperm") {
                if tau
                    .as_deref()
                    .is_some_and(|t| t != reflection(n).as_slice())
                {
                    die("--noperm needs the plain reflection");
                }
                (0..n as u8).collect()
            } else {
                window_permutation(&o, n, tau.as_deref())
            };
            if merge_last {
                // the first suffix layer completes the prefix's (partial) last layer
                let mut blocked = vec![false; n];
                for &(i, j) in prefix
                    .layers()
                    .last()
                    .unwrap_or_else(|| die("empty prefix"))
                {
                    blocked[perm[i as usize] as usize] = true;
                    blocked[perm[j as usize] as usize] = true;
                }
                opts.first_blocked = blocked;
            }
            if let Some(list) = opt(rest, "--idle") {
                // prefix channels that stay idle in the first suffix layer (for cube splitting);
                // a symmetric suffix leaves their mirror images idle too
                if opts.first_blocked.is_empty() {
                    opts.first_blocked = vec![false; n];
                }
                for c in list.split(',').filter(|c| !c.is_empty()) {
                    let c: usize = c.parse().unwrap_or_else(|_| die("--idle c,d,..."));
                    if c >= n {
                        die("--idle channel out of range");
                    }
                    let p = perm[c] as usize;
                    opts.first_blocked[p] = true;
                    if opts.symmetric && opts.sym_layers.is_none_or(|k| k > 0) {
                        opts.first_blocked[n - 1 - p] = true;
                    }
                }
            }
            if let Some(spec) = opt(rest, "--first-nowithin") {
                // groups of prefix channels, ';'-separated, each a list of channels and ranges
                // ("0-7,22-29;8-21"): the first suffix layer compares no two channels of one group
                opts.first_group = vec![0; n];
                for (g, part) in spec.split(';').filter(|p| !p.is_empty()).enumerate() {
                    for c in parse_channels(part, n) {
                        opts.first_group[perm[c] as usize] = (g + 1) as u8;
                    }
                }
            }
            let po = permute_set(&o, &perm);
            let cnf = encode(&po, n, &opts);
            // Raw little-endian i32 literals with 0 terminators (fast to load); DIMACS on request.
            let mut bin = Vec::with_capacity(cnf.lits.len() * 4 + 8);
            bin.extend_from_slice(&cnf.vars.to_le_bytes());
            bin.extend_from_slice(&(cnf.clauses as u32).to_le_bytes());
            for &l in &cnf.lits {
                bin.extend_from_slice(&l.to_le_bytes());
            }
            std::fs::write(format!("{base}.lits"), bin).unwrap_or_else(|e| die(&e.to_string()));
            if flag(rest, "--dimacs") {
                std::fs::write(format!("{base}.cnf"), cnf.dimacs())
                    .unwrap_or_else(|e| die(&e.to_string()));
            }
            if flag(rest, "--groups") {
                // one line per encoded vector: first clause index and the vector (suffix channel
                // order, hex); a last "end" line gives the clause count
                let mut g = String::with_capacity(cnf.groups.len() * 24);
                for &(v, start) in &cnf.groups {
                    let _ = writeln!(g, "{start} {v:x}");
                }
                let _ = writeln!(g, "end {}", cnf.clauses);
                std::fs::write(format!("{base}.groups"), g).unwrap_or_else(|e| die(&e.to_string()));
            }
            let mut m = String::new();
            let _ = writeln!(m, "n {n}\ndepth {depth}");
            if merge_last {
                let _ = writeln!(m, "merge_last 1");
            }
            if !fixed.is_empty() {
                let f: Vec<String> = fixed
                    .iter()
                    .map(|&(c, v)| format!("{c}={}", v as u8))
                    .collect();
                let _ = writeln!(m, "fix {}", f.join(","));
            }
            let _ = writeln!(
                m,
                "perm {}",
                perm.iter()
                    .map(|p| p.to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            for &(k, i, j, v) in &cnf.gmap {
                let _ = writeln!(m, "g {k} {i} {j} {v}");
            }
            std::fs::write(format!("{base}.map"), m).unwrap_or_else(|e| die(&e.to_string()));
            println!(
                "encoded n={n} prefix_depth={} suffix_depth={depth} outputs={} fixed={:?} vectors={} avg_window={:.1} vars={} clauses={} opts={:?} ({:.2}s)",
                prefix.depth(),
                o.len(),
                fixed,
                cnf.vectors,
                cnf.window_total as f64 / cnf.vectors.max(1) as f64,
                cnf.vars,
                cnf.clauses,
                opts,
                t.elapsed().as_secs_f64()
            );
            ExitCode::SUCCESS
        }
        "decode" => {
            if pos.len() < 3 {
                die("decode <prefix> <map> <model>");
            }
            let prefix = load(&pos[0]);
            let n = prefix.channels();
            let map = std::fs::read_to_string(&pos[1]).unwrap_or_else(|e| die(&e.to_string()));
            let model = std::fs::read_to_string(&pos[2]).unwrap_or_else(|e| die(&e.to_string()));
            let truth: HashSet<i32> = model
                .split_whitespace()
                .filter_map(|t| t.parse::<i32>().ok())
                .filter(|&l| l > 0)
                .collect();
            let mut depth = 0;
            let mut fixed: Vec<(usize, bool)> = Vec::new();
            let mut merge_last = false;
            let mut perm = Vec::new();
            let mut gmap = Vec::new();
            for line in map.lines() {
                let f: Vec<&str> = line.split_whitespace().collect();
                match f.first().copied() {
                    Some("depth") => depth = f[1].parse().unwrap(),
                    Some("merge_last") => merge_last = true,
                    Some("fix") => {
                        fixed = parse_fixed(f.get(1).copied().unwrap_or(""), n)
                            .unwrap_or_else(|e| die(&e))
                    }
                    Some("perm") => {
                        perm = f[1..].iter().map(|x| x.parse::<u8>().unwrap()).collect()
                    }
                    Some("g") => gmap.push((
                        f[1].parse::<usize>().unwrap(),
                        f[2].parse::<u8>().unwrap(),
                        f[3].parse::<u8>().unwrap(),
                        f[4].parse::<u32>().unwrap(),
                    )),
                    _ => {}
                }
            }
            let cnf = Cnf {
                vars: 0,
                lits: Vec::new(),
                clauses: 0,
                gmap,
                vectors: 0,
                window_total: 0,
                groups: Vec::new(),
            };
            let suffix = cnf.decode(depth, n, &truth);
            let mut full = if merge_last {
                // fold the first suffix layer into the prefix's partial last layer (disjoint
                // channels by construction), then untangle as usual
                let rel = prefix.relabel(&perm);
                let mut layers = rel.layers().to_vec();
                let last = layers.len() - 1;
                for &(i, j) in &suffix.layers()[0] {
                    assert!(
                        layers[last]
                            .iter()
                            .all(|&(a, b)| a != i && a != j && b != i && b != j)
                    );
                    layers[last].push((i, j));
                }
                layers.extend(suffix.layers()[1..].iter().cloned());
                Network::from_layers(n, layers)
                    .unwrap_or_else(|e| die(&format!("merged network: {e:?}")))
                    .untangle()
            } else {
                assemble(&prefix, &perm, &suffix)
            };
            let n = if fixed.is_empty() {
                n
            } else {
                // the fixed prefix inputs sit on channel perm[c] of the assembled network
                let f: Vec<(usize, bool)> =
                    fixed.iter().map(|&(c, v)| (perm[c] as usize, v)).collect();
                let Some(red) = full.remove_fixed_channels(&f) else {
                    println!(
                        "decoded network does NOT sort the fixed inputs (infinities misplaced)"
                    );
                    return ExitCode::FAILURE;
                };
                println!(
                    "removed fixed channels {:?}: {} -> {} channels",
                    fixed,
                    n,
                    red.channels()
                );
                full = red;
                full.channels()
            };
            let r = verify_with(&full, threads, true);
            if !r.sorts {
                println!(
                    "decoded network does NOT sort (counterexample {:?})",
                    r.counterexample
                );
                return ExitCode::FAILURE;
            }
            let pruned = full.without(&r.never_swaps).untangle();
            let r2 = verify_with(&pruned, threads, false);
            assert!(r2.sorts, "pruned network must still sort");
            println!(
                "decoded: n={n} depth={} size={} (after removing {} never-swapping) symmetric={} verified 2^{n} in {:.2}s",
                pruned.depth(),
                pruned.size(),
                r.never_swaps.len(),
                pruned.is_reflection_symmetric(),
                r.elapsed.as_secs_f64() + r2.elapsed.as_secs_f64()
            );
            if let Some(out) = opt(rest, "--out") {
                std::fs::write(&out, pruned.to_string()).unwrap_or_else(|e| die(&e.to_string()));
                println!("wrote {out}");
            }
            ExitCode::SUCCESS
        }
        _ => die(&format!("unknown search command {cmd}")),
    }
}
