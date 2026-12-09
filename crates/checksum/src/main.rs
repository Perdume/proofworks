//! `checksum` CLI: checksums of standard input, Hamming-distance profiles of
//! CRC polynomials (`checksum hd`) and witness checks (`checksum witness`).
use std::io::{self, Write};

use checksum::hd::{self, Limits};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
checksum - CRC-32, CRC-32C, Adler-32 and CRC-64 checksums, and CRC Hamming distances

usage:
  checksum [all]       crc32=.. crc32c=.. adler32=.. crc64xz=.. of standard input
  checksum ALGO        one checksum of standard input, in hex. ALGO is one of
                       crc32, crc32c, adler32, crc64xz, crc64nvme, crc64redis,
                       crc64goiso
  checksum hd [-n BITS] [--width W] [--need H] [--budget N] [--json] POLY...
                       Hamming-distance profile of each CRC polynomial for data
                       words of 1..BITS bits (default 512): for HD = 3, 4, ...
                       the longest data word that still has that HD, with the
                       undetected error pattern that ends it (Koopman's list)
  checksum witness [--json] FILE...
                       check witness files: every exps= line must be a multiple
                       of the poly= generator with the stated weight and degree

POLY is the generator in normal (MSB-first) hex without its top term, e.g.
0x04c11db7 for CRC-32; its width is 4 bits per hex digit written (0x0000001b
is width 32, 0x000000000000001b width 64) unless --width gives it. Names work
too: crc32, crc32c, crc64xz (ECMA-182, also Go ECMA), crc64nvme, crc64redis
(Jones), crc64goiso (ISO 3309).

options:
  -n, --max-len BITS  longest data word examined by hd (default 512)
  --width W           CRC width for hex polynomials (1..64)
  --need H            hd: the input is ok only if HD >= H for every data word
                      of 1..BITS bits; otherwise exit 1
  --budget N          hd: most lookups per weight (default 400000000); a
                      weight the budget cannot settle is printed as >= LEN
  --json              one JSON object per input (JSON Lines, see CLI.md)
  -h, --help          print this help
  -V, --version       print the version

exit status: 0 success, 1 an input is not a polynomial, a witness does not
check, or --need fails, 2 usage or I/O error
";

const NAMES: &[(&str, u64, u32)] = &[
    ("crc32", 0x04C1_1DB7, 32),
    ("crc32c", 0x1EDC_6F41, 32),
    ("crc64xz", checksum::CRC64_XZ_POLY, 64),
    ("crc64nvme", checksum::CRC64_NVME_POLY, 64),
    ("crc64redis", checksum::CRC64_REDIS_POLY, 64),
    ("crc64goiso", checksum::CRC64_GO_ISO_POLY, 64),
];

/// A polynomial operand: a name, or hex with an optional explicit width.
fn parse_poly(s: &str, width: Option<u32>) -> Result<(u64, u32), String> {
    if let Some(&(_, p, w)) = NAMES.iter().find(|(n, _, _)| *n == s) {
        return Ok((p, width.unwrap_or(w)));
    }
    let h = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).ok_or_else(|| format!("'{s}' is not a hex polynomial (0x...) or a known name"))?;
    if h.is_empty() || h.len() > 16 || !h.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("'{s}' is not a hex polynomial of at most 64 bits"));
    }
    let p = u64::from_str_radix(h, 16).map_err(|e| e.to_string())?;
    let w = width.unwrap_or(4 * h.len() as u32);
    if !(1..=64).contains(&w) {
        return Err(format!("width {w} is not 1..64"));
    }
    if w < 64 && p >> w != 0 {
        return Err(format!("'{s}' does not fit in width {w}"));
    }
    if p & 1 == 0 {
        return Err(format!("'{s}' has no +1 term, so it is not a CRC generator"));
    }
    Ok((p, w))
}

fn exps_str(e: &[u64]) -> String {
    e.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")
}

