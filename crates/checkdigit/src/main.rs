//! checkdigit: compute and verify check digits, and count exactly which
//! typing errors a scheme misses.

#[path = "cli_std.rs"]
mod cli;

use checkdigit::profile::{check_code, ClassCount, ErrorClass, Layout, Profile};
use checkdigit::{Error, Lengths, Scheme, ALIASES, ALL};
use std::process::exit;

const USAGE: &str = "\
checkdigit - check digits and the typing errors they miss

usage:
  checkdigit check -s SCHEME [--json] [NUMBER...]
  checkdigit gen -s SCHEME [--json] [PAYLOAD...]
  checkdigit profile -s SCHEME -n LENGTH[..LENGTH] [-c CLASSES] [--json]
  checkdigit profile --iban CC:FORMAT [-c CLASSES] [--json]
  checkdigit code [-q Q] [-c CLASSES] [--json] FILE
  checkdigit list [--json]

commands:
  check    verify numbers (spaces and hyphens are ignored); exit 1 if any
           is not valid. NUMBERs come from the arguments, or one per line
           of standard input.
  gen      append (insert, for IBAN and VIN) the check character(s) to each
           PAYLOAD and print the full number.
  profile  count, over every valid number of the given length, how many
           typing errors of each class turn it into another valid number
           (missed) out of all such errors. Exact, by dynamic programming.
           Exit 1 if any requested class is not fully caught.
  code     check a code file (one codeword per line, symbols 0..Q-1 separated
           by spaces, as research/checkdigit/codes/): word count, single
           errors and the requested classes. Exit 1 unless every word count
           and class is clean.
  list     the schemes and their aliases.

schemes (-s): luhn verhoeff damm gs1 isbn10 isbn13 issn mod11-2 mod11-10
  mod27-26 mod37-2 mod37-36 mod97-10 mod661-26 mod1271-36 iban kr-brn kr-crn
  kr-rrn kr-frn iso6346 cas aba vin cd32 cd36 q10-l3, and aliases such as
  ean13 upc imei isbn orcid lei sscc brn (see `checkdigit list`).

classes (-c, comma-separated; default all): single, transposition (12->21),
  twin (11->22), jump-transposition (123->321), jump-twin (121->323),
  phonetic (50<->15).

options:
  -s, --scheme NAME    the scheme
  -n, --length N|A..B  full length(s), check characters included
  -c, --classes LIST   error classes to profile
      --iban CC:FORMAT IBAN of country CC with BBAN FORMAT in SWIFT notation
                       (digits n, letters a), e.g. DE:18n or GB:4a14n
  -q Q                 number of symbols in a code file (default: 1 + largest)
      --json           one JSON object per line (CLI.md)
  -h, --help           print this help
  -V, --version        print the version

exit status: 0 valid / all caught, 1 not valid / some missed, 2 usage or I/O error
";

struct Opts {
    scheme: Option<(Scheme, Option<usize>)>,
    lengths: Option<(usize, usize)>,
    classes: Vec<ErrorClass>,
    iban: Option<(String, String)>,
    q: Option<usize>,
    json: bool,
    ops: Vec<String>,
}

fn parse_lengths(v: &str) -> Option<(usize, usize)> {
    if let Some((a, b)) = v.split_once("..") {
        let (a, b) = (a.trim().parse().ok()?, b.trim().trim_start_matches('=').parse().ok()?);
        (a <= b).then_some((a, b))
    } else if let Some((a, b)) = v.split_once('-') {
        let (a, b) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
        (a <= b).then_some((a, b))
    } else {
        let n = v.trim().parse().ok()?;
        Some((n, n))
    }
}

