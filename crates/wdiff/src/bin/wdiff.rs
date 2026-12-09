//! wdiff: compare two versions of a Korean document from the command line.
use std::io::Write;
use std::process::ExitCode;

#[rustfmt::skip]
#[path = "../cli_std.rs"]
mod cli;

use wdiff::{Class, Kind, Options, TokenKind, diff, json, tokens};

const USAGE: &str = "\
wdiff: compare two versions of a Korean document (UTF-8 text)

usage:
  wdiff OLD NEW          the changes, one per line: line, what changed, old → new
  wdiff tokens FILE      the tokens of FILE, one per line (to check the tokenizer)
  FILE may be - for standard input; -- ends the options.

options:
  --json                 one JSON line: input (OLD and NEW), ok (no change), findings (one per
                         class of change: amount, date, ...), then stats and hunks with byte
                         and UTF-16 offsets, classes, parts
  --summary              counts only
  --key-terms            only changes of amounts, dates, periods, ratios and clause numbers
  --exact                also report spacing changes (띄어쓰기, line breaks)
  --numbers              ignore how a number is written (1,000,000 = 1000000, 05 = 5)
  --ignore-line-breaks   a single line break is a space; paragraphs end at blank lines
                         (text copied out of a PDF)
  --no-moves             a moved paragraph is a deletion and an insertion
  --no-chars             no character detail in --json
  -h, --help             this help
  -V, --version          the version

exit status: 0 = no change, 1 = changes, 2 = usage error or unreadable file
";

struct Args {
    files: Vec<String>,
    tokens: bool,
    json: bool,
    summary: bool,
    key_terms: bool,
    opts: Options,
}

fn parse(argv: &[String]) -> Result<Args, String> {
    let mut a = Args {
        files: Vec::new(),
        tokens: false,
        json: false,
        summary: false,
        key_terms: false,
        opts: Options::default(),
    };
    let mut it = argv.iter().enumerate();
    while let Some((i, s)) = it.next() {
        match s.as_str() {
            "--" => {
                a.files.extend(it.by_ref().map(|(_, s)| s.clone()));
                break;
            }
            "tokens" if i == 0 => a.tokens = true,
            "--json" => a.json = true,
            "--summary" => a.summary = true,
            "--key-terms" => a.key_terms = true,
            "--exact" => a.opts.ignore_space = false,
            "--numbers" => a.opts.ignore_number_format = true,
            "--ignore-line-breaks" => a.opts.ignore_line_breaks = true,
            "--no-moves" => a.opts.moves = false,
            "--no-chars" => a.opts.chars = false,
            s if s.starts_with("--") => return Err(format!("unknown option '{s}'")),
            _ => a.files.push(s.clone()),
        }
    }
    let want = if a.tokens { 1 } else { 2 };
    if a.files.len() != want {
        if a.files.is_empty() {
            return Err(String::new());
        }
        return Err(format!("expected {want} file(s), got {}", a.files.len()));
    }
    Ok(a)
}

fn read(path: &str) -> Result<String, String> {
    let bytes = if path == "-" {
        cli::stdin_or_usage(USAGE);
        let mut v = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut v).map_err(|e| format!("{path}: {e}"))?;
        v
    } else {
        std::fs::read(path).map_err(|e| format!("{path}: {e}"))?
    };
    match String::from_utf8(bytes) {
        Ok(s) => Ok(s),
        Err(e) => {
            eprintln!("wdiff: {path} is not UTF-8; undecodable bytes are shown as U+FFFD (save it as UTF-8 first)");
            Ok(String::from_utf8_lossy(e.as_bytes()).into_owned())
        }
    }
}