fn hex_poly(p: u64, w: u32) -> String {
    format!("0x{:0width$x}", p, width = w.div_ceil(4) as usize)
}

struct HdOpts {
    max_len: u64,
    width: Option<u32>,
    need: Option<usize>,
    budget: u64,
    json: bool,
}

fn parse_num(flag: &str, v: Option<String>) -> u64 {
    let v = v.unwrap_or_else(|| cli::usage_error(format_args!("option '{flag}' needs a value")));
    v.replace('_', "").parse().unwrap_or_else(|_| cli::usage_error(format_args!("option '{flag}' needs a number, not '{v}'")))
}

fn cmd_hd(args: Vec<String>) -> i32 {
    let mut o = HdOpts { max_len: 512, width: None, need: None, budget: 400_000_000, json: false };
    let mut ops = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => {
                ops.extend(it.by_ref());
            }
            "-n" | "--max-len" => o.max_len = parse_num(&a, it.next()),
            "--width" => {
                let w = parse_num(&a, it.next());
                if !(1..=64).contains(&w) {
                    cli::usage_error("--width must be 1..64");
                }
                o.width = Some(w as u32);
            }
            "--need" => o.need = Some(parse_num(&a, it.next()) as usize),
            "--budget" => o.budget = parse_num(&a, it.next()).max(1),
            "--json" => o.json = true,
            _ => {
                if a.starts_with('-') && a.len() > 1 {
                    cli::usage_error(format_args!("unknown option '{a}'"));
                }
                ops.push(a);
            }
        }
    }
    if o.max_len == 0 || o.max_len > 1 << 40 {
        cli::usage_error("--max-len must be 1..2^40");
    }
    let ops = cli::operands_or_lines(ops, USAGE);
    let limits = Limits { max_table: (o.budget / 20).max(1000), max_lookups: o.budget };
    let mut all_ok = true;
    let mut out = io::stdout().lock();
    for input in &ops {
        let (poly, width) = match parse_poly(input.trim(), o.width) {
            Ok(x) => x,
            Err(e) => {
                all_ok = false;
                if o.json {
                    let line = cli::json_line(input, false, &[], &format!("{{\"error\":{}}}", cli::json_str(&e)));
                    let _ = writeln!(out, "{line}");
                } else {
                    eprintln!("{}: {e}", cli::NAME);
                }
                continue;
            }
        };
        let p = hd::profile(poly, width, o.max_len, limits);
        // --need H: HD >= H must hold for every data word up to max_len, i.e.
        // the entry for HD = H must be exact and >= max_len, or open.
        let mut findings = Vec::new();
        let mut ok = true;
        if let Some(h) = o.need {
            if h >= 3 {
                let e = p.entries.iter().find(|e| e.hd == h);
                let holds = match e {
                    Some(e) => e.max_len.map_or(e.at_least >= o.max_len, |k| k >= o.max_len),
                    // the list ended (an exact entry of 0 bits) or a budget-open
                    // entry came before HD = h: not established
                    None => false,
                };
                if !holds {
                    ok = false;
                    let msg = match e.and_then(|e| e.max_len) {
                        Some(k) => format!("HD >= {h} only up to {k} data bits, not {}", o.max_len),
                        None => format!("HD >= {h} not settled within the budget for {} data bits", o.max_len),
                    };
                    findings.push(cli::finding_json("checksum/hd-below-need", "high", &msg));
                    if !o.json {
                        eprintln!("{}: {input}: {msg}", cli::NAME);
                    }
                }
            }
        }
        all_ok &= ok;
        let list: Vec<String> = p
            .entries
            .iter()
            .map(|e| match e.max_len {
                Some(k) => k.to_string(),
                None => format!(">={}", e.at_least),
            })
            .collect();
        if o.json {
            let entries: Vec<String> = p
                .entries
                .iter()
                .map(|e| {
                    let w = e.witness.as_ref().map_or("null".to_string(), |w| format!("[{}]", exps_str(w)));
                    let k = e.max_len.map_or("null".to_string(), |k| k.to_string());
                    format!("{{\"hd\":{},\"max_len\":{k},\"at_least\":{},\"witness\":{w}}}", e.hd, e.at_least)
                })
                .collect();
            let report = format!(
                "{{\"poly\":{},\"width\":{},\"max_len\":{},\"koopman\":{},\"entries\":[{}]}}",
                cli::json_str(&hex_poly(poly, width)),
                width,
                o.max_len,
                cli::json_str(&format!("{{{}}}", list.join(","))),
                entries.join(",")
            );
            let _ = writeln!(out, "{}", cli::json_line(input, ok, &findings, &report));
        } else {
            let _ = writeln!(out, "{input} = {} (width {width}), data words of 1..{} bits", hex_poly(poly, width), o.max_len);
            for e in &p.entries {
                match (&e.max_len, &e.witness) {
                    (Some(k), Some(w)) => {
                        let _ = writeln!(out, "  HD>={:<3} up to {k} bits; {} flipped bits at {} go undetected from {} bits", e.hd, w.len(), exps_str(w), k + 1);
                    }
                    _ => {
                        let _ = writeln!(out, "  HD>={:<3} at least up to {} bits{}", e.hd, e.at_least, if e.at_least < o.max_len { " (search stopped here: --budget, or the end of the research table)" } else { "" });
                    }
                }
            }
            let _ = writeln!(out, "  koopman {{{}}}", list.join(","));
        }
    }
    if all_ok { cli::EXIT_OK } else { cli::EXIT_FAIL }
}

