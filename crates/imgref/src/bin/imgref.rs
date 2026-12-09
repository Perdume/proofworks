//! `imgref` CLI: canonicalize an image reference, or report cross-tool hazards.
//!
//!   imgref norm 'nginx:1.25'     # distribution-canonical form, or error
//!   imgref detect 'nginx'        # hazards (exit 1 if any divergence)
//!
//! With no argument, reads one line from stdin.

use std::io::Read;

use imgref::{hazards, normalize, Hazard};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: imgref norm|detect <reference>");
        std::process::exit(2);
    }
    let cmd = args[0].as_str();
    let s = if args.len() > 1 {
        args[1].clone()
    } else {
        let mut b = String::new();
        std::io::stdin().read_to_string(&mut b).ok();
        b.trim_end_matches(['\n', '\r']).to_string()
    };
    match cmd {
        "norm" => match normalize(&s) {
            Ok(r) => {
                println!("{}", r.canonical());
                println!(
                    "  domain={} path={} tag={:?} digest={:?} implied_registry={}",
                    r.domain, r.path, r.tag, r.digest, r.implied_registry
                );
            }
            Err(e) => {
                println!("ERROR: {e:?}");
                std::process::exit(1);
            }
        },
        "detect" => {
            let hz = hazards(&s);
            if hz.is_empty() {
                println!("ok: distribution, containerd and go-containerregistry agree");
            } else {
                for h in &hz {
                    let note = match h {
                        Hazard::ImpliedRegistry => "no registry written; defaults to Docker Hub",
                        Hazard::DockerHubRegistry => "docker.io (distribution/containerd) vs index.docker.io (go-containerregistry)",
                        Hazard::UppercaseRegistry => "dot-less uppercase host; go-containerregistry rejects it",
                        Hazard::TagAndDigest => "tag + digest; containerd and go-containerregistry drop the tag",
                    };
                    println!("HAZARD\t{h:?}\t{note}");
                }
                if hz.iter().any(|h| h.is_divergence()) {
                    std::process::exit(1);
                }
            }
        }
        other => {
            eprintln!("unknown command: {other}");
            std::process::exit(2);
        }
    }
}
