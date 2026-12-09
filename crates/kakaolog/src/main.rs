//! `kakaolog` command line: read a KakaoTalk chat export into a table.
use std::io::Write;
use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

use kakaolog::synth::{Options, Paste, synth};
use kakaolog::{Chat, Format, Reason};

const USAGE: &str = "usage:
  kakaolog [--tsv | --json | --summary] [--format ID] [FILE | -]
  kakaolog synth --format ID [--messages N] [--seed S] [--paste quote|block|same-minute] [--rate PERMILLE]
  kakaolog formats

Reads a KakaoTalk export (FILE, or standard input when FILE is - or absent)
and prints one message per line (--tsv, the default), one JSON line for the
file (--json: input, ok, findings, then the whole chat), or counts
(--summary). The format is detected unless --format gives it. Messages that
may be text pasted inside the previous message carry doubt reasons
(order, date, day, trail, name): check those lines in the original.

`synth` writes a synthetic export (no real conversation) for tests and demos.
`formats` lists the format ids.

Exit status: 0 read, 1 not a KakaoTalk export this reader knows (every line
is then listed as unparsed), 2 usage or I/O error.";

fn run() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("formats") => {
            if let Some(a) = cli::operands(args[1..].to_vec()).first() {
                cli::usage_error(format_args!("formats takes no arguments ('{a}')"));
            }
            for f in Format::ALL {
                println!("{}\t{}", f.id(), f.label_ko());
            }
            return ExitCode::SUCCESS;
        }
        Some("synth") => return synth_cmd(&args[1..]),
        _ => {}
    }
    let mut mode = "tsv";
    let mut format: Option<Format> = None;
    let mut files: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--tsv" => mode = "tsv",
            "--json" => mode = "json",
            "--summary" => mode = "summary",
            "--format" => {
                i += 1;
                let Some(v) = args.get(i) else {
                    cli::usage_error("--format needs a value (see 'kakaolog formats')")
                };
                format = Some(Format::from_id(v).unwrap_or_else(|| {
                    cli::usage_error(format_args!(
                        "unknown format '{v}' (see 'kakaolog formats')"
                    ))
                }));
            }
            "--" => {
                files.extend(args[i + 1..].iter().cloned());
                break;
            }
            "-" => files.push(a.to_string()),
            _ if a.starts_with('-') => cli::usage_error(format_args!("unknown option '{a}'")),
            _ => files.push(a.to_string()),
        }
        i += 1;
    }
    if files.len() > 1 {
        cli::usage_error("one FILE at a time");
    }
    let input = files.pop().unwrap_or_else(|| "-".to_string());
    let bytes = if input == "-" {
        cli::read_stdin(USAGE)
    } else {
        std::fs::read(&input).unwrap_or_else(|e| cli::fatal(format_args!("{input}: {e}")))
    };
    let chat = match format {
        None => kakaolog::parse(&bytes),
        Some(f) => kakaolog::parse_bytes_as(&bytes, f),
    };
    let known = chat.format != Format::Unknown;
    let out = match mode {
        "json" => {
            let mut s = cli::json_line(&input, known, &findings(&chat), &chat.to_json());
            s.push('\n');
            s
        }
        "summary" => summary(&chat),
        _ => chat.to_tsv(),
    };
    if let Err(e) = std::io::stdout().lock().write_all(out.as_bytes()) {
        cli::fatal(format_args!("standard output: {e}"));
    }
    if !known {
        eprintln!("kakaolog: not a KakaoTalk export this reader knows (see 'kakaolog formats')");
        return ExitCode::from(cli::EXIT_FAIL as u8);
    }
    ExitCode::SUCCESS
}

