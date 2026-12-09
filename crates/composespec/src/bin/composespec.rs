//! composespec: `docker compose config` without Docker.

use std::collections::BTreeMap;
use std::process::exit;

use composespec::{Error, ErrorKind, Options, StdFs, VarSource, Warning, WarningKind};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
composespec - the effective Compose configuration, byte for byte what
`docker compose config` prints (docker compose v5.8.1, compose-go v2.17.0),
computed without Docker: interpolation, .env and env_file precedence,
multi-file merge with !reset / !override, extends, profiles, defaults

usage:
  composespec config [-f FILE]... [--env-file FILE]... [--profile NAME]...
                     [-p NAME] [--project-directory DIR] [--json]

options (the same as docker compose's, before or after `config`):
  -f, --file FILE              compose file, repeatable (default: COMPOSE_FILE,
                               then compose.yaml and friends from the current
                               directory upwards)
      --env-file FILE          env file, repeatable (default: .env in the
                               project directory)
      --profile NAME           enable a profile, repeatable (default:
                               COMPOSE_PROFILES)
  -p, --project-name NAME      project name
      --project-directory DIR  project directory (default: the directory of
                               the first compose file)
      --json                   one JSON line instead of YAML: input (the -f
                               files), ok, findings (the warnings), and name,
                               files, yaml, variables (every interpolated
                               variable with its value, source and path), or
                               error
  -h, --help                   this help
  -V, --version                the version

Files are read from the file system and variables from the environment, as
docker compose reads them. The YAML goes to standard output; each warning
docker compose would log goes to standard error as `composespec: warning: ...`.

exit status:
  0  the configuration resolved (warnings do not change that)
  1  docker compose rejects it (its message is on standard error), or it
     needs something composespec does not implement (include, jobs, a
     compose file on standard input)
  2  usage error
";

fn value_of(args: &[String], i: &mut usize, name: &str, inline: Option<&str>) -> String {
    if let Some(v) = inline {
        return v.to_string();
    }
    *i += 1;
    match args.get(*i) {
        Some(v) => v.clone(),
        None => cli::usage_error(format_args!("option '{name}' needs a value")),
    }
}

fn main() {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let mut o = Options::default();
    let mut json = false;
    let mut command: Option<String> = None;
    let mut i = 0;
    let mut only_operands = false;
    while i < args.len() {
        let a = args[i].as_str();
        if only_operands || !a.starts_with('-') || a == "-" {
            if command.is_some() {
                cli::usage_error(format_args!("unexpected argument '{a}'"));
            }
            command = Some(a.to_string());
            i += 1;
            continue;
        }
        if a == "--" {
            only_operands = true;
            i += 1;
            continue;
        }
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v)),
            _ => (a, None),
        };
        // `-fFILE` / `-pNAME`
        let (name, inline) = match (name.as_bytes(), inline) {
            ([b'-', f @ (b'f' | b'p'), _, ..], None) => (if *f == b'f' { "-f" } else { "-p" }, Some(&a[2..])),
            _ => (name, inline),
        };
        match name {
            "-f" | "--file" => {
                let v = value_of(&args, &mut i, name, inline);
                o.config_files.push(v);
            }
            "--env-file" => {
                let v = value_of(&args, &mut i, name, inline);
                o.env_files.push(v);
            }
            "--profile" => {
                let v = value_of(&args, &mut i, name, inline);
                o.profiles.push(v);
            }
            "-p" | "--project-name" => o.project_name = value_of(&args, &mut i, name, inline),
            "--project-directory" => o.project_dir = value_of(&args, &mut i, name, inline),
            "--json" if inline.is_none() => json = true,
            _ => cli::usage_error(format_args!("unknown option '{a}'")),
        }
        i += 1;
    }
    match command.as_deref() {
        Some("config") => {}
        Some(c) => cli::usage_error(format_args!("unknown command '{c}'")),
        None => cli::usage_error("missing command (config)"),
    }
    let cwd = match std::env::current_dir() {
        Ok(d) => d.to_string_lossy().into_owned(),
        Err(e) => cli::fatal(format_args!("current directory: {e}")),
    };
    o.cwd = cwd;
    o.env = std::env::vars_os()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned()))
        .collect::<BTreeMap<_, _>>();
    let r = composespec::config(&o, &StdFs);
    if json {
        print_json(&o, &r);
    } else {
        print_text(&r);
    }
    exit(if r.is_ok() { cli::EXIT_OK } else { cli::EXIT_FAIL });
}

fn print_text(r: &Result<composespec::Project, Error>) {
    let warnings = match r {
        Ok(p) => &p.warnings,
        Err(e) => &e.warnings,
    };
    for w in warnings {
        eprintln!("{}: warning: {}", cli::NAME, w.message);
    }
    match r {
        Ok(p) => print!("{}", p.yaml),
        Err(e) => eprintln!("{}: {}", cli::NAME, e.message),
    }
}

fn rule(w: &Warning) -> &'static str {
    match w.kind {
        WarningKind::UnsetVariable => "composespec/unset-variable",
        WarningKind::ObsoleteVersion => "composespec/obsolete-version",
        WarningKind::Yaml11Boolean => "composespec/yaml11-boolean",
        WarningKind::SwarmOnly => "composespec/swarm-only",
        WarningKind::Other => "composespec/warning",
    }
}

fn findings(ws: &[Warning]) -> Vec<String> {
    ws.iter()
        .map(|w| match &w.variable {
            Some(v) => cli::finding_with(rule(w), "medium", &w.message, &format!("\"variable\":{}", cli::json_str(v))),
            None => cli::finding_json(rule(w), "medium", &w.message),
        })
        .collect()
}

fn print_json(o: &Options, r: &Result<composespec::Project, Error>) {
    let line = match r {
        Ok(p) => {
            let files: Vec<String> = p.files.iter().map(|f| cli::json_str(f)).collect();
            let vars: Vec<String> = p
                .variables
                .iter()
                .map(|v| {
                    let (source, file) = match &v.source {
                        VarSource::Shell => ("shell", None),
                        VarSource::DotEnv(f) => ("env-file", Some(f)),
                        VarSource::Compose => ("compose", None),
                        VarSource::Unset => ("unset", None),
                    };
                    let value = v.value.as_deref().map_or_else(|| String::from("null"), cli::json_str);
                    let file = file.map_or_else(String::new, |f| format!(",\"file\":{}", cli::json_str(f)));
                    format!(
                        "{{\"name\":{},\"value\":{value},\"source\":\"{source}\"{file},\"path\":{}}}",
                        cli::json_str(&v.name),
                        cli::json_str(&v.path)
                    )
                })
                .collect();
            let report = format!(
                "{{\"name\":{},\"files\":[{}],\"yaml\":{},\"variables\":[{}]}}",
                cli::json_str(&p.name),
                files.join(","),
                cli::json_str(&p.yaml),
                vars.join(",")
            );
            cli::json_line_all(&o.config_files, true, &findings(&p.warnings), &report)
        }
        Err(e) => {
            let kind = match &e.kind {
                ErrorKind::Config => String::from("\"kind\":\"config\""),
                ErrorKind::MissingRequired { variable, path } => format!(
                    "\"kind\":\"missing-required\",\"variable\":{},\"path\":{}",
                    cli::json_str(variable),
                    cli::json_str(path)
                ),
                ErrorKind::Unsupported => String::from("\"kind\":\"unsupported\""),
            };
            let report = format!("{{\"error\":{},{kind}}}", cli::json_str(&e.message));
            cli::json_line_all(&o.config_files, false, &findings(&e.warnings), &report)
        }
    };
    println!("{line}");
}
