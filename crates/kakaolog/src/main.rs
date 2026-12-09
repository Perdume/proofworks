//! `kakaolog` command line: read a KakaoTalk chat export into a table.
use std::io::{Read, Write};
use std::process::ExitCode;

use kakaolog::synth::{Options, Paste, synth};
use kakaolog::{Format, Reason};

const USAGE: &str = "usage:
  kakaolog [--tsv | --json | --summary] [--format ID] [FILE]
  kakaolog synth --format ID [--messages N] [--seed S] [--paste quote|block|same-minute] [--rate PERMILLE]
  kakaolog formats

Reads a KakaoTalk export (FILE or standard input) and prints one message per
line (--tsv, the default), the whole chat as JSON (--json), or counts
(--summary). The format is detected unless --format gives it. Messages that
may be text pasted inside the previous message carry doubt reasons
(order, date, day, trail, name): check those lines in the original.

`synth` writes a synthetic export (no real conversation) for tests and demos.
`formats` lists the format ids.

Exit status: 0 read, 1 usage or I/O error, 3 format not recognized.";

fn run() -> Result<ExitCode, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(ExitCode::SUCCESS);
        }
        Some("formats") => {
            for f in Format::ALL {
                println!("{}\t{}", f.id(), f.label_ko());
            }
            return Ok(ExitCode::SUCCESS);
        }
        Some("synth") => return synth_cmd(&args[1..]),
        _ => {}
    }
    let mut mode = "tsv";
    let mut format: Option<Format> = None;
    let mut file: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--tsv" => mode = "tsv",
            "--json" => mode = "json",
            "--summary" => mode = "summary",
            "--format" => {
                i += 1;
                let v = args.get(i).ok_or("--format needs a value")?;
                format = Some(
                    Format::from_id(v)
                        .ok_or_else(|| format!("unknown format {v} (see `kakaolog formats`)"))?,
                );
            }
            a if a.starts_with("--") => return Err(format!("unknown option {a}\n{USAGE}")),
            a => {
                if file.is_some() {
                    return Err(USAGE.to_string());
                }
                file = Some(a.to_string());
            }
        }
        i += 1;
    }
    let bytes = match file.as_deref() {
        None | Some("-") => {
            let mut b = Vec::new();
            std::io::stdin()
                .read_to_end(&mut b)
                .map_err(|e| format!("stdin: {e}"))?;
            b
        }
        Some(p) => std::fs::read(p).map_err(|e| format!("{p}: {e}"))?,
    };
    let chat = match format {
        None => kakaolog::parse(&bytes),
        Some(f) => kakaolog::parse_bytes_as(&bytes, f),
    };
    let out = match mode {
        "json" => {
            let mut s = chat.to_json();
            s.push('\n');
            s
        }
        "summary" => summary(&chat),
        _ => chat.to_tsv(),
    };
    std::io::stdout()
        .lock()
        .write_all(out.as_bytes())
        .map_err(|e| format!("stdout: {e}"))?;
    if chat.format == Format::Unknown {
        eprintln!("kakaolog: not a KakaoTalk export this reader knows (see `kakaolog formats`)");
        return Ok(ExitCode::from(3));
    }
    Ok(ExitCode::SUCCESS)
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

fn synth_cmd(args: &[String]) -> Result<ExitCode, String> {
    let mut o = Options::new(Format::PcKo, 200, 1);
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        i += 1;
        let v = args.get(i).ok_or_else(|| format!("{a} needs a value"))?;
        match a {
            "--format" => {
                o.format = Format::from_id(v).ok_or_else(|| format!("unknown format {v}"))?
            }
            "--messages" => o.messages = v.parse().map_err(|_| format!("bad --messages {v}"))?,
            "--seed" => o.seed = v.parse().map_err(|_| format!("bad --seed {v}"))?,
            "--paste" => {
                o.paste = Paste::from_id(v).ok_or_else(|| format!("bad --paste {v}"))?;
                if o.rate_permille == 0 {
                    o.rate_permille = 10;
                }
            }
            "--rate" => o.rate_permille = v.parse().map_err(|_| format!("bad --rate {v}"))?,
            _ => return Err(format!("unknown option {a}\n{USAGE}")),
        }
        i += 1;
    }
    if o.format == Format::Unknown {
        return Err("synth needs a known --format".into());
    }
    let (text, _) = synth(&o).render();
    std::io::stdout()
        .lock()
        .write_all(text.as_bytes())
        .map_err(|e| format!("stdout: {e}"))?;
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("kakaolog: {e}");
            ExitCode::from(1)
        }
    }
}