fn parse(args: Vec<String>) -> Opts {
    let mut o = Opts {
        scheme: None,
        lengths: None,
        classes: ErrorClass::ALL.to_vec(),
        iban: None,
        q: None,
        json: false,
        ops: Vec::new(),
    };
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
            _ => (a.clone(), None),
        };
        let value = |it: &mut std::vec::IntoIter<String>| -> String {
            inline.clone().or_else(|| it.next()).unwrap_or_else(|| cli::usage_error(format_args!("option '{name}' needs a value")))
        };
        match name.as_str() {
            "--" => {
                o.ops.extend(it.by_ref());
            }
            "--json" => o.json = true,
            "-s" | "--scheme" => {
                let v = value(&mut it);
                o.scheme = Some(Scheme::from_name(&v).unwrap_or_else(|| {
                    cli::usage_error(format_args!("unknown scheme '{v}' (see 'checkdigit list')"))
                }));
            }
            "-n" | "--length" => {
                let v = value(&mut it);
                o.lengths = Some(parse_lengths(&v).unwrap_or_else(|| cli::usage_error(format_args!("bad length '{v}'"))));
            }
            "-c" | "--classes" => {
                let v = value(&mut it);
                o.classes = v
                    .split(',')
                    .filter(|x| !x.trim().is_empty())
                    .map(|x| ErrorClass::from_name(x).unwrap_or_else(|| cli::usage_error(format_args!("unknown error class '{x}'"))))
                    .collect();
                if o.classes.is_empty() {
                    cli::usage_error("no error class given");
                }
            }
            "--iban" => {
                let v = value(&mut it);
                let Some((cc, f)) = v.split_once(':') else {
                    cli::usage_error(format_args!("--iban wants CC:FORMAT, e.g. DE:18n (got '{v}')"))
                };
                o.iban = Some((cc.trim().to_ascii_uppercase(), f.trim().to_string()));
            }
            "-q" => {
                let v = value(&mut it);
                o.q = Some(v.parse().unwrap_or_else(|_| cli::usage_error(format_args!("bad -q '{v}'"))));
            }
            _ => {
                if a.len() > 1 && a.starts_with('-') && !a.starts_with("--") && a.chars().nth(1).is_some_and(|c| c.is_ascii_alphabetic()) {
                    cli::usage_error(format_args!("unknown option '{a}'"));
                }
                cli::reject_option(&a);
                o.ops.push(a);
            }
        }
    }
    o
}

fn need_scheme(o: &Opts) -> (Scheme, Option<usize>) {
    o.scheme.unwrap_or_else(|| cli::usage_error("missing -s SCHEME"))
}

fn lengths_text(l: Lengths) -> String {
    match l {
        Lengths::Fixed(n) => n.to_string(),
        Lengths::Range(a, b) => format!("{a}..{b}"),
    }
}

fn error_finding(e: &Error, scheme: Scheme) -> String {
    let (rule, sev) = match e {
        Error::Empty => ("checkdigit/empty", "high"),
        Error::Length { .. } => ("checkdigit/length", "high"),
        Error::Char { .. } => ("checkdigit/character", "high"),
        Error::Mismatch { .. } => ("checkdigit/mismatch", "high"),
        Error::Unsupported(_) => ("checkdigit/unsupported", "high"),
    };
    let mut msg = e.to_string();
    if let (Error::Mismatch { .. }, Some(note)) = (e, scheme.note()) {
        msg.push_str(&format!(" ({note})"));
    }
    let extra = match e {
        Error::Mismatch { expected, found } => {
            format!("\"expected\":{},\"found\":{}", cli::json_str(expected.as_str()), cli::json_str(found.as_str()))
        }
        Error::Char { pos, .. } => format!("\"position\":{}", pos + 1),
        _ => String::new(),
    };
    cli::finding_with(rule, sev, &msg, &extra)
}

fn fixed_len_ok(s: Scheme, fixed: Option<usize>, len: usize) -> Result<(), Error> {
    match fixed {
        Some(n) if n != len => Err(Error::Length { len, allowed: Lengths::Fixed(n) }),
        _ => {
            let _ = s;
            Ok(())
        }
    }
}

fn cmd_check(o: Opts) -> i32 {
    let (s, fixed) = need_scheme(&o);
    let inputs = cli::operands_or_lines(o.ops, USAGE);
    let mut all_ok = true;
    for input in inputs {
        let r = s.validate(&input).and_then(|n| fixed_len_ok(s, fixed, n.as_bytes().len()).map(|_| n));
        all_ok &= r.is_ok();
        if o.json {
            let (findings, report) = match &r {
                Ok(n) => {
                    let cp = s.check_positions(n.as_bytes().len());
                    let check = &n.as_str()[cp];
                    (Vec::new(), format!("{{\"scheme\":{},\"normalized\":{},\"check\":{}}}", cli::json_str(s.name()), cli::json_str(n.as_str()), cli::json_str(check)))
                }
                Err(e) => (vec![error_finding(e, s)], format!("{{\"scheme\":{}}}", cli::json_str(s.name()))),
            };
            println!("{}", cli::json_line(&input, r.is_ok(), &findings, &report));
        } else {
            match &r {
                Ok(n) => println!("{}\tvalid", n.as_str()),
                Err(e) => {
                    let mut msg = e.to_string();
                    if let (Error::Mismatch { .. }, Some(note)) = (e, s.note()) {
                        msg.push_str(&format!(" ({note})"));
                    }
                    println!("{input}\tinvalid: {msg}");
                }
            }
        }
    }
    i32::from(!all_ok)
}

