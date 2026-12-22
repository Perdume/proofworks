//! `labelprint`: address labels and envelopes from an address list, from the command line
//! (the same engine as the offline web page).
use std::io::Write;
use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

/// Write to standard output. A reader that has gone away (`| head`) is no error: the exit
/// status still says what was found.
fn write_out(bytes: &[u8]) {
    let mut o = std::io::stdout().lock();
    if let Err(e) = o.write_all(bytes).and_then(|()| o.flush()) {
        if e.kind() != std::io::ErrorKind::BrokenPipe {
            cli::fatal(format_args!("standard output: {e}"));
        }
    }
}

/// `println!` through [`write_out`].
macro_rules! out {
    ($($a:tt)*) => { write_out(format!("{}\n", format_args!($($a)*)).as_bytes()) };
}

const USAGE: &str = "labelprint - 주소 라벨·봉투 인쇄: address labels and envelopes from an address list

usage:
  labelprint check [--json] [--fail-on low|medium|high|never] [LIST OPTIONS] FILE...
  labelprint print [LIST OPTIONS] [LAYOUT OPTIONS] [-o OUT.html] FILE
  labelprint layout --json [LIST OPTIONS] [LAYOUT OPTIONS] FILE
  labelprint templates [--json]
  labelprint checks

FILE is an address list: Excel (.xlsx, .xls), CSV or text in UTF-8, CP949 or UTF-16
(- reads standard input). Columns are found by their headings (우편번호, 주소, 상세주소,
이름/받는 분, 소속/회사, 직함) or by their values.
check prints what to fix before printing (old or impossible postcodes, a postcode of another
시·도, renamed areas, the same person twice, rows without an address), each note with its row.
print writes the print-ready page (HTML; open it in a browser and print at 100%, no margins)
to OUT.html or standard output. layout --json prints where every label and line goes (mm).

list options:
  --sheet N              read the N-th sheet (from 1)
  --header yes|no        the list has, or has not, a heading row (title rows above it are
                         left out; default: found)
  --map FIELD=COL,...    columns by number from 1, 0 for none (FIELD: postcode, address,
                         address2, org, name, title); unnamed fields are found
layout options:
  --template ID          a4-8, a4-10, a4-14 (default), a4-16, a4-18, a4-21, a4-24, a4-65,
                         env-small (220 x 105 mm), env-large (330 x 245 mm)
  --grid C,R,W,H,T,L,PX,PY  a sheet you measured: columns, rows, cell width, height, top
                         and left margins, horizontal and vertical pitch (mm)
  --start N              begin at cell N (from 1) of the first sheet
  --copies N             labels per address (1-100)
  --honorific TEXT       word after the name (default 귀하; '' for none)
  --postcode top|bottom|none
  --sort list|postcode   postcode order (bulk mail is sorted so)
  --skip-duplicates      print the same person at the same address once
  --offset X,Y           move everything X mm right, Y mm down (printer correction)
  --max-pt N             largest font size in points
  --guides               dashed cell outlines (a test print on plain paper)
  --sender TEXT          envelopes: the sender, lines separated by |
  --title TEXT           the page title
  -o FILE                write the page to FILE

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: check 0 when no note reaches --fail-on (default medium), 1 when one does;
print and layout 0, 1 when some label's text cannot fit its cell; 2 usage or input error";

/// Options taking a value.
const VALUED: &[&str] = &[
    "--fail-on", "--sheet", "--header", "--map", "--template", "--grid", "--start", "--copies", "--honorific", "--postcode",
    "--sort", "--offset", "--max-pt", "--sender", "--title", "-o",
];
/// Options without a value.
const FLAGS: &[&str] = &["--json", "--skip-duplicates", "--guides"];

struct Args {
    cmd: String,
    files: Vec<String>,
    json: bool,
    values: Vec<(String, String)>,
    flags: Vec<String>,
}

