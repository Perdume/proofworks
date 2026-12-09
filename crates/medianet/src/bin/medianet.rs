//! medianet command line.
//!
//!   medianet verify [FILE.mm ...]     prove kernels (default: every embedded kernel)
//!   medianet compose SORT.mm SEL.mm   flatten sort-columns + select and prove the result
//!   medianet live FILE.mm             print the program with dead halves removed
//!   medianet filter K IN.pgm OUT.pgm  median-filter a binary PGM (8 or 16 bit)
//!   medianet bench [W H]              throughput of every type / size / method
//!   medianet perf-gate MPIXS          fail if 5x5 u8 throughput is below MPIXS
//!   medianet isa                      code path selected on this CPU
use medianet::program::{Pre, Program, Spec};
use medianet::verify::verify;
use medianet::{KernelSize, Method, kernels, median_filter_strided};
use std::process::ExitCode;
use std::time::Instant;

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
medianet - SIMD median filters built from machine-verified min/max kernels

usage:
  medianet verify [FILE.mm ...]     prove kernels (default: every embedded kernel)
  medianet compose SORT.mm SEL.mm   flatten sort-columns + select and prove the result
  medianet live FILE.mm             print the program with dead halves removed
  medianet filter K IN.pgm OUT.pgm  median-filter a binary PGM (8 or 16 bit), K = 3, 5, 7...
  medianet bench [W H]              throughput of every type / size / method
  medianet perf-gate MPIXS          fail if 5x5 u8 throughput is below MPIXS
  medianet isa                      code path selected on this CPU

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success / proved, 1 a proof, gate or file failed, 2 usage error
";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
    }
    let r = match args.first().map(String::as_str) {
        Some("verify") => cmd_verify(&args[1..]),
        Some("compose") if args.len() == 3 => cmd_compose(&args[1], &args[2]),
        Some("live") if args.len() == 2 => cmd_live(&args[1]),
        Some("filter") if args.len() == 4 => cmd_filter(&args[1], &args[2], &args[3]),
        Some("bench") => cmd_bench(&args[1..]),
        Some("perf-gate") if args.len() == 2 => cmd_perf_gate(&args[1]),
        Some("isa") => {
            println!("{}", medianet::selected_isa());
            Ok(())
        }
        Some(c @ ("compose" | "live" | "filter" | "perf-gate")) => {
            cli::usage_error(format_args!("wrong arguments for '{c}'"))
        }
        Some(c) => cli::usage_error(format_args!("unknown command '{c}'")),
        None => cli::usage_error("missing command"),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("medianet: {e}");
            ExitCode::FAILURE
        }
    }
}

fn load(path: &str) -> Result<Program, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    Program::parse(&text).map_err(|e| format!("{path}: {e}"))
}

fn describe(p: &Program) -> String {
    let pre = match p.pre {
        Pre::None => "plain".to_string(),
        Pre::Cols { cols, height } => format!("cols {cols}x{height}"),
    };
    let spec = match &p.spec {
        Spec::Median => "median".to_string(),
        Spec::Sort => "sort".to_string(),
        Spec::Ranks(r) => format!("ranks {r:?}"),
    };
    format!("n={:<3} {:<10} {:<7}", p.n, pre, spec)
}

fn cmd_verify(files: &[String]) -> Result<(), String> {
    let progs: Vec<(String, Program)> = if files.is_empty() {
        kernels::all().into_iter().map(|(n, p)| (n.to_string(), p)).collect()
    } else {
        files.iter().map(|f| load(f).map(|p| (f.clone(), p))).collect::<Result<_, _>>()?
    };
    let mut failed = 0;
    for (name, p) in &progs {
        let t0 = Instant::now();
        let rep = verify(p).map_err(|e| format!("{name}: {e}"))?;
        let dt = t0.elapsed().as_secs_f64();
        let claim_ok = p.claimed_live.is_none_or(|c| c == rep.live_ops);
        let status = match (&rep.counterexample, claim_ok) {
            (None, true) => "OK".to_string(),
            (None, false) => {
                failed += 1;
                format!("LIVE MISMATCH (header {}, recount {})", p.claimed_live.unwrap(), rep.live_ops)
            }
            (Some(c), _) => {
                failed += 1;
                let bits: String = c.input.iter().map(|b| char::from(b'0' + b)).collect();
                format!("FAIL input={bits} output#{} got {} want {}", c.output, c.got, c.want)
            }
        };
        println!(
            "{:<14} {}  instr={:<4} live={:<4} vectors={:<11} {:>8.3}s  {}",
            name,
            describe(p),
            p.instr_count(),
            rep.live_ops,
            rep.vectors,
            dt,
            status
        );
    }
    if failed > 0 { Err(format!("{failed} kernel(s) failed")) } else { Ok(()) }
}

fn cmd_compose(sort: &str, sel: &str) -> Result<(), String> {
    let (s, q) = (load(sort)?, load(sel)?);
    let full = medianet::compose::compose_columns(&s, &q)?;
    let t0 = Instant::now();
    let rep = verify(&full).map_err(|e| e.to_string())?;
    println!(
        "composed {}: n={} live={} vectors={} {:.3}s {}",
        full.name,
        full.n,
        rep.live_ops,
        rep.vectors,
        t0.elapsed().as_secs_f64(),
        if rep.ok() { "OK" } else { "FAIL" }
    );
    if rep.ok() { Ok(()) } else { Err("composition failed".into()) }
}