/// Parses a witness file: a header `poly=.. width=.. weight=.. degree=..` and
/// one or more `exps=e1,e2,...` lines; `#` starts a comment.
fn check_witness(text: &str) -> Result<(String, u32, usize, u64, usize), String> {
    let (mut poly, mut width, mut weight, mut degree) = (None, None, None, None);
    let mut n = 0usize;
    for (ln, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(list) = line.strip_prefix("exps=") {
            let p: u64 = poly.ok_or("exps= before the poly= header")?;
            let w: u32 = width.ok_or("exps= before width=")?;
            let ex: Vec<u64> = list.split(',').map(|x| x.trim().parse::<u64>().map_err(|_| format!("line {}: bad exponent '{x}'", ln + 1))).collect::<Result<_, _>>()?;
            let mut sorted = ex.clone();
            sorted.sort_unstable();
            sorted.dedup();
            if sorted.len() != ex.len() {
                return Err(format!("line {}: repeated exponent", ln + 1));
            }
            let r = checksum::poly_mod_exps(p, w, &ex);
            if r != 0 {
                return Err(format!("line {}: not a multiple (remainder {:#x})", ln + 1, r));
            }
            if let Some(wt) = weight {
                if ex.len() != wt {
                    return Err(format!("line {}: {} terms, header says weight {wt}", ln + 1, ex.len()));
                }
            }
            let lo = sorted[0];
            let hi = *sorted.last().unwrap();
            if let Some(d) = degree {
                if hi - lo != d {
                    return Err(format!("line {}: degree {} (span), header says {d}", ln + 1, hi - lo));
                }
            }
            n += 1;
            continue;
        }
        for kv in line.split_whitespace() {
            let (k, v) = kv.split_once('=').ok_or_else(|| format!("line {}: expected key=value, got '{kv}'", ln + 1))?;
            match k {
                "poly" => {
                    let (p, w) = parse_poly(v, width)?;
                    poly = Some(p);
                    if width.is_none() {
                        width = Some(w);
                    }
                }
                "width" => width = Some(v.parse().map_err(|_| format!("bad width '{v}'"))?),
                "weight" => weight = Some(v.parse().map_err(|_| format!("bad weight '{v}'"))?),
                "degree" => degree = Some(v.parse().map_err(|_| format!("bad degree '{v}'"))?),
                _ => {}
            }
        }
    }
    let p = poly.ok_or("no poly= line")?;
    let w = width.ok_or("no width")?;
    if n == 0 {
        return Err("no exps= line".into());
    }
    Ok((hex_poly(p, w), w, weight.unwrap_or(0), degree.unwrap_or(0), n))
}

