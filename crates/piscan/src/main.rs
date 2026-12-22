//! `piscan`: find the files that hold Korean personal data (주민등록번호 and
//! more) in folders, write the result workbook, and lock files into an
//! encrypted ZIP copy.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::exit;

use piscan::out::{self, FailOn, MAX_HITS};
use piscan::{FileReport, Settings, Status, Tier};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "piscan - 내 PC 개인정보 파일 찾기: 폴더 안 문서에서 주민등록번호 같은 개인정보를 찾아요

사용법:
  piscan [scan] PATH... [--json] [--kinds LIST] [--fail-on check|sure|never]
         [--password-file FILE] [--year YYYY]
  piscan report PATH... -o OUT.xlsx [--kinds LIST] [--password-file FILE] [--year YYYY]
  piscan lock PATH... -o OUT.zip --password-file FILE [--seed HEX]

PATH는 파일이나 폴더예요(폴더는 안의 폴더까지 읽어요. 다른 폴더로 이어진 링크는
따라가지 않고 알려요). PATH가 없거나 `-`이면 표준입력을 파일 하나로 읽어요.
파일은 이 컴퓨터 밖으로 나가지 않아요.
읽는 문서: 엑셀(.xlsx .xls), 한글(.hwp .hwpx), 워드(.docx .odt), 파워포인트(.pptx),
PDF, CSV·TXT(UTF-8, CP949, UTF-16), 그리고 ZIP이나 문서 안에 든 이 문서들. 사진·
동영상·프로그램은 열지 않고 건너뛰어요. 읽지 못한 문서(스캔한 문서, 암호 문서,
손상된 파일, 옛 .doc·.ppt, 모르는 형식)는 이유와 함께 알려요: '0건'이 '안전'이라는
뜻은 아니에요.

확실: 구분 기호(-)가 있거나, 표의 제목이 주민등록번호인 값. 확인 필요: 그 밖에
형식과 검증 숫자가 맞는 값(주문번호 같은 13자리 숫자일 수도 있어요).
--kinds      쉼표로 나눈 종류: rrn(주민등록번호), frn(외국인등록번호), passport,
             license(운전면허), card, account(계좌), phone, email, default, all
             (기본 default = rrn,frn,passport,license,card,account)
--fail-on    종료 코드 1의 기준: check(기본, 무엇이든 찾으면), sure(확실만), never.
             never가 아니면 읽지 못한 문서가 있어도 1이에요.
--password-file  암호 걸린 문서에 넣어 볼 암호(파일 첫 줄). 암호를 짐작하지는 않아요.
--year       출생 연도를 따질 올해(기본: 오늘 날짜의 연도)
--json       파일마다 한 줄씩 JSON Lines(CLI.md)
report       결과를 엑셀 파일로 써요(값은 가려요). 종료 코드는 scan과 같아요.
lock         고른 파일을 AES-256 암호 ZIP 사본으로 묶어요(원본은 그대로예요).
             7-Zip·반디집·알집으로 열어요. --seed는 시험용 고정 난수(16진수).
-o           새 파일이어야 해요: 이미 있는 파일은 덮어쓰지 않아요.
지우는 기능은 없어요: 찾은 파일은 직접 지우거나 암호를 거세요.

options:
  -h, --help     도움말
  -V, --version  버전

종료 코드: 0 찾은 것이 없고 모든 문서를 읽음, 1 개인정보를 찾았거나 읽지 못한
문서가 있음(lock은 쓰지 못함), 2 사용 오류나 입출력 오류(-o 파일이 이미 있을 때도)";

fn this_year() -> u16 {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    (1970.0 + s as f64 / 31_556_952.0) as u16
}

struct Args {
    cmd: &'static str,
    paths: Vec<String>,
    json: bool,
    kinds: Option<String>,
    fail_on: FailOn,
    password_file: Option<String>,
    year: Option<String>,
    out: Option<String>,
    seed: Option<String>,
}

