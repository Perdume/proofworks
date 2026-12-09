//! drawproof: draws anyone can re-run, from the command line.
use std::io::{Read, Write};
use std::process::ExitCode;

#[path = "../cli_std.rs"]
mod cli;

use drawproof::{
    Announcement, BeaconFormat, Draw, Kind, Plan, Roster, Tier, commitment, hex, json, parse_hex32, sha256, verify,
    verify_published,
};

const USAGE: &str = "\
drawproof: draws anyone can re-run (format and algorithm: SPEC.md)

usage:
  drawproof secret                 print a new random secret (32 hex digits) to keep until the draw
  drawproof roster FILE            the cleaned roster: count, SHA-256, repeated names;
                                   --print writes the clean lines (their sha256sum is the hash)
  drawproof announce --title T --roster FILE (--secret S | --commitment HEX) KIND
                     [--note N]... [--beacon-format numbers|text --beacon DESCRIPTION]
                                   print the announcement to publish before the draw;
                                   its SHA-256 (the fingerprint) goes to standard error
     KIND: --order | --pick K | --groups G | --tier \"SIZE LABEL\"... | --assign SLOTS-FILE
  drawproof draw ANNOUNCEMENT --roster FILE [--slots FILE] --secret S [--beacon-value V]
                                   run the draw and print the record to publish
  drawproof verify RECORD [--published HEX]
                                   re-run a record; with --published also check that its
                                   announcement is the one announced (16+ hex digits)
  drawproof sha256 [FILE]          SHA-256 of a file

  FILE may be - for standard input. --json writes one JSON line (CLI.md): input, ok,
  findings (verify: failed checks and notes; roster: repeated names), then the report.
exit status: 0 = done (verify: every check passed), 1 = verify found a problem, 2 = trouble
";

fn read(path: &str) -> Result<String, String> {
    let mut b = Vec::new();
    if path == "-" {
        std::io::stdin().read_to_end(&mut b).map_err(|e| format!("standard input: {e}"))?;
    } else {
        b = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    }
    String::from_utf8(b).map_err(|e| format!("{path}: not UTF-8 at byte {}", e.utf8_error().valid_up_to()))
}

fn random_secret() -> Result<String, String> {
    let mut f = std::fs::File::open("/dev/urandom").map_err(|e| format!("/dev/urandom: {e}"))?;
    let mut b = [0u8; 16];
    f.read_exact(&mut b).map_err(|e| format!("/dev/urandom: {e}"))?;
    Ok(hex(&b))
}

struct Opts {
    pos: Vec<String>,
    vals: Vec<(String, String)>,
    flags: Vec<String>,
}

impl Opts {
    fn get(&self, k: &str) -> Option<&str> {
        self.vals.iter().rev().find(|(kk, _)| kk == k).map(|(_, v)| v.as_str())
    }
    fn all(&self, k: &str) -> Vec<&str> {
        self.vals.iter().filter(|(kk, _)| kk == k).map(|(_, v)| v.as_str()).collect()
    }
    fn flag(&self, k: &str) -> bool {
        self.flags.iter().any(|f| f == k)
    }
    fn need(&self, k: &str) -> Result<&str, String> {
        self.get(k).ok_or_else(|| format!("missing --{k}"))
    }
}

fn parse_args(args: &[String]) -> Result<Opts, String> {
    const WITH_VALUE: [&str; 15] = [
        "title",
        "roster",
        "secret",
        "commitment",
        "note",
        "pick",
        "groups",
        "tier",
        "assign",
        "beacon-format",
        "beacon",
        "slots",
        "beacon-value",
        "published",
        "out",
    ];
    let mut o = Opts { pos: Vec::new(), vals: Vec::new(), flags: Vec::new() };
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(k) = a.strip_prefix("--") {
            if WITH_VALUE.contains(&k) {
                let v = args.get(i + 1).ok_or_else(|| format!("--{k} needs a value"))?;
                o.vals.push((k.to_string(), v.clone()));
                i += 2;
                continue;
            }
            if !["json", "print", "order", "help"].contains(&k) {
                return Err(format!("unknown option --{k}"));
            }
            o.flags.push(k.to_string());
        } else {
            o.pos.push(a.clone());
        }
        i += 1;
    }
    Ok(o)
}