fn cmd_gen(o: Opts) -> i32 {
    let (s, fixed) = need_scheme(&o);
    let inputs = cli::operands_or_lines(o.ops, USAGE);
    let mut all_ok = true;
    for input in inputs {
        let r = s.complete(&input).and_then(|n| fixed_len_ok(s, fixed, n.as_bytes().len()).map(|_| n));
        all_ok &= r.is_ok();
        if o.json {
            let (findings, report) = match &r {
                Ok(n) => {
                    let cp = s.check_positions(n.as_bytes().len());
                    (Vec::new(), format!("{{\"scheme\":{},\"full\":{},\"check\":{}}}", cli::json_str(s.name()), cli::json_str(n.as_str()), cli::json_str(&n.as_str()[cp])))
                }
                Err(e) => (vec![error_finding(e, s)], format!("{{\"scheme\":{}}}", cli::json_str(s.name()))),
            };
            println!("{}", cli::json_line(&input, r.is_ok(), &findings, &report));
        } else {
            match &r {
                Ok(n) => println!("{}", n.as_str()),
                Err(e) => {
                    eprintln!("checkdigit: {input}: {e}");
                }
            }
        }
    }
    i32::from(!all_ok)
}

fn group(v: u128) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn pct(c: &ClassCount) -> String {
    if c.total == 0 {
        return "-".into();
    }
    if c.undetected == 0 {
        return "0".into();
    }
    format!("{:.4}%", 100.0 * c.missed())
}

fn severity(c: ErrorClass) -> &'static str {
    match c {
        ErrorClass::Single => "high",
        ErrorClass::Transposition | ErrorClass::Twin => "medium",
        _ => "low",
    }
}

fn class_findings(classes: &[ClassCount]) -> Vec<String> {
    classes
        .iter()
        .filter(|c| c.undetected > 0)
        .map(|c| {
            cli::finding_with(
                &format!("checkdigit/misses-{}", c.class.name()),
                severity(c.class),
                &format!("misses {} of {} {} errors ({})", c.undetected, c.total, c.class.name(), pct(c)),
                &format!("\"class\":{}", cli::json_str(c.class.name())),
            )
        })
        .collect()
}

fn classes_json(classes: &[ClassCount]) -> String {
    let v: Vec<String> = classes
        .iter()
        .map(|c| {
            format!(
                "{{\"class\":{},\"total\":\"{}\",\"undetected\":\"{}\",\"missed\":{}}}",
                cli::json_str(c.class.name()),
                c.total,
                c.undetected,
                if c.total == 0 { 0.0 } else { c.missed() }
            )
        })
        .collect();
    format!("[{}]", v.join(","))
}

fn print_profile(label: &str, input: &str, p: &Profile, json: bool) -> bool {
    let ok = p.classes.iter().all(|c| c.undetected == 0);
    if json {
        let report = format!(
            "{{\"scheme\":{},\"length\":{},\"words\":\"{}\",\"classes\":{}}}",
            cli::json_str(label),
            p.n,
            p.words,
            classes_json(&p.classes)
        );
        println!("{}", cli::json_line(input, ok, &class_findings(&p.classes), &report));
    } else {
        println!("{label}, length {} ({} valid strings)", p.n, group(p.words));
        println!("  {:<20} {:>40} {:>12}", "class", "missed / total", "missed");
        for c in &p.classes {
            println!("  {:<20} {:>40} {:>12}", c.class.name(), format!("{} / {}", group(c.undetected), group(c.total)), pct(c));
        }
    }
    ok
}

fn cmd_profile(o: Opts) -> i32 {
    if !o.ops.is_empty() {
        cli::usage_error(format_args!("unexpected argument '{}'", o.ops[0]));
    }
    if let Some((cc, fmt)) = &o.iban {
        let l = Layout::iban(cc, fmt).unwrap_or_else(|e| cli::usage_error(e));
        let p = l.profile(&o.classes).unwrap_or_else(|e| cli::fatal(e));
        let label = format!("iban {cc}:{fmt}");
        return i32::from(!print_profile(&label, &label, &p, o.json));
    }
    let (s, fixed) = need_scheme(&o);
    let (a, b) = match (o.lengths, fixed, s.lengths()) {
        (Some(r), _, _) => r,
        (None, Some(n), _) => (n, n),
        (None, None, Lengths::Fixed(n)) => (n, n),
        _ => cli::usage_error(format_args!("{} needs -n LENGTH (allowed {})", s.name(), lengths_text(s.lengths()))),
    };
    let mut ok = true;
    let mut first = true;
    for n in a..=b {
        let l = Layout::new(s, n).unwrap_or_else(|e| cli::usage_error(format_args!("{}: {e}", s.name())));
        let p = l.profile(&o.classes).unwrap_or_else(|e| cli::fatal(format_args!("{} n={n}: {e}", s.name())));
        if !o.json && !first {
            println!();
        }
        first = false;
        ok &= print_profile(s.name(), s.name(), &p, o.json);
    }
    i32::from(!ok)
}

