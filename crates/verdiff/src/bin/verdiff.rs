//! `verdiff` CLI: report how SemVer / PEP 440 / Go read a version string;
//! `verdiff pep440 ...` checks PEP 440 specifiers and ordering.
use verdiff::{accepts, hazards, Ecosystem, Hazard};

#[path = "../cli_std.rs"]
mod cli;

#[path = "../cli_pep440.rs"]
mod cli_pep440;

const USAGE: &str = "\
verdiff - how SemVer 2.0.0, PEP 440 and Go module semver read a version string

usage:
  verdiff [--json] [VERSION]
  verdiff pep440 match|filter|range|compare ...   (verdiff pep440 --help)

Prints which of the three accept VERSION, PEP 440's normalized form and
whether it sorts before, at or after its release, then 'portable' or one
HAZARD line per way they read it differently. Without VERSION, it is read from standard
input (trailing newlines are removed).

options:
  --json         print one JSON object: {\"input\", \"ok\", \"semver\", \"pep440\",
                 \"go\", \"pep440_normalized\", \"pep440_position\", \"findings\"}
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 portable (all three agree), 1 a hazard was found, 2 usage or I/O error
";

fn message(h: Hazard) -> &'static str {
    match h {
        Hazard::AcceptanceDiverges => "SemVer, PEP 440 and Go do not agree on whether this is a valid version",
        Hazard::Pep440PostNotPre => {
            "SemVer reads the numeric suffix as a pre-release (sorts before), PEP 440 as a post-release (sorts after)"
        }
        Hazard::Pep440BuildIsLocal => {
            "SemVer build metadata (ignored for precedence) is a PEP 440 local version (sorts after)"
        }
        #[allow(unreachable_patterns)]
        _ => "ecosystems disagree",
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "pep440") {
        cli_pep440::main(&args[1..]);
    }
    cli::std_flags(USAGE);
    let (flags, ops) = cli::flags_and_operands(&["--json"]);
    let json = !flags.is_empty();
    let s = match ops.as_slice() {
        [v] => v.clone(),
        [] => cli::read_stdin_text(USAGE).trim_end_matches(['\n', '\r']).to_string(),
        _ => cli::usage_error("too many arguments (one VERSION)"),
    };
    let (sv, pp, go) = (
        accepts(Ecosystem::Semver, &s),
        accepts(Ecosystem::Pep440, &s),
        accepts(Ecosystem::Go, &s),
    );
    let hz = hazards(&s);
    let pep = verdiff::pep440::parse(&s).map(|p| {
        let position = match p.position() {
            std::cmp::Ordering::Less => "before",
            std::cmp::Ordering::Equal => "is",
            std::cmp::Ordering::Greater => "after",
        };
        (p.to_string(), position)
    });
    if json {
        let f: Vec<String> = hz
            .iter()
            .map(|h| cli::finding_json(&format!("verdiff/{}", cli::kebab(&format!("{h:?}"))), "medium", message(*h)))
            .collect();
        let (norm, position) = match &pep {
            Some((n, p)) => (cli::json_str(n), cli::json_str(p)),
            None => ("null".to_string(), "null".to_string()),
        };
        println!(
            "{{\"input\":{},\"ok\":{},\"semver\":{sv},\"pep440\":{pp},\"go\":{go},\"pep440_normalized\":{norm},\"pep440_position\":{position},\"findings\":[{}]}}",
            cli::json_str(&s),
            hz.is_empty(),
            f.join(",")
        );
    } else {
        println!("semver={sv} pep440={pp} go={go}");
        if let Some((n, position)) = &pep {
            println!("pep440: {n} ({position} its release)");
        }
        if hz.is_empty() {
            println!("portable: all three agree");
        } else {
            for h in &hz {
                println!("HAZARD\t{h:?}");
            }
        }
    }
    if !hz.is_empty() {
        std::process::exit(cli::EXIT_FAIL);
    }
}