fn parse_args() -> Args {
    let mut args: Vec<String> = cli::args().skip(1).collect();
    let cmd = match args.first().map(String::as_str) {
        Some("scan") => "scan",
        Some("report") => "report",
        Some("lock") => "lock",
        _ => "",
    };
    if !cmd.is_empty() {
        args.remove(0);
    }
    let mut a = Args {
        cmd: if cmd.is_empty() { "scan" } else { cmd },
        paths: Vec::new(),
        json: false,
        kinds: None,
        fail_on: FailOn::Check,
        password_file: None,
        year: None,
        out: None,
        seed: None,
    };
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let mut val = |name: &str| it.next().unwrap_or_else(|| cli::usage_error(format_args!("{name} needs a value")));
        match arg.as_str() {
            "--" => {
                a.paths.extend(it.by_ref());
                break;
            }
            "--json" => a.json = true,
            "--kinds" => a.kinds = Some(val("--kinds")),
            "--fail-on" => {
                let v = val("--fail-on");
                a.fail_on = FailOn::from_id(&v)
                    .unwrap_or_else(|| cli::usage_error(format_args!("--fail-on: check, sure or never, not '{v}'")));
            }
            "--password-file" => a.password_file = Some(val("--password-file")),
            "--year" => a.year = Some(val("--year")),
            "-o" | "--out" => a.out = Some(val("-o")),
            "--seed" => a.seed = Some(val("--seed")),
            s if s.starts_with('-') && s != "-" => cli::usage_error(format_args!("unknown option '{s}'")),
            _ => a.paths.push(arg),
        }
    }
    let only = |ok: bool, what: &str| {
        if !ok {
            cli::usage_error(format_args!("{what} does not go with {}", a.cmd));
        }
    };
    only(a.cmd == "scan" || !a.json, "--json");
    only(a.cmd == "lock" || a.seed.is_none(), "--seed");
    only(a.cmd != "lock" || (a.kinds.is_none() && a.year.is_none()), "--kinds/--year");
    only(a.cmd != "scan" || a.out.is_none(), "-o");
    if a.cmd != "scan" && a.out.is_none() {
        cli::usage_error(format_args!("{} needs -o OUT", a.cmd));
    }
    a
}