fn cmd_code(o: Opts) -> i32 {
    let [path] = o.ops.as_slice() else {
        cli::usage_error("code wants one FILE");
    };
    let text = if path == "-" {
        cli::read_stdin_text(USAGE)
    } else {
        std::fs::read_to_string(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")))
    };
    let mut words: Vec<Vec<u8>> = Vec::new();
    for (ln, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let w: Result<Vec<u8>, _> = line.split_whitespace().map(|x| x.parse::<u8>()).collect();
        match w {
            Ok(w) => words.push(w),
            Err(_) => cli::fatal(format_args!("{path}:{}: not a codeword of small integers", ln + 1)),
        }
    }
    let q = o.q.unwrap_or_else(|| words.iter().flatten().map(|&s| s as usize + 1).max().unwrap_or(0));
    let mut classes = o.classes.clone();
    if !classes.contains(&ErrorClass::Single) {
        classes.insert(0, ErrorClass::Single);
    }
    let r = check_code(q, &words, &classes).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")));
    let count_ok = r.words as u128 == r.expected;
    let ok = count_ok && r.classes.iter().all(|c| c.undetected == 0);
    if o.json {
        let mut f = class_findings(&r.classes);
        if !count_ok {
            f.insert(0, cli::finding_json("checkdigit/word-count", "high", &format!("{} codewords, a code with one check symbol has {}", r.words, r.expected)));
        }
        let report = format!(
            "{{\"q\":{},\"length\":{},\"words\":{},\"expected\":\"{}\",\"classes\":{}}}",
            r.q,
            r.len,
            r.words,
            r.expected,
            classes_json(&r.classes)
        );
        println!("{}", cli::json_line(path, ok, &f, &report));
    } else {
        println!("{path}: q={} length={} words={} (one check symbol needs {})", r.q, r.len, r.words, r.expected);
        for c in &r.classes {
            println!("  {:<20} {:>12} undetected of {}", c.class.name(), c.undetected, c.total);
        }
    }
    i32::from(!ok)
}

fn cmd_list(o: Opts) -> i32 {
    if !o.ops.is_empty() {
        cli::usage_error(format_args!("unexpected argument '{}'", o.ops[0]));
    }
    for &s in ALL {
        let aliases: Vec<&str> = ALIASES.iter().filter(|(_, t, _)| *t == s).map(|(a, _, _)| *a).collect();
        if o.json {
            let al: Vec<String> = aliases.iter().map(|a| cli::json_str(a)).collect();
            let note = s.note().map_or("null".to_string(), cli::json_str);
            println!(
                "{{\"scheme\":{},\"title\":{},\"lengths\":{},\"check_chars\":{},\"aliases\":[{}],\"note\":{}}}",
                cli::json_str(s.name()),
                cli::json_str(s.title()),
                cli::json_str(&lengths_text(s.lengths())),
                s.check_len(),
                al.join(","),
                note
            );
        } else {
            let al = if aliases.is_empty() { String::new() } else { format!("  [{}]", aliases.join(", ")) };
            println!("{:<12} {:<8} {}{al}", s.name(), lengths_text(s.lengths()), s.title());
        }
    }
    0
}

pub fn main() {
    cli::std_flags(USAGE);
    let mut args: Vec<String> = cli::args().skip(1).collect();
    if args.is_empty() {
        eprint!("{}", cli::usage_text(USAGE));
        exit(cli::EXIT_USAGE);
    }
    let cmd = args.remove(0);
    let o = parse(args);
    let code = match cmd.as_str() {
        "check" | "verify" | "validate" => cmd_check(o),
        "gen" | "generate" | "complete" => cmd_gen(o),
        "profile" => cmd_profile(o),
        "code" => cmd_code(o),
        "list" => cmd_list(o),
        _ => {
            cli::reject_option(&cmd);
            cli::usage_error(format_args!("unknown command '{cmd}'"))
        }
    };
    exit(code);
}