fn cmd_witness(args: Vec<String>) -> i32 {
    let mut json = false;
    let mut files = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => files.extend(it.by_ref()),
            "--json" => json = true,
            _ => {
                if a.starts_with('-') && a.len() > 1 {
                    cli::usage_error(format_args!("unknown option '{a}'"));
                }
                files.push(a);
            }
        }
    }
    if files.is_empty() {
        cli::usage_error("witness needs at least one FILE");
    }
    let mut all_ok = true;
    let mut out = io::stdout().lock();
    for f in &files {
        let text = if f == "-" {
            String::from_utf8(cli::read_stdin(USAGE)).map_err(|_| "not UTF-8".to_string())
        } else {
            std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| String::from_utf8(b).map_err(|_| "not UTF-8".to_string()))
        };
        let r = text.and_then(|t| check_witness(&t));
        match r {
            Ok((p, w, wt, d, n)) => {
                if json {
                    let rep = format!("{{\"poly\":{},\"width\":{w},\"weight\":{wt},\"degree\":{d},\"witnesses\":{n}}}", cli::json_str(&p));
                    let _ = writeln!(out, "{}", cli::json_line(f, true, &[], &rep));
                } else {
                    let _ = writeln!(out, "{f}: ok, {n} multiple(s) of {p} (width {w}), weight {wt}, degree {d}");
                }
            }
            Err(e) => {
                all_ok = false;
                if json {
                    let fi = cli::finding_json("checksum/bad-witness", "high", &e);
                    let rep = format!("{{\"error\":{}}}", cli::json_str(&e));
                    let _ = writeln!(out, "{}", cli::json_line(f, false, &[fi], &rep));
                } else {
                    eprintln!("{}: {f}: {e}", cli::NAME);
                }
            }
        }
    }
    if all_ok { cli::EXIT_OK } else { cli::EXIT_FAIL }
}

fn main() {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("hd") => std::process::exit(cmd_hd(args[1..].to_vec())),
        Some("witness") => std::process::exit(cmd_witness(args[1..].to_vec())),
        _ => {}
    }
    let args = cli::operands(args);
    let which = match args.as_slice() {
        [] => "all".to_string(),
        [w] if matches!(w.as_str(), "all" | "crc32" | "crc32c" | "adler32" | "crc64xz" | "crc64nvme" | "crc64redis" | "crc64goiso") => w.clone(),
        [w] => cli::usage_error(format_args!("unknown checksum '{w}'")),
        _ => cli::usage_error("too many arguments"),
    };
    let data = cli::read_stdin(USAGE);
    let line = match which.as_str() {
        "crc32" => format!("{:08x}", checksum::crc32(&data)),
        "crc32c" => format!("{:08x}", checksum::crc32c(&data)),
        "adler32" => format!("{:08x}", checksum::adler32(&data)),
        "crc64xz" => format!("{:016x}", checksum::crc64_xz(&data)),
        "crc64nvme" => format!("{:016x}", checksum::crc64_nvme(&data)),
        "crc64redis" => format!("{:016x}", checksum::crc64_redis(&data)),
        "crc64goiso" => format!("{:016x}", checksum::crc64_go_iso(&data)),
        _ => format!(
            "crc32={:08x} crc32c={:08x} adler32={:08x} crc64xz={:016x}",
            checksum::crc32(&data),
            checksum::crc32c(&data),
            checksum::adler32(&data),
            checksum::crc64_xz(&data),
        ),
    };
    let _ = writeln!(io::stdout().lock(), "{line}");
}