fn password(a: &Args) -> Option<String> {
    let path = a.password_file.as_ref()?;
    let text = std::fs::read(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")));
    let text =
        String::from_utf8(text).unwrap_or_else(|_| cli::fatal(format_args!("{path}: 암호 파일이 UTF-8이 아니에요")));
    let line = text.trim_start_matches('\u{feff}').lines().next().unwrap_or("").to_string();
    (!line.is_empty()).then_some(line)
}

fn settings(a: &Args) -> Settings {
    let mut s = Settings { year: this_year().clamp(1900, 2099), ..Settings::default() };
    if let Some(k) = &a.kinds {
        s.kinds = piscan::opts::kinds(k).unwrap_or_else(|e| cli::usage_error(format_args!("--kinds: {e}")));
    }
    if let Some(y) = &a.year {
        s.year = y
            .parse()
            .ok()
            .filter(|y| (1900..=2099).contains(y))
            .unwrap_or_else(|| cli::usage_error(format_args!("--year: 1900..2099, not '{y}'")));
    }
    s.password = password(a);
    s
}

/// One input: a file on disk, or standard input.
enum Input {
    File(PathBuf, String),
    Stdin,
    /// A link to a folder elsewhere, which is not followed.
    Link(String),
    /// A file or folder that could not be listed or opened, and why.
    Error(String, String),
}

const LINK: &str = "다른 폴더로 이어진 링크라 따라가지 않았어요. 그 폴더도 살펴보려면 따로 적어 주세요";

fn show_path(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Files under `dir`, sorted by name, folders after the files beside them.
/// Links to folders are not followed (no loops): one that leads out of `top` is listed.
fn walk(dir: &Path, top: &Path, out: &mut Vec<Input>) {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => return out.push(Input::Error(show_path(dir), e.to_string())),
    };
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    let mut links = Vec::new();
    for e in rd {
        let e = match e {
            Ok(e) => e,
            Err(err) => {
                out.push(Input::Error(show_path(dir), err.to_string()));
                continue;
            }
        };
        let path = e.path();
        let is_link = e.file_type().is_ok_and(|t| t.is_symlink());
        match std::fs::metadata(&path) {
            Ok(m) if m.is_file() => files.push(path),
            Ok(m) if m.is_dir() && !is_link => dirs.push(path),
            Ok(m) if m.is_dir() => {
                let inside = std::fs::canonicalize(&path).is_ok_and(|p| p.starts_with(top));
                if !inside {
                    links.push(show_path(&path));
                }
            }
            // a socket or a device, a link that leads nowhere
            Ok(_) => {}
            Err(e) if is_link && e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => out.push(Input::Error(show_path(&path), e.to_string())),
        }
    }
    files.sort();
    dirs.sort();
    links.sort();
    out.extend(links.into_iter().map(Input::Link));
    out.extend(files.into_iter().map(|p| {
        let s = show_path(&p);
        Input::File(p, s)
    }));
    for d in dirs {
        walk(&d, top, out);
    }
}

/// The inputs an operand stands for: itself, or the files under it.
fn operand(p: &str, out: &mut Vec<Input>) {
    let path = PathBuf::from(p);
    match std::fs::metadata(&path) {
        Ok(m) if m.is_dir() => walk(&path, &std::fs::canonicalize(&path).unwrap_or_default(), out),
        Ok(_) => out.push(Input::File(path, p.to_string())),
        Err(e) => cli::fatal(format_args!("{p}: {e}")),
    }
}

fn inputs(paths: &[String]) -> Vec<Input> {
    if paths.is_empty() {
        return vec![Input::Stdin];
    }
    let mut v = Vec::new();
    for p in paths {
        if p == "-" { v.push(Input::Stdin) } else { operand(p, &mut v) }
    }
    v
}

fn read_input(input: &Input) -> Result<(String, Vec<u8>), (String, String)> {
    match input {
        Input::Stdin => Ok(("-".to_string(), cli::read_stdin(USAGE))),
        Input::File(p, s) => std::fs::read(p).map(|b| (s.clone(), b)).map_err(|e| (s.clone(), e.to_string())),
        Input::Link(s) => Err((s.clone(), LINK.to_string())),
        Input::Error(s, e) => Err((s.clone(), e.clone())),
    }
}

/// The file to write (`-o`), which must not be there yet: `-o *.xlsx` names one of the
/// documents, and the result of last month is no less wanted.
fn output(a: &Args) -> &str {
    let out = a.out.as_deref().unwrap_or_default();
    if std::fs::symlink_metadata(out).is_ok() {
        taken(out);
    }
    out
}

fn taken(out: &str) -> ! {
    cli::fatal(format_args!("{out}: 이미 있어요. 덮어쓰지 않으니 다른 이름을 적어 주세요"))
}

/// Writes a file that was not there before.
fn write_new(out: &str, data: &[u8]) {
    let mut f = match std::fs::OpenOptions::new().write(true).create_new(true).open(out) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => taken(out),
        Err(e) => cli::fatal(format_args!("{out}: {e}")),
    };
    if let Err(e) = f.write_all(data) {
        drop(f);
        let _ = std::fs::remove_file(out); // a part of a file is no result
        cli::fatal(format_args!("{out}: {e}"));
    }
}

/// Reads one input: skipped by its name and size, or read and scanned.
fn scan_one(input: &Input, s: &Settings) -> Result<(String, FileReport), (String, String)> {
    if let Input::File(p, name) = input {
        let size = std::fs::metadata(p).map(|m| m.len()).map_err(|e| (name.clone(), e.to_string()))?;
        if let Some(r) = piscan::skip_by_name(name, size) {
            return Ok((name.clone(), r));
        }
    }
    let (name, bytes) = read_input(input)?;
    let r = piscan::scan_file(&name, &bytes, s);
    Ok((name, r))
}

#[derive(Default)]
struct Tally {
    files: usize,
    found: usize,
    sure: usize,
    check: usize,
    unread: usize,
    skipped: usize,
    errors: usize,
    failed: bool,
}

impl Tally {
    fn add(&mut self, r: &FileReport, fail_on: FailOn) {
        self.files += 1;
        let (s, c) = r.counts();
        self.sure += s;
        self.check += c;
        self.found += usize::from(s + c > 0);
        self.unread += usize::from(r.incomplete());
        self.skipped += usize::from(r.status == Status::Skipped);
        self.failed |= !out::passes(r, fail_on);
    }

