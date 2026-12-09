//! unorm: Unicode normalization from the command line, and the questions
//! people actually have about it ("is this the same text?", "why does this
//! Korean file name look broken?"). Follows the repository's CLI rules
//! (CLI.md, src/cli_std.rs).
use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use unorm::{Equivalence, Form, IsNormalized};

#[path = "../cli_std.rs"]
mod cli;
use cli::json_str;

const USAGE: &str = "unorm: Unicode normalization (NFC, NFD, NFKC, NFKD) with Unicode 18.0.0 tables

usage:
  unorm nfc|nfd|nfkc|nfkd [-u] [--json] [TEXT...]
  unorm check [-f FORM] [--json] [TEXT...]
  unorm compare [--json] A B
  unorm explain [-f FORM] [--json] TEXT
  unorm names [-r] [-f FORM] [--fix] [--json] PATH...
  unorm conformance FILE
  unorm batch
  unorm bench [--quick] [--min-rate MB_PER_S]
  unorm stress [N]
  unorm --help | --version

nfc, nfd, nfkc, nfkd
        Print each TEXT in that form, one per line. With no TEXT, normalize
        standard input as a whole and write it to standard output.
        -u prints code points (U+D55C ...) instead of text.
check   Which of the four forms each TEXT (or each line of standard input)
        is already in.
compare Are A and B the same text? identical, canonical (same text, different
        code points: NFC of both is equal), compatibility (equal only after
        NFKC: look-alikes such as full-width letters or ligatures), or
        different.
explain Every code point of TEXT with its combining class and decompositions,
        then the runs FORM changes and why (decomposes, composes, reordered).
names   File and directory names under each PATH that are not in FORM
        (default NFC; macOS writes NFD, which shows up elsewhere as separated
        Hangul jamo), and names in one directory that become equal after
        FORM. -r recurses. --fix renames each name to FORM unless another
        entry already has that name; it never overwrites.
conformance
        Run a NormalizationTest.txt file (any version; the Part 1
        unlisted-code-point rule only when it is 18.0.0).
batch   For oracles: each line of standard input is hex code points
        (\"1112 1161\"); prints NFC;NFD;NFKC;NFKD of it the same way.
bench   Throughput in MB/s per form and input.
stress  N random strings (default 200000) through every function, checking
        the invariants UAX #15 implies.

FORM    nfc, nfd, nfkc or nfkd (default nfc).
--json  JSON Lines: one object per input with \"input\" and \"ok\" (CLI.md);
        nfc..nfkd, check, compare, explain, names.
--      Everything after it is TEXT, even if it starts with '-'.

Exit status:
  0  success: check, every TEXT is in FORM; compare, identical or canonical;
     explain, TEXT is already in FORM; names, nothing found (or all fixed);
     conformance and stress, no failure; bench, at or above --min-rate
  1  the answer is no: a TEXT not in FORM, A and B not the same text, a
     name not in FORM or a collision, a failed conformance line, bad hex in
     batch
  2  usage error, or a file or directory that cannot be read";

fn usage_error(msg: &str) -> ExitCode {
    cli::usage_error(msg)
}

fn cps(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let _ = write!(out, "U+{:04X}", c as u32);
    }
    out
}

fn cps_chars(s: &[char]) -> String {
    cps(&s.iter().collect::<String>())
}

/// Text for a terminal: control characters are shown as code points so the
/// line stays readable.
fn printable(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_control() {
            let _ = write!(out, "<U+{:04X}>", c as u32);
        } else {
            out.push(c);
        }
    }
    out
}

/// One `{"rule","severity","message"}` finding plus extra `"key":value` pairs.
fn finding(rule: &str, severity: &str, message: &str, extra: &str) -> String {
    let f = cli::finding_json(&format!("unorm/{rule}"), severity, message);
    format!("{}{extra}}}", &f[..f.len() - 1])
}