impl Args {
    fn get(&self, k: &str) -> Option<&str> {
        self.values.iter().rev().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }
}

fn parse() -> Args {
    let mut it = cli::args().skip(1);
    let mut a = Args { cmd: String::new(), files: Vec::new(), json: false, values: Vec::new(), flags: Vec::new() };
    let mut rest = false;
    while let Some(x) = it.next() {
        if rest {
            a.files.push(x);
            continue;
        }
        if x == "--" {
            rest = true;
            continue;
        }
        let (name, inline) = match x.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
            _ => (x.clone(), None),
        };
        if VALUED.contains(&name.as_str()) {
            let v = match inline {
                Some(v) => v,
                None => it.next().unwrap_or_else(|| cli::usage_error(format_args!("{name} needs a value"))),
            };
            a.values.push((name, v));
        } else if FLAGS.contains(&name.as_str()) && inline.is_none() {
            if name == "--json" {
                a.json = true;
            }
            a.flags.push(name);
        } else if x.starts_with('-') && x != "-" {
            cli::usage_error(format_args!("unknown option '{x}'"));
        } else if a.cmd.is_empty() {
            a.cmd = x;
        } else {
            a.files.push(x);
        }
    }
    a
}

fn read(path: &str) -> Vec<u8> {
    if path == "-" {
        return cli::read_stdin(USAGE);
    }
    std::fs::read(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")))
}

fn num(s: &str, what: &str) -> f64 {
    s.trim().parse::<f64>().ok().filter(|x| x.is_finite()).unwrap_or_else(|| cli::usage_error(format_args!("{what}: not a number: {s}")))
}

/// The JSON options of the engine from the command line.
fn options(a: &Args, name: &str) -> String {
    let mut o: Vec<String> = vec![format!("\"name\":{}", cli::json_str(name))];
    if let Some(s) = a.get("--sheet") {
        let n = num(s, "--sheet");
        if n < 1.0 {
            cli::usage_error("--sheet counts from 1");
        }
        o.push(format!("\"sheet\":{}", n as u64 - 1));
    }
    match a.get("--header") {
        Some("yes") => o.push(String::from("\"header\":true")),
        Some("no") => o.push(String::from("\"header\":false")),
        Some(x) => cli::usage_error(format_args!("--header takes yes or no, not {x}")),
        None => {}
    }
    if let Some(m) = a.get("--map") {
        let mut parts = Vec::new();
        for p in m.split(',').filter(|p| !p.trim().is_empty()) {
            let (k, v) = p.split_once('=').unwrap_or_else(|| cli::usage_error(format_args!("--map takes FIELD=COL, not {p}")));
            let k = k.trim();
            if !["postcode", "address", "address2", "org", "name", "title"].contains(&k) {
                cli::usage_error(format_args!("--map: unknown field {k}"));
            }
            let c = num(v, "--map");
            parts.push(format!("\"{k}\":{}", c as i64 - 1));
        }
        o.push(format!("\"map\":{{{}}}", parts.join(",")));
    }
    if let Some(t) = a.get("--template") {
        o.push(format!("\"template\":{}", cli::json_str(t)));
    }
    if let Some(g) = a.get("--grid") {
        let v: Vec<f64> = g.split(',').map(|x| num(x, "--grid")).collect();
        if v.len() != 8 {
            cli::usage_error("--grid takes 8 numbers: C,R,W,H,T,L,PX,PY");
        }
        o.push(format!(
            "\"template\":\"custom\",\"custom\":{{\"cols\":{},\"rows\":{},\"cell_w\":{},\"cell_h\":{},\"top\":{},\"left\":{},\"pitch_x\":{},\"pitch_y\":{}}}",
            v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7]
        ));
    }
    if let Some(s) = a.get("--start") {
        let n = num(s, "--start");
        if n < 1.0 {
            cli::usage_error("--start counts from 1");
        }
        o.push(format!("\"start\":{}", n as u64 - 1));
    }
    if let Some(s) = a.get("--copies") {
        o.push(format!("\"copies\":{}", num(s, "--copies")));
    }
    if let Some(s) = a.get("--honorific") {
        o.push(format!("\"honorific\":{}", cli::json_str(s)));
    }
    match a.get("--postcode") {
        Some(p @ ("top" | "bottom" | "none")) => o.push(format!("\"postcode\":\"{p}\"")),
        Some(x) => cli::usage_error(format_args!("--postcode takes top, bottom or none, not {x}")),
        None => {}
    }
    match a.get("--sort") {
        Some(s @ ("list" | "postcode")) => o.push(format!("\"sort\":\"{s}\"")),
        Some(x) => cli::usage_error(format_args!("--sort takes list or postcode, not {x}")),
        None => {}
    }
    if a.flags.iter().any(|f| f == "--skip-duplicates") {
        o.push(String::from("\"skip_duplicates\":true"));
    }
    if a.flags.iter().any(|f| f == "--guides") {
        o.push(String::from("\"guides\":true"));
    }
    if let Some(s) = a.get("--offset") {
        let (x, y) = s.split_once(',').unwrap_or_else(|| cli::usage_error("--offset takes X,Y"));
        o.push(format!("\"offset_x\":{},\"offset_y\":{}", num(x, "--offset"), num(y, "--offset")));
    }
    if let Some(s) = a.get("--max-pt") {
        o.push(format!("\"max_pt\":{}", num(s, "--max-pt")));
    }
    if let Some(s) = a.get("--sender") {
        o.push(format!("\"sender\":{}", cli::json_str(&s.replace('|', "\n"))));
    }
    if let Some(s) = a.get("--title") {
        o.push(format!("\"title\":{}", cli::json_str(s)));
    }
    format!("{{{}}}", o.join(","))
}