    fn summary(&self) -> String {
        let mut s = format!(
            "파일 {}개를 살펴봤어요. 개인정보가 있는 파일 {}개(확실 {}건, 확인 필요 {}건), 읽지 못한 문서 {}개, 건너뛴 파일 {}개",
            self.files, self.found, self.sure, self.check, self.unread, self.skipped
        );
        if self.errors > 0 {
            s.push_str(&format!(", 열지 못한 파일 {}개", self.errors));
        }
        s.push('.');
        if self.unread > 0 {
            s.push_str(" 읽지 못한 문서는 직접 열어 확인하세요.");
        }
        s
    }
}

/// The text lines of one file and its members.
fn show(w: &mut impl Write, path: &str, r: &FileReport) -> std::io::Result<()> {
    let sure = r.hits.iter().filter(|h| h.tier == Tier::Sure).count();
    let check = r.hits.len() - sure;
    let head = match (r.status, r.hits.is_empty(), r.partial) {
        (Status::Unread, _, _) => {
            let detail = if r.detail.is_empty() { String::new() } else { format!(" ({})", r.detail) };
            Some(format!("[읽지 못함] {path}: {}{detail}", r.why.map_or("", |w| w.ko())))
        }
        (_, false, partial) => Some(format!(
            "[개인정보] {path}: 확실 {sure}건, 확인 필요 {check}건{}",
            if partial { " (일부는 읽지 못함)" } else { "" }
        )),
        (_, true, true) => Some(format!("[일부 읽지 못함] {path}")),
        _ => None,
    };
    if let Some(h) = head {
        writeln!(w, "{h}")?;
        for h in r.hits.iter().take(MAX_HITS) {
            writeln!(w, "    {}\t{}\t{}\t{}", h.tier.ko(), h.kind.label(), h.masked, h.place)?;
        }
        if r.hits.len() > MAX_HITS {
            writeln!(w, "    그 밖에 {}건", r.hits.len() - MAX_HITS)?;
        }
        for n in &r.notes {
            writeln!(w, "    메모: {n}")?;
        }
    }
    for (name, e) in &r.entries {
        show(w, &format!("{path} › {name}"), e)?;
    }
    Ok(())
}

fn scan(a: &Args) {
    let s = settings(a);
    let out = output(a);
    let list = inputs(&a.paths);
    let stdout = std::io::stdout();
    let mut w = std::io::BufWriter::new(stdout.lock());
    let mut t = Tally::default();
    let mut records = String::new();
    for input in &list {
        let line = match scan_one(input, &s) {
            Ok((name, r)) => {
                t.add(&r, a.fail_on);
                if a.cmd == "report" {
                    records.push_str(&out::record(&name, &r));
                    records.push('\n');
                    continue;
                }
                if a.json {
                    out::line(&name, &r, a.fail_on)
                } else {
                    if show(&mut w, &name, &r).is_err() {
                        exit(if t.failed { cli::EXIT_FAIL } else { cli::EXIT_OK }); // reader went away (`| head`)
                    }
                    continue;
                }
            }
            Err((name, e)) => {
                t.errors += 1;
                t.failed = true;
                if a.cmd == "report" {
                    let link = matches!(input, Input::Link(_));
                    let why = if link { e.clone() } else { format!("열지 못했어요 ({e})") };
                    let (name, why) = (cli::json_str(&name), cli::json_str(&why));
                    records.push_str(&format!("{{\"path\":{name},\"status\":\"unread\",\"message\":{why}}}\n"));
                }
                if a.json {
                    cli::json_line(&name, false, &[], &format!("{{\"error\":{}}}", cli::json_str(&e)))
                } else {
                    eprintln!("{}: {name}: {e}", cli::tool());
                    continue;
                }
            }
        };
        if writeln!(w, "{line}").is_err() {
            exit(if t.failed { cli::EXIT_FAIL } else { cli::EXIT_OK });
        }
    }
    if a.cmd == "report" {
        let book = piscan::xlsx::workbook(&records).unwrap_or_else(|e| cli::fatal(e));
        write_new(out, &book);
        let _ = writeln!(w, "{}", t.summary());
        let _ = writeln!(w, "결과를 {out}에 썼어요(개인정보 값은 가렸어요).");
    } else if !a.json {
        let _ = writeln!(w, "{}", t.summary());
    }
    let _ = w.flush();
    exit(if t.failed { cli::EXIT_FAIL } else { cli::EXIT_OK });
}

