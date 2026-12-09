//! `secretscan` command line: find, mask and restore secrets.
use std::io::Write;
use std::process::ExitCode;

use secretscan::{
    Kind, KindSet, Map, MaskOptions, Mode, Options, Verdict, mask_opts, partial, restore, scan,
};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
secretscan - find, mask and restore API keys, tokens, private keys and passwords

usage:
  secretscan scan    [--kinds LIST] [FILE]
  secretscan mask    [--kinds LIST] [--mode partial|full|token] [--mask-invalid] [--map OUT] [FILE]
  secretscan restore --map MAP [FILE]

Reads FILE, or standard input when FILE is missing or `-` (UTF-8). LIST is
comma-separated kind ids or `all`:
github,gitlab,npm,pypi,slack,slack_webhook,stripe,openai,anthropic,google,
aws_key_id,aws_secret,huggingface,sendgrid,age,api_key,jwt,private_key,
db_password,url_password,password,secret.

`scan` prints one finding per line, tab-separated: start, end (byte offsets),
kind, verdict (valid|invalid|unverifiable), code, a masked preview, and why.
It never prints a secret.

`mask` hides valid and unverifiable findings (and invalid ones with
--mask-invalid). `--mode token` needs --map: the token map is written there
(keep it private); `restore --map` puts the values back.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 nothing to hide (scan) or done (mask, restore), 1 scan found
secrets (valid or unverifiable), 2 usage or I/O error
";

fn run() -> Result<u8, String> {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        eprint!("{USAGE}");
        std::process::exit(cli::EXIT_USAGE);
    };
    if !matches!(cmd, "scan" | "mask" | "restore") {
        cli::reject_option(cmd);
        cli::usage_error(format_args!("unknown command '{cmd}'"));
    }
    let mut opts = Options::default();
    let mut mo = MaskOptions::default();
    let mut map_path: Option<String> = None;
    let mut file: Option<String> = None;
    let mut i = 1;
    let operand = |f: &str, file: &mut Option<String>| {
        if file.is_some() {
            cli::usage_error(format_args!("only one FILE, got '{f}' too"));
        }
        *file = Some(f.to_string());
    };
    while i < args.len() {
        let a = args[i].as_str();
        let val = |i: &mut usize| -> String {
            *i += 1;
            match args.get(*i) {
                Some(v) => v.clone(),
                None => cli::usage_error(format_args!("{a} needs a value")),
            }
        };
        match a {
            "--kinds" => {
                let v = val(&mut i);
                opts.kinds = if v == "all" {
                    KindSet::all()
                } else {
                    let mut s = KindSet::EMPTY;
                    for k in v.split(',') {
                        match Kind::from_id(k.trim()) {
                            Some(k) => s = s.with(k),
                            None => cli::usage_error(format_args!("unknown kind '{k}'")),
                        }
                    }
                    s
                };
            }
            "--mode" => {
                let v = val(&mut i);
                mo.mode = Mode::from_id(&v)
                    .unwrap_or_else(|| cli::usage_error(format_args!("unknown mode '{v}'")));
            }
            "--mask-invalid" => mo.mask_invalid = true,
            "--map" => map_path = Some(val(&mut i)),
            "--" => {
                for f in &args[i + 1..] {
                    operand(f, &mut file);
                }
                break;
            }
            _ if a.starts_with('-') && a != "-" => {
                cli::usage_error(format_args!("unknown option '{a}'"))
            }
            _ => operand(a, &mut file),
        }
        i += 1;
    }
    if cmd == "mask" && mo.mode == Mode::Token && map_path.is_none() {
        cli::usage_error(
            "--mode token needs --map OUT (the map undoes the masking; keep it private)",
        );
    }
    if cmd == "restore" && map_path.is_none() {
        cli::usage_error("restore needs --map MAP");
    }
    let input = match file.as_deref() {
        None | Some("-") => cli::read_stdin(USAGE),
        Some(f) => std::fs::read(f).map_err(|e| format!("{f}: {e}"))?,
    };
    let text = String::from_utf8_lossy(&input).into_owned();
    let mut out = std::io::stdout().lock();
    match cmd {
        "scan" => {
            let f = scan(&text, &opts);
            let mut found = false;
            for x in &f {
                found |= x.verdict != Verdict::Invalid;
                writeln!(
                    out,
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    x.span.start,
                    x.span.end,
                    x.kind.id(),
                    x.verdict.id(),
                    x.code,
                    partial(x.kind, &text[x.span.clone()]).replace(['\n', '\t'], " "),
                    x.why
                )
                .map_err(|e| e.to_string())?;
            }
            Ok(found as u8)
        }
        "mask" => {
            let base = match &map_path {
                Some(p) if std::path::Path::new(p).exists() => {
                    Map::from_text(&std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?)
                        .map_err(|e| format!("{p}: {e}"))?
                }
                _ => Map::default(),
            };
            let f = scan(&text, &opts);
            let m = mask_opts(&text, &f, &mo, &base);
            out.write_all(m.text.as_bytes())
                .map_err(|e| e.to_string())?;
            if let (Mode::Token, Some(p)) = (mo.mode, &map_path) {
                std::fs::write(p, m.map.to_text()).map_err(|e| format!("{p}: {e}"))?;
            }
            Ok(0)
        }
        "restore" => {
            let p = map_path.unwrap_or_default();
            let map =
                Map::from_text(&std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?)
                    .map_err(|e| format!("{p}: {e}"))?;
            let r = restore(&text, &map);
            out.write_all(r.text.as_bytes())
                .map_err(|e| e.to_string())?;
            if !r.unknown.is_empty() {
                eprintln!(
                    "secretscan: {} token(s) not in the map were left as they are",
                    r.unknown.len()
                );
            }
            Ok(0)
        }
        _ => unreachable!(),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(c) => ExitCode::from(c),
        Err(e) => {
            eprintln!("secretscan: {e}");
            ExitCode::from(2)
        }
    }
}
