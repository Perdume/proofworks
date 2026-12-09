//! `verdiff` CLI: report how SemVer / PEP 440 / Go read a version string;
//! `verdiff pep440 ...` checks PEP 440 specifiers and ordering.
use verdiff::{accepts, hazards, Ecosystem};

#[path = "../cli_pep440.rs"]
mod cli_pep440;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "pep440") {
        cli_pep440::main(&args[1..]);
    }
    if args.is_empty() {
        eprintln!("usage: verdiff <version>");
        eprintln!("       verdiff pep440 match|filter|range|compare ...   (verdiff pep440 --help)");
        std::process::exit(2);
    }
    let s = &args[0];
    println!(
        "semver={} pep440={} go={}",
        accepts(Ecosystem::Semver, s),
        accepts(Ecosystem::Pep440, s),
        accepts(Ecosystem::Go, s)
    );
    if let Some(p) = verdiff::pep440::parse(s) {
        let kind = match p.position() {
            std::cmp::Ordering::Less => "before",
            std::cmp::Ordering::Equal => "is",
            std::cmp::Ordering::Greater => "after",
        };
        println!("pep440: {p} ({kind} its release)");
    }
    let hz = hazards(s);
    if hz.is_empty() {
        println!("portable: all three agree");
    } else {
        for h in hz {
            println!("HAZARD\t{h:?}");
        }
        std::process::exit(1);
    }
}
