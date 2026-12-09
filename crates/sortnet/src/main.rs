//! `sortnet` command line tool.
//!
//! ```text
//! sortnet verify <file.txt>... [--threads T] [--redundant]   exhaustive 2^n check
//! sortnet info <file.txt>                                    n, depth, size, symmetry
//! sortnet gen batcher|bitonic <n>                             print a generated network
//! sortnet prune <file.txt>                                   drop never-swapping comparators
//! sortnet drop <file.txt> top|bottom                         remove an extreme channel
//! sortnet untangle <file.txt>                                generalized -> standard
//! sortnet records <file.txt>...                             verify + compare with best known bounds
//! sortnet selftest [--n ARRAYS]                              kernels vs sort_unstable (0-1 + random)
//! sortnet bench [--quick]                                    kernel throughput vs sort_unstable
//! sortnet search ...                                         see `sortnet search help`
//! ```
use sortnet::{Network, batcher_odd_even, bitonic, verify_with};
use std::process::ExitCode;

// a byte-for-byte copy of scripts/cli_std.rs (scripts/cli-sync.sh): not reformatted here
#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
sortnet - sorting networks: 2^n bitsliced verifier, SAT-based depth search, and
branchless/SIMD small-sort kernels

usage:
  sortnet verify FILE... [--threads T] [--redundant]   exhaustive 2^n check
  sortnet info FILE                                    n, depth, size, symmetry
  sortnet gen batcher|bitonic N                        print a generated network
  sortnet prune FILE                                   drop never-swapping comparators
  sortnet drop FILE top|bottom                         remove an extreme channel
  sortnet untangle FILE                                generalized -> standard
  sortnet records FILE...                              verify + compare with best known bounds
  sortnet selftest [--n ARRAYS]                        kernels vs sort_unstable (0-1 + random)
  sortnet bench [--quick]                              kernel throughput vs sort_unstable
  sortnet search ...                                   depth search; see 'sortnet search help'

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success / sorts, 1 not a sorting network or a check failed,
2 usage or I/O error
";

const KNOWN: [&str; 8] = ["--threads", "--beam", "--seed", "--out", "--n", "--k", "--redundant", "--quick"];

fn load(path: &str) -> Network {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| die(&format!("{path}: {e}")));
    Network::parse(&text, None).unwrap_or_else(|e| die(&format!("{path}: {e}")))
}

fn die(msg: &str) -> ! {
    eprintln!("sortnet: {msg}");
    std::process::exit(2)
}

fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn opt<T: std::str::FromStr>(args: &[String], name: &str) -> Option<T> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(|v| {
            v.parse()
                .unwrap_or_else(|_| die(&format!("bad value for {name}")))
        })
}

fn positional(args: &[String]) -> Vec<&String> {
    let mut out = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
            continue;
        }
        if a.starts_with("--") {
            skip = matches!(
                a.as_str(),
                "--threads" | "--beam" | "--seed" | "--out" | "--n" | "--k"
            );
            continue;
        }
        out.push(a);
    }
    out
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().cloned() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    };
    let rest = &args[1..];
    if cmd != "search" {
        if let Some(o) = rest.iter().find(|a| a.starts_with("--") && !KNOWN.contains(&a.as_str())) {
            cli::usage_error(format_args!("unknown option '{o}'"));
        }
    }
    match cmd.as_str() {
        "verify" => {
            let threads = opt(rest, "--threads").unwrap_or(0);
            let red = flag(rest, "--redundant");
            let mut ok = true;
            for path in positional(rest) {
                let net = load(path);
                let r = verify_with(&net, threads, red);
                println!(
                    "{path}: n={} depth={} size={} symmetric={} -> {} (2^{} inputs via {} states, {:.3}s, {}){}",
                    net.channels(),
                    net.depth(),
                    net.size(),
                    net.is_reflection_symmetric(),
                    if r.sorts { "SORTS" } else { "NOT SORTING" },
                    net.channels(),
                    r.states_checked,
                    r.elapsed.as_secs_f64(),
                    sortnet::simd_level(),
                    if red {
                        format!(" never_swaps={:?}", r.never_swaps)
                    } else {
                        String::new()
                    }
                );
                if let Some(x) = r.counterexample {
                    let bits: String = (0..net.channels())
                        .map(|c| if (x >> c) & 1 == 1 { '1' } else { '0' })
                        .collect();
                    println!("  counterexample input (channel 0 first): {bits}");
                }
                ok &= r.sorts;
            }
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "info" => {
            for path in positional(rest) {
                let net = load(path);
                println!(
                    "{path}: n={} depth={} size={} standard={} symmetric={}",
                    net.channels(),
                    net.depth(),
                    net.size(),
                    net.is_standard(),
                    net.is_reflection_symmetric()
                );
            }
            ExitCode::SUCCESS
        }
        "gen" => {
            let p = positional(rest);
            let kind = p.first().map(|s| s.as_str()).unwrap_or("batcher");
            let n: usize = p
                .get(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or_else(|| die("gen <kind> <n>"));
            let net = match kind {
                "batcher" => batcher_odd_even(n),
                "bitonic" => bitonic(n),
                _ => die("kind must be batcher or bitonic"),
            };
            print!("{net}");
            ExitCode::SUCCESS
        }
        "prune" => {
            let p = positional(rest);
            let net = load(p.first().unwrap_or_else(|| die("prune <file>")));
            let r = verify_with(&net, 0, true);
            if !r.sorts {
                die("not a sorting network");
            }
            let pruned = net.without(&r.never_swaps);
            eprintln!(
                "removed {} never-swapping comparators: size {} -> {}",
                r.never_swaps.len(),
                net.size(),
                pruned.size()
            );
            print!("{pruned}");
            ExitCode::SUCCESS
        }
        "drop" => {
            let p = positional(rest);
            let net = load(p.first().unwrap_or_else(|| die("drop <file> top|bottom")));
            let bottom = p.get(1).map(|s| s.as_str()) != Some("top");
            print!("{}", net.drop_extreme_channel(bottom));
            ExitCode::SUCCESS
        }
        "untangle" => {
            let p = positional(rest);
            let net = load(p.first().unwrap_or_else(|| die("untangle <file>")));
            print!("{}", net.untangle());
            ExitCode::SUCCESS
        }
        "records" => {
            // exhaustive check + comparison with the bound snapshot
            let mut ok = true;
            for path in positional(rest) {
                let net = load(path);
                let r = verify_with(&net, 0, false);
                let (n, d, s) = (net.channels(), net.depth(), net.size());
                let ub = sortnet::records::DEPTH_UB.get(n).copied();
                println!(
                    "{path}: n={n} depth={d} size={s} verified={} best_known_depth={} -> {}",
                    r.sorts,
                    ub.map(|u| u.to_string()).unwrap_or("-".into()),
                    if r.sorts {
                        sortnet::records::classify(n, d, s)
                    } else {
                        "INVALID"
                    }
                );
                ok &= r.sorts;
            }
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "selftest" => {
            let ok = sortnet::selftest::run(opt(rest, "--n").unwrap_or(10_000_000usize));
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "bench" => sortnet_bench(flag(rest, "--quick")),
        "search" => sortnet::search::cli::run(rest),
        _ => cli::usage_error(format_args!("unknown command '{cmd}'")),
    }
}

fn sortnet_bench(quick: bool) -> ExitCode {
    let min = std::env::var("SORTNET_MIN_SPEEDUP")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5.0);
    let ok = sortnet::bench::run(quick, min);
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