/// Short one-line form of a piece of text for the terminal.
fn short(s: &str) -> String {
    let s = s.trim();
    let mut out = String::new();
    for (n, c) in s.chars().enumerate() {
        if n == 60 {
            out.push('…');
            break;
        }
        out.push(match c {
            '\n' => '⏎',
            '\r' | '\t' => ' ',
            c => c,
        });
    }
    out
}

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn run(args: Args) -> Result<bool, String> {
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    if args.tokens {
        let t = read(&args.files[0])?;
        for (r, k) in tokens(&t, args.opts.ignore_line_breaks) {
            let kind = match k {
                TokenKind::Word => "word",
                TokenKind::Number => "number",
                TokenKind::Open => "open",
                TokenKind::Close => "close",
                TokenKind::Symbol => "symbol",
                TokenKind::Para => "para",
            };
            let _ = writeln!(out, "{}\t{}\t{}\t{}", r.start, r.end, kind, t[r.clone()].escape_debug());
        }
        return Ok(false);
    }
    let a = read(&args.files[0])?;
    let b = read(&args.files[1])?;
    let mut d = diff(&a, &b, &args.opts);
    if args.key_terms {
        let keep: Vec<bool> = d.hunks.iter().map(|h| h.class.is_key_term()).collect();
        let mut index = vec![usize::MAX; d.hunks.len()];
        let mut n = 0;
        for (k, &x) in keep.iter().enumerate() {
            if x {
                index[k] = n;
                n += 1;
            }
        }
        let hunks = std::mem::take(&mut d.hunks);
        d.hunks = hunks
            .into_iter()
            .zip(keep)
            .filter(|(_, x)| *x)
            .map(|(mut h, _)| {
                h.pair = h.pair.map(|p| index[p]).filter(|&p| p != usize::MAX);
                h
            })
            .collect();
    }
    let changed = !d.is_empty();
    if args.json {
        let s = d.stats();
        let found: Vec<String> = Class::ALL
            .iter()
            .filter(|&&c| s.count(c) > 0)
            .map(|&c| {
                let n = s.count(c);
                let sev = if c.is_key_term() {
                    "high"
                } else if matches!(c, Class::Format | Class::Space) {
                    "low"
                } else {
                    "medium"
                };
                let msg = format!("{} 바뀐 곳 {n}곳", c.label_ko());
                cli::finding_with(&format!("wdiff/{}", c.name()), sev, &msg, &format!("\"count\":{n}"))
            })
            .collect();
        let _ = writeln!(out, "{}", cli::json_line_all(&args.files, !changed, &found, &json::diff_json(&a, &b, &d)));
        return Ok(changed);
    }
    let oa = json::Offsets::new(&a);
    let ob = json::Offsets::new(&b);
    let s = d.stats();
    if !args.summary {
        for h in &d.hunks {
            let label = format!("[{}]", h.class.label_ko());
            match h.kind {
                Kind::Replace => {
                    let _ = writeln!(
                        out,
                        "{:>6}줄 {} 바꿈: {} → {}",
                        oa.line(h.a_range.start),
                        label,
                        short(&a[h.a_range.clone()]),
                        short(&h.new)
                    );
                }
                Kind::Delete => {
                    let _ = writeln!(
                        out,
                        "{:>6}줄 {} 삭제: - {}",
                        oa.line(h.a_range.start),
                        label,
                        short(&a[h.a_range.clone()])
                    );
                }
                Kind::Insert => {
                    let _ = writeln!(out, "{:>6}줄 {} 추가: + {}", ob.line(h.b_range.start), label, short(&h.new));
                }
                Kind::Move if h.b_range.is_empty() => {
                    let to = h.pair.map(|p| &d.hunks[p]);
                    let text = &a[h.a_range.clone()];
                    let first = text.len() - text.trim_start().len();
                    let line_a = oa.line(h.a_range.start + first);
                    let line_b = to.map(|t| {
                        let tb = &b[t.b_range.clone()];
                        ob.line(t.b_range.start + tb.len() - tb.trim_start().len())
                    });
                    let edits: Vec<String> = h
                        .parts
                        .iter()
                        .map(|p| format!("{} → {}", short(&a[p.a_range.clone()]), short(&b[p.b_range.clone()])))
                        .collect();
                    let _ = writeln!(
                        out,
                        "{:>6}줄 {} 이동: 새 {}줄로, {}{}",
                        line_a,
                        label,
                        line_b.map_or("?".into(), |l| l.to_string()),
                        short(text),
                        if edits.is_empty() { String::new() } else { format!(" (고침: {})", edits.join(", ")) }
                    );
                }
                Kind::Move => {}
            }
        }
    }
    let classes: Vec<String> =
        Class::ALL.iter().filter(|&&c| s.count(c) > 0).map(|&c| format!("{} {}", c.label_ko(), s.count(c))).collect();
    let mut tail = String::new();
    if s.ignored_space > 0 {
        tail.push_str(&format!(" · 띄어쓰기만 바뀐 곳 {}곳 뺌(--exact로 보기)", s.ignored_space));
    }
    if s.ignored_format > 0 {
        tail.push_str(&format!(" · 숫자 표기만 바뀐 곳 {}곳 뺌", s.ignored_format));
    }
    let _ = writeln!(
        out,
        "바뀐 곳 {}곳{} · 다시 읽을 글자 {}자 (두 판 합계 {}자){}",
        s.changes,
        if classes.is_empty() { String::new() } else { format!(" ({})", classes.join(", ")) },
        thousands(s.a_changed_chars + s.b_changed_chars),
        thousands(s.a_chars + s.b_chars),
        tail
    );
    Ok(changed)
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let args = match parse(&argv) {
        Ok(a) => a,
        // No file named: the usage, as for a bare command on a terminal.
        Err(e) if e.is_empty() => {
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
        Err(e) => cli::usage_error(e),
    };
    match run(args) {
        Ok(false) => ExitCode::SUCCESS,
        Ok(true) => ExitCode::from(1),
        Err(e) => {
            eprintln!("wdiff: {e}");
            ExitCode::from(2)
        }
    }
}