fn out(s: &str) {
    let mut w = std::io::stdout().lock();
    let _ = w.write_all(s.as_bytes());
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match real_main(&args) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("drawproof: {e}");
            ExitCode::from(2)
        }
    }
}

fn real_main(args: &[String]) -> Result<u8, String> {
    let Some(cmd) = args.first() else {
        eprint!("{USAGE}");
        return Ok(2);
    };
    let o = parse_args(&args[1..])?;
    let as_json = o.flag("json");
    match cmd.as_str() {
        "help" | "--help" | "-h" => {
            out(USAGE);
            Ok(0)
        }
        "secret" => {
            out(&format!("{}\n", random_secret()?));
            Ok(0)
        }
        "sha256" => {
            let path = o.pos.first().map_or("-", |s| s.as_str());
            let mut b = Vec::new();
            if path == "-" {
                std::io::stdin().read_to_end(&mut b).map_err(|e| e.to_string())?;
            } else {
                b = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
            }
            out(&format!("{}  {path}\n", hex(&sha256(&b))));
            Ok(0)
        }
        "roster" => {
            let path = o.pos.first().ok_or("roster: give a FILE")?;
            let r = Roster::parse(&read(path)?).map_err(|e| e.to_string())?;
            if o.flag("print") {
                out(&r.canonical());
            } else if as_json {
                let found: Vec<String> = r
                    .duplicates()
                    .iter()
                    .map(|g| {
                        let nums: Vec<String> = g.iter().map(|n| format!("#{n}")).collect();
                        let msg = format!("same name: {} ({})", nums.join(" = "), r.entries()[g[0] as usize - 1]);
                        cli::finding_json("drawproof/same-name", "medium", &msg)
                    })
                    .collect();
                out(&format!("{}\n", cli::json_line(path, true, &found, &json::roster(&r))));
            } else {
                out(&format!("{} entries\nsha256 {}\n", r.len(), hex(&r.sha256())));
                for g in r.duplicates() {
                    let nums: Vec<String> = g.iter().map(|n| format!("#{n}")).collect();
                    out(&format!("same name: {} ({})\n", nums.join(" = "), r.entries()[g[0] as usize - 1]));
                }
            }
            Ok(0)
        }
        "announce" => {
            let roster = Roster::parse(&read(o.need("roster")?)?).map_err(|e| e.to_string())?;
            let mut slots = None;
            let mut kinds = Vec::new();
            if o.flag("order") {
                kinds.push(Kind::Order);
            }
            if let Some(k) = o.get("pick") {
                kinds.push(Kind::Pick(k.parse().map_err(|_| format!("--pick {k}: not a number"))?));
            }
            if let Some(g) = o.get("groups") {
                kinds.push(Kind::Groups(g.parse().map_err(|_| format!("--groups {g}: not a number"))?));
            }
            let tiers = o.all("tier");
            if !tiers.is_empty() {
                let mut t = Vec::new();
                for v in tiers {
                    let (n, label) = v
                        .trim()
                        .split_once(' ')
                        .ok_or_else(|| format!("--tier {v:?}: write SIZE LABEL, as \"1 1등\""))?;
                    t.push(Tier {
                        size: n.parse().map_err(|_| format!("--tier {v:?}: the size is not a number"))?,
                        label: label.to_string(),
                    });
                }
                kinds.push(Kind::Tiers(t));
            }
            if let Some(p) = o.get("assign") {
                slots = Some(Roster::parse_as("slots", &read(p)?).map_err(|e| e.to_string())?);
                kinds.push(Kind::Assign);
            }
            if kinds.len() != 1 {
                return Err("announce: give exactly one of --order, --pick, --groups, --tier, --assign".into());
            }
            let commit = match (o.get("secret"), o.get("commitment")) {
                (Some(s), None) => commitment(s).map_err(|e| e.to_string())?,
                (None, Some(c)) => parse_hex32(&c.to_ascii_lowercase()).ok_or("--commitment: 64 hex digits")?,
                _ => return Err("announce: give --secret or --commitment".into()),
            };
            let beacon_format = match o.get("beacon-format") {
                None => {
                    if o.get("beacon").is_some() {
                        BeaconFormat::Numbers
                    } else {
                        BeaconFormat::None
                    }
                }
                Some(f) => BeaconFormat::from_name(f).ok_or("--beacon-format: none, numbers or text")?,
            };
            let plan = Plan {
                title: o.need("title")?.to_string(),
                notes: o.all("note").into_iter().map(String::from).collect(),
                kind: kinds.pop().unwrap(),
                beacon_format,
                beacon: o.get("beacon").unwrap_or("").to_string(),
            };
            let a = Announcement::new(&plan, &roster, slots.as_ref(), commit).map_err(|e| e.to_string())?;
            if as_json {
                out(&format!("{}\n", cli::json_line(o.need("roster")?, true, &[], &json::announcement(&a))));
            } else {
                out(&a.text());
                eprintln!("announcement sha256 {}", hex(&a.sha256()));
            }
            Ok(0)
        }
        "draw" => {
            let path = o.pos.first().ok_or("draw: give the ANNOUNCEMENT file")?;
            let (text, _) = drawproof::repair(&read(path)?);
            let a = Announcement::parse(&drawproof::nfc(&text)).map_err(|e| format!("{path}: {e}"))?;
            let roster = Roster::parse(&read(o.need("roster")?)?).map_err(|e| e.to_string())?;
            let slots = match o.get("slots") {
                Some(p) => Some(Roster::parse_as("slots", &read(p)?).map_err(|e| e.to_string())?),
                None => None,
            };
            let d = Draw::new(&a, &roster, slots.as_ref(), o.need("secret")?, o.get("beacon-value"))
                .map_err(|e| e.to_string())?;
            if as_json {
                out(&format!("{}\n", cli::json_line(path, true, &[], &json::draw(&d))));
            } else {
                out(&d.record());
            }
            Ok(0)
        }
        "verify" => {
            let path = o.pos.first().ok_or("verify: give the RECORD file")?;
            let text = read(path)?;
            let v = match o.get("published") {
                Some(p) => verify_published(&text, p),
                None => verify(&text),
            };
            if as_json {
                let mut found: Vec<String> = v
                    .checks
                    .iter()
                    .filter(|c| !c.ok)
                    .map(|c| cli::finding_json(&format!("drawproof/{}", c.id), "high", &c.detail))
                    .collect();
                found.extend(v.warnings.iter().map(|w| {
                    cli::finding_json(&format!("drawproof/{}", w.code), "low", &w.detail)
                }));
                // The verdict's own leading "ok" is the line's ok.
                let verdict = json::verdict(&v);
                let report = verdict
                    .strip_prefix(&format!("{{\"ok\":{},", v.ok))
                    .map_or(verdict.clone(), |rest| format!("{{{rest}"));
                out(&format!("{}\n", cli::json_line(path, v.ok, &found, &report)));
            } else {
                for c in &v.checks {
                    out(&format!("{} {}: {}\n", if c.ok { "ok  " } else { "FAIL" }, c.id, c.detail));
                }
                for w in &v.warnings {
                    out(&format!("note {}: {}\n", w.code, w.detail));
                }
                if let Some(d) = &v.draw {
                    out(&format!(
                        "announcement sha256 {} (compare with the one published before the draw)\n",
                        hex(&d.announcement.sha256())
                    ));
                }
                out(if v.ok { "VERIFIED\n" } else { "NOT VERIFIED\n" });
            }
            Ok(if v.ok { 0 } else { 1 })
        }
        _ => Err(format!("unknown command {cmd:?} (try drawproof help)")),
    }
}