fn cmd_live(path: &str) -> Result<(), String> {
    print!("{}", load(path)?.without_dead_ops().to_text());
    Ok(())
}

fn read_pgm(path: &str) -> Result<(usize, usize, u16, Vec<u8>), String> {
    let data = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let mut fields = Vec::new();
    let mut i = 0;
    while fields.len() < 4 {
        while i < data.len() && data[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < data.len() && data[i] == b'#' {
            while i < data.len() && data[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let s = i;
        while i < data.len() && !data[i].is_ascii_whitespace() {
            i += 1;
        }
        if s == i {
            return Err(format!("{path}: truncated PGM header"));
        }
        fields.push(String::from_utf8_lossy(&data[s..i]).to_string());
    }
    if fields[0] != "P5" {
        return Err(format!("{path}: only binary PGM (P5) is supported"));
    }
    let w: usize = fields[1].parse().map_err(|_| "bad width")?;
    let h: usize = fields[2].parse().map_err(|_| "bad height")?;
    let maxv: u16 = fields[3].parse().map_err(|_| "bad maxval")?;
    Ok((w, h, maxv, data[i + 1..].to_vec()))
}

fn cmd_filter(k: &str, input: &str, output: &str) -> Result<(), String> {
    let size = k.parse().ok().and_then(KernelSize::from_side).ok_or("K must be 3, 5 or 7")?;
    let (w, h, maxv, body) = read_pgm(input)?;
    let mut out = format!("P5\n{w} {h}\n{maxv}\n").into_bytes();
    if maxv < 256 {
        let src = &body[..w * h];
        let mut dst = vec![0u8; w * h];
        median_filter_strided(src, w, &mut dst, w, w, h, size, Method::Auto).map_err(|e| e.to_string())?;
        out.extend_from_slice(&dst);
    } else {
        let src: Vec<u16> = body.chunks_exact(2).take(w * h).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        let mut dst = vec![0u16; w * h];
        median_filter_strided(&src, w, &mut dst, w, w, h, size, Method::Auto).map_err(|e| e.to_string())?;
        for v in dst {
            out.extend_from_slice(&v.to_be_bytes());
        }
    }
    std::fs::write(output, out).map_err(|e| format!("{output}: {e}"))
}

fn bench_one<T: medianet::Pixel>(img: &[T], w: usize, h: usize, size: KernelSize, method: Method) -> f64 {
    let mut dst = vec![T::default(); w * h];
    let mut best = f64::INFINITY;
    for _ in 0..5 {
        let t0 = Instant::now();
        median_filter_strided(img, w, &mut dst, w, w, h, size, method).unwrap();
        best = best.min(t0.elapsed().as_secs_f64());
    }
    std::hint::black_box(&dst);
    (w * h) as f64 / best / 1e6
}

fn cmd_perf_gate(floor: &str) -> Result<(), String> {
    let floor: f64 = floor.parse().map_err(|_| "bad floor")?;
    let (w, h) = (4096, 4096);
    let mut s = 12345u32;
    let img: Vec<u8> = (0..w * h)
        .map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            (s >> 24) as u8
        })
        .collect();
    let mps = bench_one(&img, w, h, KernelSize::K5, Method::Auto);
    println!("perf-gate: 5x5 u8 {w}x{h} {mps:.1} Mpix/s (floor {floor}, isa {})", medianet::selected_isa());
    if mps >= floor { Ok(()) } else { Err(format!("5x5 u8 throughput {mps:.1} below floor {floor}")) }
}

fn cmd_bench(args: &[String]) -> Result<(), String> {
    let w: usize = args.first().map_or(Ok(4096), |s| s.parse()).map_err(|_| "bad width")?;
    let h: usize = args.get(1).map_or(Ok(4096), |s| s.parse()).map_err(|_| "bad height")?;
    let mut s = 12345u32;
    let mut rnd = move || {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        s
    };
    let u8img: Vec<u8> = (0..w * h).map(|_| (rnd() >> 24) as u8).collect();
    let u16img: Vec<u16> = (0..w * h).map(|_| (rnd() >> 16) as u16).collect();
    let f32img: Vec<f32> = (0..w * h).map(|_| (rnd() >> 8) as f32 / 16777216.0).collect();
    println!("isa={} image={w}x{h} single thread, best of 5, Mpix/s", medianet::selected_isa());
    for size in [KernelSize::K3, KernelSize::K5, KernelSize::K7] {
        for method in [Method::Direct, Method::Separable] {
            if size == KernelSize::K7 && method == Method::Direct {
                continue;
            }
            println!(
                "{}x{} {:<9}  u8 {:8.1}  u16 {:8.1}  f32 {:8.1}",
                size.side(),
                size.side(),
                format!("{method:?}"),
                bench_one(&u8img, w, h, size, method),
                bench_one(&u16img, w, h, size, method),
                bench_one(&f32img, w, h, size, method)
            );
        }
    }
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    for size in [KernelSize::K3, KernelSize::K5, KernelSize::K7] {
        let mut dst = vec![0u8; w * h];
        let mut best = f64::INFINITY;
        for _ in 0..5 {
            let t0 = Instant::now();
            medianet::median_filter_threads(&u8img, w, &mut dst, w, w, h, size, Method::Auto, 0).unwrap();
            best = best.min(t0.elapsed().as_secs_f64());
        }
        println!("{}x{} Auto, {threads} threads  u8 {:8.1}", size.side(), size.side(), (w * h) as f64 / best / 1e6);
    }
    Ok(())
}