fn seed(a: &Args) -> Vec<u8> {
    if let Some(h) = &a.seed {
        let q = piscan::opts::parse(&format!("seed={h}")).unwrap_or_else(|_| cli::usage_error("--seed: hex digits"));
        return q.seed;
    }
    if !cfg!(unix) {
        return hash_keys();
    }
    let mut v = vec![0u8; piscan::lock::SEED_BYTES];
    match std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut v)) {
        Ok(()) => v,
        Err(e) => cli::fatal(format_args!("/dev/urandom: {e}")),
    }
}

/// Random bytes where there is no /dev/urandom (Windows): std asks the system's generator
/// for the 128-bit key of the hash maps of every new thread, and a keyed hash hands it on.
fn hash_keys() -> Vec<u8> {
    use std::hash::{BuildHasher, RandomState};
    let key = || {
        let s = RandomState::new();
        [0u8, 1].map(|n| s.hash_one(n).to_le_bytes())
    };
    let threads: Vec<_> = (0..piscan::lock::SEED_BYTES / 16).map(|_| std::thread::spawn(key)).collect();
    threads
        .into_iter()
        .flat_map(|t| t.join().unwrap_or_else(|_| cli::fatal("난수를 만들지 못했어요")).concat())
        .collect()
}

/// The name of a file inside the ZIP: its path below the operand's parent
/// folder (`2024/명단.xlsx` for `piscan lock 2024`).
fn member_name(operand: &Path, file: &Path) -> String {
    let base = operand.parent().unwrap_or(Path::new(""));
    let rel = file.strip_prefix(base).unwrap_or(file);
    let s: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    s.join("/")
}

fn mtime(p: &Path) -> Option<u64> {
    let m = std::fs::metadata(p).ok()?.modified().ok()?;
    m.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs())
}

fn lock(a: &Args) {
    let pw = password(a).unwrap_or_else(|| cli::usage_error("lock needs --password-file FILE (암호는 파일 첫 줄)"));
    let seed = seed(a);
    if a.paths.is_empty() {
        cli::usage_error("lock needs PATH");
    }
    let out = output(a);
    let mut names: Vec<(String, PathBuf)> = Vec::new();
    for p in &a.paths {
        let mut list = Vec::new();
        operand(p, &mut list);
        for i in list {
            match i {
                Input::File(f, _) => names.push((member_name(Path::new(p), &f), f)),
                Input::Link(s) => eprintln!("{}: {s}: {LINK}", cli::tool()),
                Input::Error(s, e) => cli::fatal(format_args!("{s}: {e}")),
                Input::Stdin => {}
            }
        }
    }
    let mut data = Vec::with_capacity(names.len());
    for (_, f) in &names {
        data.push(std::fs::read(f).unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", show_path(f)))));
    }
    let members: Vec<piscan::lock::Member> =
        names.iter().zip(&data).map(|((n, f), d)| piscan::lock::Member { name: n, data: d, mtime: mtime(f) }).collect();
    match piscan::lock::lock(&members, &pw, &seed) {
        Ok(z) => {
            write_new(out, &z);
            println!(
                "파일 {}개를 암호 ZIP {out}로 묶었어요({} 바이트). 원본은 그대로 있어요: 확인한 뒤 직접 지우세요.",
                members.len(),
                z.len()
            );
        }
        Err(e) => {
            eprintln!("{}: {}", cli::tool(), e.ko());
            exit(cli::EXIT_FAIL);
        }
    }
}

fn main() {
    cli::std_flags(USAGE);
    let a = parse_args();
    match a.cmd {
        "lock" => lock(&a),
        _ => scan(&a),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_without_urandom() {
        let runs: Vec<Vec<u8>> = (0..8).map(|_| hash_keys()).collect();
        assert!(runs.iter().all(|r| r.len() == piscan::lock::SEED_BYTES));
        // no part of a seed comes again, in it or in another one
        let parts: std::collections::BTreeSet<&[u8]> = runs.iter().flat_map(|r| r.chunks(8)).collect();
        assert_eq!(parts.len(), 8 * piscan::lock::SEED_BYTES / 8);
    }
}