/// The engine's metadata as a JSON value, or its error.
fn meta(o: &labelprint::Output) -> Result<jsonguard::Value, String> {
    let v = labelprint::jv::parse(o.meta.as_bytes())?;
    if let Some(e) = labelprint::jv::get(&v, "error").and_then(labelprint::jv::as_str) {
        return Err(e);
    }
    Ok(v)
}

fn severities(v: &jsonguard::Value) -> Vec<(String, String, String)> {
    labelprint::jv::arr_of(v, "findings")
        .iter()
        .map(|f| (labelprint::jv::str_of(f, "severity"), labelprint::jv::str_of(f, "rule"), labelprint::jv::str_of(f, "message")))
        .collect()
}

fn rank(s: &str) -> u8 {
    match s {
        "low" => 1,
        "medium" => 2,
        "high" => 3,
        _ => 0,
    }
}

fn check(a: &Args) -> ExitCode {
    let fail_on = match a.get("--fail-on").unwrap_or("medium") {
        "never" => 4,
        x => match rank(x) {
            0 => cli::usage_error(format_args!("--fail-on takes low, medium, high or never, not {x}")),
            r => r,
        },
    };
    if a.files.is_empty() {
        cli::usage_error("check needs a FILE");
    }
    let mut failed = false;
    for path in &a.files {
        let bytes = read(path);
        let out = labelprint::run("read", &bytes, options(a, path).as_bytes());
        let (ok, line) = match meta(&out) {
            Ok(v) => {
                let fs = severities(&v);
                let bad = fs.iter().any(|(s, _, _)| rank(s) >= fail_on);
                failed |= bad;
                if a.json {
                    (!bad, format!("{{\"input\":{},\"ok\":{},{}", cli::json_str(path), !bad, &out.meta[1..]))
                } else {
                    let mut s = format!("{path}: 주소 {}곳", labelprint::jv::u32_of(&v, "records").unwrap_or(0));
                    if fs.is_empty() {
                        s.push_str(", 고칠 곳 없음");
                    }
                    for (sev, _, msg) in &fs {
                        s.push_str(&format!("\n  [{}] {msg}", match sev.as_str() { "high" => "꼭", "medium" => "확인", _ => "참고" }));
                    }
                    (!bad, s)
                }
            }
            Err(e) => {
                failed = true;
                if a.json {
                    let f = cli::finding_json("labelprint/unreadable", "high", &e);
                    (false, format!("{{\"input\":{},\"ok\":false,\"findings\":[{f}]}}", cli::json_str(path)))
                } else {
                    (false, format!("{path}: {e}"))
                }
            }
        };
        let _ = ok;
        out!("{line}");
    }
    if failed { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn layout(a: &Args, op: &str) -> ExitCode {
    if a.files.len() != 1 {
        cli::usage_error(format_args!("{} needs exactly one FILE", if op == "document" { "print" } else { "layout" }));
    }
    let path = &a.files[0];
    let bytes = read(path);
    let mut opts = options(a, path);
    if op == "layout" {
        opts.pop();
        opts.push_str(",\"boxes\":true}");
    }
    let out = labelprint::run(op, &bytes, opts.as_bytes());
    let v = match meta(&out) {
        Ok(v) => v,
        Err(e) => {
            if a.json {
                let f = cli::finding_json("labelprint/unreadable", "high", &e);
                out!("{{\"input\":{},\"ok\":false,\"findings\":[{f}]}}", cli::json_str(path));
                return ExitCode::from(1);
            }
            cli::fatal(format_args!("{path}: {e}"))
        }
    };
    let overflow = severities(&v).iter().any(|(_, r, _)| r == "labelprint/overflow");
    if op == "layout" {
        // the metadata is an object: put input and ok in front of it
        out!("{{\"input\":{},\"ok\":{},{}", cli::json_str(path), !overflow, &out.meta[1..]);
    } else {
        match a.get("-o") {
            Some(f) => {
                std::fs::write(f, &out.data).unwrap_or_else(|e| cli::fatal(format_args!("{f}: {e}")));
                eprintln!(
                    "{f}: {}쪽, 라벨 {}개 ({})",
                    labelprint::jv::u32_of(&v, "pages").unwrap_or(0),
                    labelprint::jv::u32_of(&v, "labels").unwrap_or(0),
                    labelprint::jv::get(&v, "template").map(|t| labelprint::jv::str_of(t, "title")).unwrap_or_default()
                );
            }
            None => write_out(&out.data),
        }
        for (sev, _, msg) in severities(&v) {
            if sev == "high" {
                eprintln!("labelprint: {msg}");
            }
        }
    }
    if overflow { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn templates(a: &Args) -> ExitCode {
    let out = labelprint::run("templates", b"", b"{}");
    if a.json {
        out!("{}", out.meta);
        return ExitCode::SUCCESS;
    }
    let v = meta(&out).unwrap_or_else(|e| cli::fatal(e));
    for t in labelprint::jv::arr_of(&v, "templates") {
        out!("{:10} {}", labelprint::jv::str_of(t, "id"), labelprint::jv::str_of(t, "title"));
    }
    ExitCode::SUCCESS
}

fn checks() -> ExitCode {
    for (id, sev, about) in labelprint::check::CHECKS {
        out!("labelprint/{id:18} {:6} {about}", sev.name());
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let a = parse();
    match a.cmd.as_str() {
        "check" => check(&a),
        "print" => {
            if a.json {
                cli::usage_error("print writes HTML; use layout --json for positions");
            }
            layout(&a, "document")
        }
        "layout" => {
            if !a.json {
                cli::usage_error("layout prints JSON: add --json (print writes the page)");
            }
            layout(&a, "layout")
        }
        "templates" => templates(&a),
        "checks" => checks(),
        "" => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("missing command (check, print, layout, templates, checks)")
        }
        x => cli::usage_error(format_args!("unknown command '{x}'")),
    }
}
