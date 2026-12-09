//! `secretscan` command line: find, mask and restore secrets.
use std::io::{Read, Write};
use std::process::ExitCode;

use secretscan::{
    Kind, KindSet, Map, MaskOptions, Mode, Options, Verdict, mask_opts, partial, restore, scan,
};

const USAGE: &str = "usage:
  secretscan scan    [--kinds LIST] [FILE]
  secretscan mask    [--kinds LIST] [--mode partial|full|token] [--mask-invalid] [--map OUT] [FILE]
  secretscan restore --map MAP [FILE]

Reads FILE or standard input (UTF-8). LIST is comma-separated kind ids or `all`:
github,gitlab,npm,pypi,slack,slack_webhook,stripe,openai,anthropic,google,
aws_key_id,aws_secret,huggingface,sendgrid,age,api_key,jwt,private_key,
db_password,url_password,password,secret.

`scan` prints one finding per line, tab-separated: start, end (byte offsets),
kind, verdict (valid|invalid|unverifiable), code, a masked preview, and why.
It never prints a secret. Exit status: 0 nothing to hide, 1 secrets found
(valid or unverifiable), 2 error.

`mask` hides valid and unverifiable findings (and invalid ones with
--mask-invalid). `--mode token` needs --map: the token map is written there
(keep it private); `restore --map` puts the values back.";

fn run() -> Result<u8, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().ok_or(USAGE)?.as_str();
    if cmd == "-h" || cmd == "--help" {
        println!("{USAGE}");
        return Ok(0);
    }
    let mut opts = Options::default();
    let mut mo = MaskOptions::default();
    let mut map_path: Option<String> = None;
    let mut file: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        let mut val = || -> Result<String, String> {
            i += 1;
            args.get(i)
                .cloned()
                .ok_or_else(|| format!("{a} needs a value"))
        };
        match a {
            "--kinds" => {
                let v = val()?;
                opts.kinds = if v == "all" {
                    KindSet::all()
                } else {
                    let mut s = KindSet::EMPTY;
                    for k in v.split(',') {
                        s = s.with(
                            Kind::from_id(k.trim()).ok_or_else(|| format!("unknown kind {k}"))?,
                        );
                    }
                    s
                };
            }
            "--mode" => {
                let v = val()?;
                mo.mode = Mode::from_id(&v).ok_or_else(|| format!("unknown mode {v}"))?;
            }
            "--mask-invalid" => mo.mask_invalid = true,
            "--map" => map_path = Some(val()?),
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(0);
            }
            _ if a.starts_with('-') && a != "-" => {
                return Err(format!("unknown option {a}\n{USAGE}"));
            }
            _ => file = Some(a.to_string()),
        }
        i += 1;
    }
    let mut input = Vec::new();
    match file.as_deref() {
        None | Some("-") => {
            std::io::stdin()
                .read_to_end(&mut input)
                .map_err(|e| e.to_string())?;
        }
        Some(f) => input = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?,
    }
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
            if mo.mode == Mode::Token && map_path.is_none() {
                return Err(
                    "--mode token needs --map OUT (the map undoes the masking; keep it private)"
                        .into(),
                );
            }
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
            let p = map_path.ok_or("restore needs --map MAP")?;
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
        _ => Err(format!("unknown command {cmd}\n{USAGE}")),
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
