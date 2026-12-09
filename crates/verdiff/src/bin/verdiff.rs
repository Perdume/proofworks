//! `verdiff` CLI: report how SemVer / PEP 440 / Go read a version string.
use verdiff::{accepts, hazards, Ecosystem};
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: verdiff <version>");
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