/// The `--json` findings: the file is not an export this reader knows
/// (high), a message that may be pasted text (low, with its reasons), a line
/// before the first message that reads as nothing (low).
fn findings(chat: &Chat) -> Vec<String> {
    let mut v = Vec::new();
    if chat.format == Format::Unknown {
        v.push(cli::finding_json(
            "kakaolog/unknown-format",
            "high",
            "not a KakaoTalk export this reader knows (see 'kakaolog formats')",
        ));
    }
    for m in &chat.messages {
        let Some(d) = m.doubt else { continue };
        let ids: Vec<&str> = d.iter().map(|r| r.id()).collect();
        let quoted: Vec<String> = ids.iter().map(|r| format!("\"{r}\"")).collect();
        v.push(cli::finding_with(
            "kakaolog/possibly-pasted",
            "low",
            &format!(
                "line {} may be chat text pasted inside the previous message ({})",
                m.line_no,
                ids.join(", ")
            ),
            &format!("\"line\":{},\"reasons\":[{}]", m.line_no, quoted.join(",")),
        ));
    }
    if chat.format != Format::Unknown {
        for &n in &chat.unparsed {
            v.push(cli::finding_with(
                "kakaolog/unparsed-line",
                "low",
                &format!("line {n} is not a message and comes before the first message"),
                &format!("\"line\":{n}"),
            ));
        }
    }
    v
}

fn summary(chat: &kakaolog::Chat) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "format\t{}\t{}\n",
        chat.format.id(),
        chat.format.label_ko()
    ));
    s.push_str(&format!("encoding\t{}\n", chat.encoding.id()));
    s.push_str(&format!("room\t{}\n", chat.room.as_deref().unwrap_or("")));
    s.push_str(&format!("lines\t{}\n", chat.lines));
    s.push_str(&format!("messages\t{}\n", chat.messages.len()));
    s.push_str(&format!("unparsed\t{}\n", chat.unparsed.len()));
    s.push_str(&format!("doubtful\t{}\n", chat.doubtful()));
    for r in Reason::ALL {
        let n = chat
            .messages
            .iter()
            .filter(|m| m.doubt.is_some_and(|d| d.contains(r)))
            .count();
        s.push_str(&format!("doubt.{}\t{}\t{}\n", r.id(), n, r.label_ko()));
    }
    let mut senders: Vec<(&str, usize)> = Vec::new();
    for m in &chat.messages {
        if m.sender.is_empty() {
            continue;
        }
        match senders.iter_mut().find(|(n, _)| *n == m.sender) {
            Some(e) => e.1 += 1,
            None => senders.push((&m.sender, 1)),
        }
    }
    senders.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    for (n, c) in senders {
        s.push_str(&format!("sender\t{c}\t{n}\n"));
    }
    s
}

fn synth_cmd(args: &[String]) -> ExitCode {
    let mut o = Options::new(Format::PcKo, 200, 1);
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if !matches!(
            a,
            "--format" | "--messages" | "--seed" | "--paste" | "--rate"
        ) {
            if a.starts_with('-') {
                cli::usage_error(format_args!("unknown option '{a}'"));
            }
            cli::usage_error(format_args!("synth takes no operands ('{a}')"));
        }
        i += 1;
        let Some(v) = args.get(i) else {
            cli::usage_error(format_args!("{a} needs a value"))
        };
        let bad = || -> ! { cli::usage_error(format_args!("bad {a} '{v}'")) };
        match a {
            "--format" => {
                o.format = Format::from_id(v)
                    .filter(|f| *f != Format::Unknown)
                    .unwrap_or_else(|| bad())
            }
            "--messages" => o.messages = v.parse().unwrap_or_else(|_| bad()),
            "--seed" => o.seed = v.parse().unwrap_or_else(|_| bad()),
            "--paste" => {
                o.paste = Paste::from_id(v).unwrap_or_else(|| bad());
                if o.rate_permille == 0 {
                    o.rate_permille = 10;
                }
            }
            _ => o.rate_permille = v.parse().unwrap_or_else(|_| bad()),
        }
        i += 1;
    }
    let (text, _) = synth(&o).render();
    if let Err(e) = std::io::stdout().lock().write_all(text.as_bytes()) {
        cli::fatal(format_args!("standard output: {e}"));
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    run()
}