struct Opts {
    form: Form,
    json: bool,
    recursive: bool,
    fix: bool,
    codepoints: bool,
    quick: bool,
    min_rate: Option<f64>,
    args: Vec<String>,
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        form: Form::Nfc,
        json: false,
        recursive: false,
        fix: false,
        codepoints: false,
        quick: false,
        min_rate: None,
        args: Vec::new(),
    };
    let mut i = 0;
    let mut only_args = false;
    while i < args.len() {
        let a = &args[i];
        if only_args || !a.starts_with('-') || a == "-" {
            o.args.push(a.clone());
        } else {
            match a.as_str() {
                "--" => only_args = true,
                "-f" | "--form" => {
                    i += 1;
                    let v = args
                        .get(i)
                        .ok_or("-f needs a form (nfc, nfd, nfkc, nfkd)")?;
                    o.form = Form::from_name(v)
                        .ok_or_else(|| format!("unknown form '{v}' (nfc, nfd, nfkc, nfkd)"))?;
                }
                "--json" => o.json = true,
                "-r" | "--recursive" => o.recursive = true,
                "--fix" => o.fix = true,
                "-u" | "--codepoints" => o.codepoints = true,
                "--quick" => o.quick = true,
                "--min-rate" => {
                    i += 1;
                    let v = args.get(i).ok_or("--min-rate needs a number (MB/s)")?;
                    o.min_rate = Some(
                        v.parse()
                            .map_err(|_| format!("--min-rate: not a number: '{v}'"))?,
                    );
                }
                _ => return Err(format!("unknown option '{a}'")),
            }
        }
        i += 1;
    }
    Ok(o)
}

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        cli::stdin_or_usage(USAGE);
        return usage_error("missing command");
    };
    if cmd == "help" {
        println!("{}", cli::usage_text(USAGE));
        return ExitCode::SUCCESS;
    }
    let o = match parse_opts(&args[1..]) {
        Ok(o) => o,
        Err(e) => return usage_error(&e),
    };
    let r = match cmd.as_str() {
        "nfc" | "nfd" | "nfkc" | "nfkd" => {
            cmd_normalize(Form::from_name(cmd).unwrap_or(Form::Nfc), &o)
        }
        "check" => cmd_check(&o),
        "compare" => cmd_compare(&o),
        "explain" => cmd_explain(&o),
        "names" => cmd_names(&o),
        "conformance" => cmd_conformance(&o),
        "batch" => cmd_batch(&o),
        "bench" => cmd_bench(&o),
        "stress" => cmd_stress(&o),
        c if c.starts_with('-') => return usage_error(&format!("unknown option '{c}'")),
        _ => return usage_error(&format!("unknown command '{cmd}'")),
    };
    match r {
        Ok(code) => code,
        Err(Failure::Usage(e)) => usage_error(&e),
        Err(Failure::Io(e)) => cli::fatal(e),
        Err(Failure::Reject(e)) => {
            eprintln!("unorm: {e}");
            ExitCode::from(1)
        }
    }
}

enum Failure {
    /// Exit 2 with the --help hint.
    Usage(String),
    /// A file, directory or stream that cannot be read or written: exit 2.
    Io(String),
    /// Input the command rejects: exit 1.
    Reject(String),
}

type R = Result<ExitCode, Failure>;

