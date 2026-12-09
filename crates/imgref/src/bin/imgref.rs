//! `imgref` CLI: canonicalize an image reference, or report cross-tool hazards.
//!
//!   imgref norm 'nginx:1.25'     # distribution-canonical form, or error
//!   imgref detect 'nginx'        # hazards (exit 1 if any divergence)
//!
//! With no argument, reads one line from stdin.

use imgref::{hazards, normalize, Hazard};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
imgref - container image references: distribution-canonical form, and a
detector for references that distribution, containerd and go-containerregistry
resolve differently

usage:
  imgref norm [--json] [REFERENCE]      print the canonical form and its parts, or ERROR
  imgref detect [--json] [REFERENCE]    list the cross-tool hazards

Without REFERENCE, it is read from standard input (trailing newlines are
removed). ImpliedRegistry is advisory (the tools agree; severity low) and does
not change the exit status.

options:
  --json         print one JSON object: {\"input\", \"ok\", \"canonical\", \"domain\",
                 \"path\", \"tag\", \"digest\", \"implied_registry\" | \"error\"} for norm,
                 {\"input\", \"ok\", \"findings\"} for detect
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 the reference is valid / no divergence, 1 rejected / the tools
diverge, 2 usage or I/O error
";

fn note(h: Hazard) -> &'static str {
    match h {
        Hazard::ImpliedRegistry => "no registry written; defaults to Docker Hub",
        Hazard::DockerHubRegistry => "docker.io (distribution/containerd) vs index.docker.io (go-containerregistry)",
        Hazard::UppercaseRegistry => "dot-less uppercase host; go-containerregistry rejects it",
        Hazard::TagAndDigest => "tag + digest; containerd and go-containerregistry drop the tag",
        #[allow(unreachable_patterns)]
        _ => "tools disagree",
    }
}

fn opt(s: Option<&str>) -> String {
    s.map_or_else(|| "null".to_string(), cli::json_str)
}

fn main() {
    cli::std_flags(USAGE);
    let mut json = false;
    let mut ops = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => ops.extend(it.by_ref()),
            "--json" => json = true,
            _ => {
                cli::reject_option(&a);
                ops.push(a);
            }
        }
    }
    let cmd = match ops.first() {
        Some(c) if c == "norm" || c == "detect" => c.clone(),
        Some(c) => cli::usage_error(format_args!("unknown command '{c}'")),
        None => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("missing command (norm or detect)")
        }
    };
    let s = match &ops[1..] {
        [v] => v.clone(),
        [] => cli::read_stdin_text(USAGE).trim_end_matches(['\n', '\r']).to_string(),
        _ => cli::usage_error("too many arguments (one REFERENCE)"),
    };
    let input = cli::json_str(&s);
    let ok = if cmd == "norm" {
        match normalize(&s) {
            Ok(r) if json => {
                println!(
                    "{{\"input\":{input},\"ok\":true,\"canonical\":{},\"domain\":{},\"path\":{},\"tag\":{},\"digest\":{},\"implied_registry\":{}}}",
                    cli::json_str(&r.canonical()),
                    cli::json_str(&r.domain),
                    cli::json_str(&r.path),
                    opt(r.tag.as_deref()),
                    opt(r.digest.as_deref()),
                    r.implied_registry
                );
                true
            }
            Ok(r) => {
                println!("{}", r.canonical());
                println!(
                    "  domain={} path={} tag={:?} digest={:?} implied_registry={}",
                    r.domain, r.path, r.tag, r.digest, r.implied_registry
                );
                true
            }
            Err(e) if json => {
                println!("{{\"input\":{input},\"ok\":false,\"error\":{}}}", cli::json_str(&format!("{e:?}")));
                false
            }
            Err(e) => {
                println!("ERROR: {e:?}");
                false
            }
        }
    } else {
        let hz = hazards(&s);
        let diverges = hz.iter().any(|h| h.is_divergence());
        if json {
            let f: Vec<String> = hz
                .iter()
                .map(|h| {
                    let sev = if h.is_divergence() { "medium" } else { "low" };
                    cli::finding_json(&format!("imgref/{}", cli::kebab(&format!("{h:?}"))), sev, note(*h))
                })
                .collect();
            println!("{{\"input\":{input},\"ok\":{},\"findings\":[{}]}}", !diverges, f.join(","));
        } else if hz.is_empty() {
            println!("ok: distribution, containerd and go-containerregistry agree");
        } else {
            for h in &hz {
                println!("HAZARD\t{h:?}\t{}", note(*h));
            }
        }
        !diverges
    };
    if !ok {
        std::process::exit(cli::EXIT_FAIL);
    }
}
