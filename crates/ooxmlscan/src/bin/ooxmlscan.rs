//! ooxmlscan command line: scan an unpacked Office file (a directory of parts) and
//! optionally write a cleaned copy as a directory.
//!
//! Reading and writing the zip container is left to other tools (`unzip -d`,
//! `zip -r`, or the `sendcheck` product), so this binary stays dependency-free.

use ooxmlscan::clean::{self, Options};
use ooxmlscan::{Package, Place, json, scan};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
ooxmlscan - hidden content in an unpacked Office file (.xlsx, .docx, .pptx)

usage:
  ooxmlscan scan <dir> [--json] [--texts]     what is where (exit 1 if hidden places hold content)
  ooxmlscan clean <dir> <out-dir> [--only a,b] [--keep a,b]
                                              write a copy without hidden content
  ooxmlscan mask <dir> <out-dir> <find> <replace>
                                              rewrite every text item containing <find>
  ooxmlscan places                            every place the scanner knows
  <dir> is an unpacked .xlsx/.docx/.pptx (e.g. `unzip file.xlsx -d dir`).
  clean actions: remove-comments clear-properties drop-pivot-records remove-hidden-sheets
    clear-hidden-cells strip-image-metadata remove-thumbnail remove-printer-settings
    remove-external-cache remove-revisions remove-custom-xml remove-unused-strings
    remove-orphan-parts remove-hidden-names

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 ok, 1 scan: hidden places hold content, 2 usage or I/O error
";

fn load(dir: &Path) -> Result<Package, String> {
    let mut pkg = Package::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))? {
            let p = e.map_err(|e| e.to_string())?.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dir).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
                pkg.insert(&rel, std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?);
            }
        }
    }
    if pkg.is_empty() {
        return Err(format!("{}: no files", dir.display()));
    }
    Ok(pkg)
}

fn save(pkg: &Package, out: &Path) -> Result<(), String> {
    for (name, data) in pkg.iter() {
        let p: PathBuf = out.join(name);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, data).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    let pos: Vec<&String> = {
        let mut v = Vec::new();
        let mut skip = false;
        for a in &args {
            if skip {
                skip = false;
                continue;
            }
            if a == "--only" || a == "--keep" {
                skip = true;
                continue;
            }
            if !a.starts_with("--") {
                v.push(a);
            }
        }
        v
    };
    let r = match pos.first().map(|s| s.as_str()) {
        Some("scan") if pos.len() == 2 => (|| {
            let pkg = load(Path::new(pos[1]))?;
            let r = scan(&pkg);
            if flag("--json") {
                // One line (CLI.md): the shared fields, then the report, whose
                // own list of places is renamed "places" to make room.
                let found: Vec<String> = r
                    .findings
                    .iter()
                    .map(|f| {
                        let severity = if f.place.is_hidden() { "high" } else { "low" };
                        let base = cli::finding_json(&format!("ooxmlscan/{}", f.place.id()), severity, &f.summary);
                        format!(
                            "{},\"part\":{},\"count\":{}}}",
                            &base[..base.len() - 1],
                            cli::json_str(&f.part),
                            f.count
                        )
                    })
                    .collect();
                let report = json::report(&r, flag("--texts")).replacen("],\"findings\":[", "],\"places\":[", 1);
                println!("{}", cli::json_line(pos[1], r.hidden_findings().next().is_none(), &found, &report));
            } else {
                println!("{} ({} parts, {} text items)", r.kind.id(), pkg.len(), r.texts.len());
                for f in &r.findings {
                    println!("  [{}] {}", f.place.id(), f.summary);
                }
                for n in &r.notes {
                    println!("  note: {n}");
                }
                if flag("--texts") {
                    for t in &r.texts {
                        println!("  {:<20} {:<24} {}", t.place.id(), r.location(t), t.text.replace('\n', " "));
                    }
                }
            }
            Ok(r.hidden_findings().next().is_none())
        })(),
        Some("clean") if pos.len() == 3 => (|| {
            let pkg = load(Path::new(pos[1]))?;
            let r = scan(&pkg);
            let mut opts = if value("--only").is_some() { Options::none() } else { Options::all() };
            for (list, on) in [(value("--only"), true), (value("--keep"), false)] {
                for id in list.iter().flat_map(|l| l.split(',')) {
                    if !opts.set(id.trim(), on) {
                        return Err(format!("unknown action {id}"));
                    }
                }
            }
            let out = clean::clean(&pkg, &r, &opts);
            save(&out.package, Path::new(pos[2]))?;
            for d in &out.done {
                println!("done: {d}");
            }
            for w in &out.warnings {
                println!("warning: {w}");
            }
            let again = scan(&out.package);
            let left: Vec<_> = again.findings.iter().filter(|f| opts.covers(f.action)).collect();
            for f in &left {
                println!("left: [{}] {}", f.place.id(), f.summary);
            }
            Ok(left.is_empty())
        })(),
        Some("mask") if pos.len() == 5 => (|| {
            let pkg = load(Path::new(pos[1]))?;
            let r = scan(&pkg);
            let changes: Vec<(usize, String)> = r
                .texts
                .iter()
                .enumerate()
                .filter(|(_, t)| t.text.contains(pos[3].as_str()))
                .map(|(i, t)| (i, t.text.replace(pos[3].as_str(), pos[4])))
                .collect();
            let (out, skipped) = clean::mask(&pkg, &r, &changes);
            save(&out.package, Path::new(pos[2]))?;
            for d in &out.done {
                println!("done: {d}");
            }
            for w in &out.warnings {
                println!("warning: {w}");
            }
            for s in &skipped {
                println!("skipped: {} ({})", r.location(&r.texts[s.text]), s.reason);
            }
            Ok(skipped.is_empty())
        })(),
        Some("places") => {
            for p in ooxmlscan::report::ALL_PLACES {
                println!(
                    "{:<20} {:<10} {}  {}",
                    p.id(),
                    p.group().id(),
                    p.label_ko(),
                    if *p == Place::VisibleCells { "" } else { p.explain_ko() }
                );
            }
            Ok(true)
        }
        _ => Err(USAGE.trim_end().to_string()),
    };
    match r {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("ooxmlscan: {e}");
            ExitCode::from(2)
        }
    }
}