fn exit(ok: bool) -> R {
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn io(e: std::io::Error) -> Failure {
    Failure::Io(format!("cannot write output: {e}"))
}

fn cmd_normalize(form: Form, o: &Opts) -> R {
    let out = std::io::stdout();
    let mut out = out.lock();
    if o.args.is_empty() && !o.json {
        let text = cli::read_stdin_text(USAGE);
        let n = unorm::normalize_cow(form, &text);
        if o.codepoints {
            writeln!(out, "{}", cps(&n)).map_err(io)?;
        } else {
            out.write_all(n.as_bytes()).map_err(io)?;
        }
        return exit(true);
    }
    for t in cli::operands_or_lines(o.args.clone(), USAGE) {
        let n = unorm::normalize_cow(form, &t);
        let line = if o.json {
            format!(
                "{{\"input\":{},\"ok\":true,\"form\":\"{form}\",\"changed\":{},\"normalized\":{},\"codepoints\":{}}}",
                json_str(&t),
                n != t.as_str(),
                json_str(&n),
                json_str(&cps(&n))
            )
        } else if o.codepoints {
            cps(&n)
        } else {
            n.into_owned()
        };
        writeln!(out, "{line}").map_err(io)?;
    }
    exit(true)
}

fn yes_no(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

fn cmd_check(o: &Opts) -> R {
    let mut all_ok = true;
    for t in cli::operands_or_lines(o.args.clone(), USAGE) {
        let in_form: Vec<bool> = Form::ALL
            .iter()
            .map(|&f| unorm::is_normalized(f, &t))
            .collect();
        let ok = in_form[Form::ALL.iter().position(|&f| f == o.form).unwrap_or(0)];
        all_ok &= ok;
        let normalized = unorm::normalize(o.form, &t);
        let stable = unorm::is_stable(&t);
        if o.json {
            let mut findings = Vec::new();
            if !ok {
                findings.push(finding(
                    &format!("not-{}", o.form.name().to_ascii_lowercase()),
                    "medium",
                    &format!("not in {}: {} -> {}", o.form, cps(&t), cps(&normalized)),
                    "",
                ));
            }
            if !stable {
                findings.push(finding(
                    "unassigned",
                    "low",
                    "has code points unassigned in Unicode 18.0.0: their normalization may change in a later version",
                    "",
                ));
            }
            println!(
                "{{\"input\":{},\"ok\":{ok},\"form\":\"{}\",\"codepoints\":{},\"nfc\":{},\"nfd\":{},\"nfkc\":{},\"nfkd\":{},\"normalized\":{},\"normalized_codepoints\":{},\"stable\":{stable},\"findings\":[{}]}}",
                json_str(&t),
                o.form,
                json_str(&cps(&t)),
                in_form[0],
                in_form[1],
                in_form[2],
                in_form[3],
                json_str(&normalized),
                json_str(&cps(&normalized)),
                findings.join(",")
            );
        } else {
            let status = if ok {
                "ok".to_string()
            } else {
                format!("not-{}", o.form)
            };
            let mut line = format!(
                "{status:<8} {}  NFC {:<3} NFD {:<3} NFKC {:<3} NFKD {}",
                printable(&t),
                yes_no(in_form[0]),
                yes_no(in_form[1]),
                yes_no(in_form[2]),
                yes_no(in_form[3])
            );
            if !ok {
                let _ = write!(line, "  ({} -> {}: {})", cps(&t), o.form, cps(&normalized));
            }
            if !stable {
                line.push_str("  [has code points unassigned in Unicode 18.0.0]");
            }
            println!("{line}");
        }
    }
    exit(all_ok)
}

fn cmd_compare(o: &Opts) -> R {
    let [a, b] = o.args.as_slice() else {
        return Err(Failure::Usage(
            "compare needs exactly two strings: A B".into(),
        ));
    };
    let e = unorm::equivalence(a, b);
    let ok = matches!(e, Equivalence::Identical | Equivalence::Canonical);
    let (na, nb) = (unorm::nfc(a), unorm::nfc(b));
    let (ka, kb) = (unorm::nfkc(a), unorm::nfkc(b));
    if o.json {
        let findings = match e {
            Equivalence::Compatibility => finding(
                "compatibility-only",
                "medium",
                "equal only after NFKC: different text that looks alike or means the same",
                "",
            ),
            Equivalence::Different => finding("different", "low", "not equal even after NFKC", ""),
            _ => String::new(),
        };
        println!(
            "{{\"input\":[{},{}],\"ok\":{ok},\"verdict\":\"{e}\",\"a_codepoints\":{},\"b_codepoints\":{},\"a_nfc\":{},\"b_nfc\":{},\"a_nfkc\":{},\"b_nfkc\":{},\"findings\":[{findings}]}}",
            json_str(a),
            json_str(b),
            json_str(&cps(a)),
            json_str(&cps(b)),
            json_str(&cps(&na)),
            json_str(&cps(&nb)),
            json_str(&cps(&ka)),
            json_str(&cps(&kb))
        );
    } else {
        let what = match e {
            Equivalence::Identical => "identical: the same code points",
            Equivalence::Canonical => {
                "canonical: the same text in different code points (NFC of both is equal)"
            }
            Equivalence::Compatibility => {
                "compatibility: different text that is equal only after NFKC (look-alike or formatting variant)"
            }
            Equivalence::Different => "different: not equal even after NFKC",
        };
        println!("{what}");
        println!("  A       {}", cps(a));
        println!("  B       {}", cps(b));
        match e {
            Equivalence::Identical => {}
            Equivalence::Canonical => println!("  NFC     {}", cps(&na)),
            Equivalence::Compatibility => {
                println!("  NFC A   {}", cps(&na));
                println!("  NFC B   {}", cps(&nb));
                println!("  NFKC    {}", cps(&ka));
            }
            Equivalence::Different => {
                println!("  NFKC A  {}", cps(&ka));
                println!("  NFKC B  {}", cps(&kb));
            }
        }
    }
    exit(ok)
}

fn qc_word(q: IsNormalized) -> &'static str {
    match q {
        IsNormalized::Yes => "Y",
        IsNormalized::No => "N",
        IsNormalized::Maybe => "M",
    }
}

fn char_line(c: char) -> (String, String) {
    let i = unorm::char_info(c);
    let mut text = format!("U+{:04X}  ccc {:<3}", c as u32, i.ccc);
    let mut json = format!(
        "{{\"cp\":\"U+{:04X}\",\"char\":{},\"ccc\":{}",
        c as u32,
        json_str(&c.to_string()),
        i.ccc
    );
    let tag = i.tag.map(|t| t.name()).unwrap_or("none");
    let _ = write!(text, " {tag:<10}");
    let _ = write!(
        json,
        ",\"decomposition_type\":{}",
        if i.tag.is_some() {
            json_str(tag)
        } else {
            "null".into()
        }
    );
    for (form, seq) in [
        (Form::Nfd, &i.nfd),
        (Form::Nfkd, &i.nfkd),
        (Form::Nfc, &i.nfc),
        (Form::Nfkc, &i.nfkc),
    ] {
        let s = cps_chars(seq);
        if seq.as_slice() != [c] {
            let _ = write!(text, " {form}: {s};");
        }
        let _ = write!(
            json,
            ",\"{}\":{}",
            form.name().to_ascii_lowercase(),
            json_str(&s)
        );
    }
    let q = i.quick_check.map(qc_word);
    let _ = write!(
        text,
        " QC NFC={} NFD={} NFKC={} NFKD={}",
        q[0], q[1], q[2], q[3]
    );
    let _ = write!(
        json,
        ",\"quick_check\":{{\"nfc\":\"{}\",\"nfd\":\"{}\",\"nfkc\":\"{}\",\"nfkd\":\"{}\"}},\"composition_excluded\":{},\"unassigned\":{}}}",
        q[0], q[1], q[2], q[3], i.composition_excluded, i.unassigned
    );
    if i.composition_excluded {
        text.push_str(" [composition excluded]");
    }
    if i.unassigned {
        text.push_str(" [unassigned in Unicode 18.0.0]");
    }
    (text, json)
}

fn cmd_explain(o: &Opts) -> R {
    let [t] = o.args.as_slice() else {
        return Err(Failure::Usage("explain needs exactly one TEXT".into()));
    };
    let changes = unorm::explain(o.form, t);
    if o.json {
        let chars: Vec<String> = t.chars().map(|c| char_line(c).1).collect();
        let findings: Vec<String> = changes
            .iter()
            .map(|c| {
                let before = cps(&t[c.start..c.end]);
                let after = cps(&c.normalized);
                finding(
                    c.reason.name(),
                    "low",
                    &format!("{}: {before} -> {after}", o.form),
                    &format!(
                        ",\"start\":{},\"end\":{},\"before\":{},\"after\":{}",
                        c.start,
                        c.end,
                        json_str(&before),
                        json_str(&after)
                    ),
                )
            })
            .collect();
        println!(
            "{{\"input\":{},\"ok\":{},\"form\":\"{}\",\"normalized\":{},\"chars\":[{}],\"findings\":[{}]}}",
            json_str(t),
            changes.is_empty(),
            o.form,
            json_str(&unorm::normalize(o.form, t)),
            chars.join(","),
            findings.join(",")
        );
    } else {
        for c in t.chars() {
            println!("{}", char_line(c).0);
        }
        if changes.is_empty() {
            println!("{}: already in {}", o.form, o.form);
        }
        for c in &changes {
            println!(
                "{}: bytes {}..{} {} -> {} ({})",
                o.form,
                c.start,
                c.end,
                cps(&t[c.start..c.end]),
                cps(&c.normalized),
                c.reason.name()
            );
        }
    }
    exit(changes.is_empty())
}

#[derive(Default)]
struct NameStats {
    names: usize,
    not_normalized: usize,
    collisions: usize,
    not_utf8: usize,
    renamed: usize,
    skipped: usize,
    errors: usize,
}

/// One reported name. Text: one line per finding; JSON: one object per name.
struct NameReport {
    path: PathBuf,
    ok: bool,
    lines: Vec<String>,
    findings: Vec<String>,
    renamed_to: Option<PathBuf>,
}

impl NameReport {
    fn new(path: &Path) -> NameReport {
        NameReport {
            path: path.to_path_buf(),
            ok: false,
            lines: Vec::new(),
            findings: Vec::new(),
            renamed_to: None,
        }
    }
    fn emit(&self, o: &Opts) {
        if o.json {
            let renamed = match &self.renamed_to {
                Some(p) => format!(",\"renamed_to\":{}", json_str(&p.to_string_lossy())),
                None => String::new(),
            };
            println!(
                "{{\"input\":{},\"ok\":{}{renamed},\"findings\":[{}]}}",
                json_str(&self.path.to_string_lossy()),
                self.ok,
                self.findings.join(",")
            );
        } else {
            for l in &self.lines {
                println!("{}: {l}", self.path.display());
            }
        }
    }
}

fn scan_dir(o: &Opts, dir: &Path, st: &mut NameStats) {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => {
            st.errors += 1;
            eprintln!("unorm: cannot read directory {}: {e}", dir.display());
            return;
        }
    };
    let mut entries: Vec<(PathBuf, Option<String>, bool)> = Vec::new();
    for ent in rd {
        let Ok(ent) = ent else {
            st.errors += 1;
            continue;
        };
        let is_dir = ent.file_type().map(|t| t.is_dir()).unwrap_or(false);
        let name = ent.file_name().to_str().map(str::to_string);
        entries.push((ent.path(), name, is_dir));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    // Names that differ but normalize to the same string: (name -> the other).
    let mut by_norm: Vec<(String, String)> = entries
        .iter()
        .filter_map(|(_, n, _)| n.as_ref().map(|n| (unorm::normalize(o.form, n), n.clone())))
        .collect();
    by_norm.sort();
    let mut collides: Vec<(String, String)> = Vec::new();
    for w in by_norm.windows(2) {
        if w[0].0 == w[1].0 {
            // Report the name that is not in the form, next to the one that is.
            let (a, b) = if w[0].1 == w[0].0 {
                (&w[1].1, &w[0].1)
            } else {
                (&w[0].1, &w[1].1)
            };
            collides.push((a.clone(), b.clone()));
            st.collisions += 1;
        }
    }
    for (path, name, is_dir) in &entries {
        st.names += 1;
        let mut r = NameReport::new(path);
        match name {
            None => {
                st.not_utf8 += 1;
                let m = "name is not valid UTF-8 (cannot be normalized)";
                r.lines.push(m.into());
                r.findings.push(finding("not-utf8", "medium", m, ""));
            }
            Some(n) => {
                for (_, other) in collides.iter().filter(|(a, _)| a == n) {
                    let m = format!(
                        "same name as '{other}' after {} ({} / {}); on macOS and in most archives and sync tools only one survives",
                        o.form,
                        cps(n),
                        cps(other)
                    );
                    r.findings.push(finding(
                        "collision",
                        "high",
                        &m,
                        &format!(",\"other\":{}", json_str(other)),
                    ));
                    r.lines.push(m);
                }
                if !unorm::is_normalized(o.form, n) {
                    st.not_normalized += 1;
                    let target = unorm::normalize(o.form, n);
                    let m = format!("not {} ({}) -> '{target}'", o.form, cps(n));
                    r.findings.push(finding(
                        &format!("not-{}", o.form.name().to_ascii_lowercase()),
                        "medium",
                        &m,
                        &format!(",\"normalized\":{}", json_str(&target)),
                    ));
                    r.lines.push(m);
                    if o.fix {
                        let dest = dir.join(&target);
                        let collision = collides.iter().any(|(a, b)| a == n || b == n);
                        if collision || dest.exists() {
                            st.skipped += 1;
                            r.lines
                                .push(format!("not renamed: '{target}' already exists here"));
                        } else {
                            match std::fs::rename(path, &dest) {
                                Ok(()) => {
                                    st.renamed += 1;
                                    r.lines.push(format!("renamed to '{target}'"));
                                    r.renamed_to = Some(dest);
                                    r.ok = true;
                                }
                                Err(e) => {
                                    st.errors += 1;
                                    eprintln!("unorm: cannot rename {}: {e}", path.display());
                                }
                            }
                        }
                    }
                }
            }
        }
        if !r.lines.is_empty() {
            r.emit(o);
        }
        if o.recursive && *is_dir {
            let p = r.renamed_to.clone().unwrap_or_else(|| path.clone());
            scan_dir(o, &p, st);
        }
    }
}

fn cmd_names(o: &Opts) -> R {
    if o.args.is_empty() {
        return Err(Failure::Usage("names needs at least one PATH".into()));
    }
    let mut st = NameStats::default();
    for p in &o.args {
        let path = Path::new(p);
        let meta = std::fs::symlink_metadata(path)
            .map_err(|e| Failure::Io(format!("cannot read {p}: {e}")))?;
        if meta.is_dir() {
            scan_dir(o, path, &mut st);
            continue;
        }
        st.names += 1;
        let mut r = NameReport::new(path);
        match path.file_name().and_then(|n| n.to_str()) {
            Some(n) if !unorm::is_normalized(o.form, n) => {
                st.not_normalized += 1;
                let m = format!(
                    "not {} ({}) -> '{}'",
                    o.form,
                    cps(n),
                    unorm::normalize(o.form, n)
                );
                r.findings.push(finding(
                    &format!("not-{}", o.form.name().to_ascii_lowercase()),
                    "medium",
                    &m,
                    "",
                ));
                r.lines.push(m);
            }
            None => {
                st.not_utf8 += 1;
                let m = "name is not valid UTF-8 (cannot be normalized)";
                r.findings.push(finding("not-utf8", "medium", m, ""));
                r.lines.push(m.into());
            }
            _ => {}
        }
        if !r.lines.is_empty() {
            r.emit(o);
        }
    }
    if !o.json {
        let mut line = format!(
            "names: {} checked, {} not {}, {} collisions",
            st.names, st.not_normalized, o.form, st.collisions
        );
        if st.not_utf8 > 0 {
            let _ = write!(line, ", {} not UTF-8", st.not_utf8);
        }
        if o.fix {
            let _ = write!(line, ", {} renamed, {} skipped", st.renamed, st.skipped);
        }
        if st.errors > 0 {
            let _ = write!(line, ", {} errors", st.errors);
        }
        println!("{line}");
    }
    let left = st.not_normalized + st.collisions + st.not_utf8 + st.errors - st.renamed;
    exit(left == 0)
}

fn cmd_conformance(o: &Opts) -> R {
    let [file] = o.args.as_slice() else {
        return Err(Failure::Usage("conformance needs one FILE".into()));
    };
    let text = std::fs::read_to_string(file)
        .map_err(|e| Failure::Io(format!("cannot read {file}: {e}")))?;
    let t = Instant::now();
    let r = unorm::conformance::run(&text);
    for f in &r.failures {
        println!("FAIL {f}");
    }
    let v = r
        .version
        .map(|(a, b, c)| format!("{a}.{b}.{c}"))
        .unwrap_or_else(|| "unknown version".into());
    println!(
        "conformance: NormalizationTest {v}: {} lines, {} checks, {} unlisted code points, {} failures ({:.2} s)",
        r.lines,
        r.checks,
        r.unlisted,
        r.failed,
        t.elapsed().as_secs_f64()
    );
    exit(r.passed())
}

fn cmd_batch(o: &Opts) -> R {
    if !o.args.is_empty() {
        return Err(Failure::Usage(
            "batch reads standard input and takes no arguments".into(),
        ));
    }
    let text = cli::read_stdin_text(USAGE);
    let out = std::io::stdout();
    let mut out = std::io::BufWriter::new(out.lock());
    let hex = |s: &str| {
        s.chars()
            .map(|c| format!("{:04X}", c as u32))
            .collect::<Vec<_>>()
            .join(" ")
    };
    for (n, line) in text.lines().enumerate() {
        let mut s = String::new();
        for h in line.split_whitespace() {
            let c = u32::from_str_radix(h, 16)
                .ok()
                .and_then(char::from_u32)
                .ok_or_else(|| {
                    Failure::Reject(format!("batch: line {}: not a code point: '{h}'", n + 1))
                })?;
            s.push(c);
        }
        let f: Vec<String> = Form::ALL
            .iter()
            .map(|&f| hex(&unorm::normalize(f, &s)))
            .collect();
        writeln!(out, "{}", f.join(";")).map_err(io)?;
    }
    exit(true)
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Characters worth combining: everything with a decomposition, a nonzero
/// combining class or a quick check value other than Yes, plus Hangul and
/// plain letters.
fn interesting() -> Vec<char> {
    let mut v: Vec<char> = Vec::new();
    for cp in 0..0x11_0000u32 {
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        let i = unorm::ccc(c);
        let mut buf = [0u8; 4];
        let s: &str = c.encode_utf8(&mut buf);
        if i != 0
            || Form::ALL
                .iter()
                .any(|&f| unorm::quick_check(f, s) != IsNormalized::Yes)
        {
            v.push(c);
        }
    }
    v.extend("aeiouAEIOU한글가각ᄀᄁ각ㄱ".chars());
    v
}

fn random_string(rng: &mut Rng, pool: &[char]) -> String {
    let len = 1 + rng.below(8);
    let mut s = String::new();
    for _ in 0..len {
        match rng.below(10) {
            0 => s.push(char::from_u32(0x1100 + rng.below(0x100) as u32).unwrap_or('a')),
            1 => s.push(char::from_u32(0xAC00 + rng.below(11172) as u32).unwrap_or('a')),
            2 => s.push((b'a' + rng.below(26) as u8) as char),
            3 => {
                let cp = rng.below(0x11_0000) as u32;
                s.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
            }
            _ => s.push(pool[rng.below(pool.len())]),
        }
    }
    s
}

fn cmd_stress(o: &Opts) -> R {
    let n: usize = match o.args.as_slice() {
        [] => 200_000,
        [x] => x
            .parse()
            .map_err(|_| Failure::Usage(format!("stress: not a number: '{x}'")))?,
        _ => return Err(Failure::Usage("stress takes at most one argument".into())),
    };
    let t = Instant::now();
    let pool = interesting();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut failed = 0usize;
    for i in 0..n {
        let s = random_string(&mut rng, &pool);
        for e in unorm::conformance::check_invariants(&s) {
            failed += 1;
            if failed <= 20 {
                println!("FAIL #{i}: {e}");
            }
        }
    }
    println!(
        "stress: {n} random strings from {} interesting code points, {failed} failures ({:.2} s)",
        pool.len(),
        t.elapsed().as_secs_f64()
    );
    Ok(if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn bench_corpus() -> Vec<(&'static str, String)> {
    let mut ascii = String::new();
    let mut ko = String::new();
    let mut latin = String::new();
    while ascii.len() < 1 << 20 {
        ascii.push_str("The quick brown fox jumps over the lazy dog. 0123456789\n");
        ko.push_str("한글 파일 이름이 맥에서 깨져 보이는 문제를 정규화로 고친다. 가나다라마바사\n");
        latin.push_str("Ça va? Größe, señor, crème brûlée, Ångström, naïve café, Dvořák, Łódź.\n");
    }
    let ko_nfd = unorm::nfd(&ko);
    let latin_nfd = unorm::nfd(&latin);
    vec![
        ("ascii", ascii),
        ("korean-nfc", ko),
        ("korean-nfd", ko_nfd),
        ("latin-nfc", latin),
        ("latin-nfd", latin_nfd),
    ]
}

fn cmd_bench(o: &Opts) -> R {
    let corpus = bench_corpus();
    let reps = if o.quick { 2 } else { 10 };
    let mut slowest = f64::INFINITY;
    println!(
        "{:<12} {:>9} {:>9} {:>9} {:>9}   MB/s (input bytes), {} runs each",
        "input", "NFC", "NFD", "NFKC", "NFKD", reps
    );
    for (name, text) in &corpus {
        let mut row = format!("{name:<12}");
        for form in Form::ALL {
            let t = Instant::now();
            let mut total = 0usize;
            for _ in 0..reps {
                total += unorm::normalize(form, std::hint::black_box(text)).len();
            }
            std::hint::black_box(total);
            let secs = t.elapsed().as_secs_f64().max(1e-9);
            let rate = (text.len() * reps) as f64 / secs / 1e6;
            slowest = slowest.min(rate);
            let _ = write!(row, " {rate:>9.1}");
        }
        println!("{row}");
    }
    println!("bench: slowest {slowest:.1} MB/s");
    if let Some(min) = o.min_rate {
        if slowest < min {
            println!("bench: FAIL slowest rate {slowest:.1} MB/s is below the floor {min} MB/s");
            return Ok(ExitCode::from(1));
        }
    }
    Ok(ExitCode::SUCCESS)
}
