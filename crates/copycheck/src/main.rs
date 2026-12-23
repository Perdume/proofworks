//! copycheck: find the passages students copied from one another, from the command line.
use std::io::Write;
use std::process::ExitCode;

#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

use copycheck::{Check, Doc, Input, LoadError, Options, check, excerpt, json, xlsx};
use simdoc::json::Offsets;

const USAGE: &str = "\
copycheck: 과제 서로 베낀 곳 찾기. 학생 과제 파일끼리 같은 구간을 찾아요(파일은 이 컴퓨터 밖으로
나가지 않아요). 띄어쓰기·문장부호와 상관없이 19자 이상 같은 구간은 모두 찾아요(MOSS와 같은 위노잉 지문).
같은 구간이 있다는 사실과 위치만 보여 주고, 베꼈는지는 판단하지 않아요.

사용법:
  copycheck [옵션] 파일...       과제끼리 비교: 같은 구간이 있는 짝을 많이 겹친 순서로
  copycheck [옵션]               파일 경로를 표준입력에서 한 줄에 하나씩 읽음
  copycheck --text 파일          비교하는 글(파일에서 읽어 낸 본문)을 그대로 씀
  파일: 한글(.hwp, .hwpx, .hml), 워드(.docx), .odt, PDF, 텍스트(.txt), 웹 문서(.html)와 주피터
  노트북(.ipynb)의 글(태그와 실행 결과는 뺌), 이 파일들을 담은 .zip(압축파일 안의 파일 하나하나가
  과제 하나, 이름은 압축파일 이름/안의 이름), 또는 폴더(하위 폴더까지 모든 파일). -- 뒤는 모두 파일.

옵션:
  --exclude 파일     모두가 받은 글(과제 안내문, 읽기 자료, 빈 양식): 이 글과 같은 부분은 베낀
                     곳으로 치지 않음. 여러 번 쓸 수 있음
  --min-shared N     같은 지문이 N개보다 적고 19자 이상 같은 구간도 없는 짝은 숨김(기본 2: 지문
                     하나짜리 짧은 일치는 우연일 때가 많음. 1이면 모두 보임)
  --common N         N개 이상의 파일에 함께 있는 글(--exclude로 주지 않은 양식이나 안내문 따위)은
                     짝마다 세지 않고 파일 이름과 함께 한 번만 알림. 기본은 파일 수의 절반(6개보다
                     적으면 6개, 10개보다 많으면 10개). 0이면 짝마다 모두 보임
  -k N               (고급) 비교 단위 글자 수(기본 12)
  -w N               (고급) 창 크기, 단위 개수(기본 8). 찾는 기준 길이는 w + k - 1
  --keep-case        A와 a를 다르게 봄
  --keep-width       전각 Ａ와 A를 다르게 봄
  --xlsx 파일        짝, 같은 구간, 과제 파일 목록을 엑셀 파일로 씀
  --json             결과를 JSON 한 줄로 씀: input(파일), ok(짝도, 여러 파일에 함께 있는 글도,
                     똑같은 파일도, 다 읽지 못한 파일도 없음),
                     findings(통째로 똑같은 파일 묶음마다 copycheck/same-file, 여러 파일에 함께
                     있는 글마다 copycheck/common-passage, 짝마다 copycheck/shared-passage, 다른
                     글을 거친 짝은 copycheck/shared-via-other, 읽지 못한 파일마다
                     copycheck/unreadable, 일부만 읽은 파일마다 copycheck/partly-read, 읽지 못한
                     안내문은 copycheck/handout-unreadable), 이어서 options, docs, skipped,
                     handouts, handouts_skipped, ignored, same_files, common,
                     pairs(바이트·UTF-16·정규화 위치와 줄)
  -h, --help         이 도움말
  -V, --version      버전

종료 코드: 0 = 같은 구간이 있는 파일도 똑같은 파일도 없고 모든 파일을 끝까지 읽음, 1 = 같은 구간이
있는 짝, 여러 파일에 함께 있는 글이나 통째로 똑같은 파일이 있거나 읽지 못한 파일·쪽(스캔한 그림)이
있음, 2 = 사용 오류, 열 수 없는 파일, 과제 파일이 둘보다 적음
";

struct Args {
    files: Vec<String>,
    exclude: Vec<String>,
    opts: Options,
    json: bool,
    text: bool,
    xlsx: Option<String>,
}

fn number(it: &mut dyn Iterator<Item = String>, name: &str) -> Result<usize, String> {
    let v = it.next().ok_or_else(|| format!("{name} needs a number"))?;
    match v.parse::<usize>() {
        Ok(n) if (1..=10_000).contains(&n) => Ok(n),
        Ok(0) if name == "--common" => Ok(0),
        _ => Err(format!("{name}: '{v}' is not a number from 1 to 10000")),
    }
}

fn parse(argv: Vec<String>) -> Result<Args, String> {
    let mut a =
        Args { files: Vec::new(), exclude: Vec::new(), opts: Options::default(), json: false, text: false, xlsx: None };
    let mut it = argv.into_iter();
    while let Some(s) = it.next() {
        match s.as_str() {
            "--" => {
                a.files.extend(it.by_ref());
                break;
            }
            "--json" => a.json = true,
            "--text" => a.text = true,
            "--keep-case" => a.opts.compare.fold_case = false,
            "--keep-width" => a.opts.compare.fold_width = false,
            "--exclude" => a.exclude.push(it.next().ok_or("--exclude needs a file")?),
            "--xlsx" => a.xlsx = Some(it.next().ok_or("--xlsx needs a file name")?),
            "--min-shared" => a.opts.min_shared = number(&mut it, "--min-shared")?,
            "--common" => a.opts.common = Some(number(&mut it, "--common")?),
            "-k" => a.opts.compare.k = number(&mut it, "-k")?,
            "-w" => a.opts.compare.w = number(&mut it, "-w")?,
            s if s.starts_with('-') && s != "-" => return Err(format!("unknown option '{s}'")),
            _ => a.files.push(s),
        }
    }
    Ok(a)
}

/// The files named, and the symbolic links in folders that lead to no file (to another folder,
/// which is not followed, or to nothing).
#[derive(Default)]
struct Found {
    files: Vec<String>,
    links: Vec<String>,
}

/// The files of a folder and its subfolders, in name order.
fn walk(dir: &std::path::Path, out: &mut Found, depth: usize) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", dir.display());
    if depth > 32 {
        return Err(format!("{}: folders nested too deep", dir.display()));
    }
    let mut entries = std::fs::read_dir(dir).map_err(err)?.collect::<Result<Vec<_>, _>>().map_err(err)?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let ft = e.file_type().map_err(err)?;
        if ft.is_dir() {
            walk(&p, out, depth + 1)?;
        } else if ft.is_file() || ft.is_symlink() {
            let name = p.to_str().ok_or_else(|| format!("{}: the name is not UTF-8", p.display()))?;
            if p.is_file() { &mut out.files } else { &mut out.links }.push(name.to_string());
        }
    }
    Ok(())
}

/// The operands with every folder replaced by the files in it. A file named twice (alone and
/// with its folder, or by two paths) is one file on the disk and read once, which is said; two
/// copies of a file are two files.
fn expand(operands: &[String]) -> Result<Found, String> {
    let mut out = Found::default();
    for f in operands {
        if f != "-" && std::path::Path::new(f).is_dir() {
            walk(std::path::Path::new(f), &mut out, 0)?;
        } else {
            out.files.push(f.clone());
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    out.files.retain(|f| {
        let new = f == "-" || std::fs::canonicalize(f).map_or(true, |p| seen.insert(p));
        if !new {
            eprintln!("copycheck: {f}: 두 번 준 파일이라 한 번만 읽어요");
        }
        new
    });
    Ok(out)
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        cli::stdin_or_usage(USAGE);
        let mut v = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut v).map_err(|e| format!("{path}: {e}"))?;
        return Ok(v);
    }
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn text_report(c: &Check, out: &mut dyn Write) -> std::io::Result<()> {
    let excluded =
        if c.handouts.is_empty() { String::new() } else { format!("(안내문 {}개는 빼고)", c.handouts.len()) };
    if c.docs.len() < 2 {
        writeln!(out, "읽은 과제가 {}개뿐이라 비교하지 못했어요.", c.docs.len())?;
    } else if c.pairs.is_empty() {
        let none = if c.ok() {
            "같은 구간이 있는 짝은 없어요"
        } else if !c.common.is_empty() {
            "여러 파일에 함께 있는 글(아래) 말고는 같은 구간이 있는 짝이 없어요"
        } else {
            "읽은 글에는 같은 구간이 있는 짝이 없어요"
        };
        writeln!(out, "과제 {}개를 비교했어요{excluded}. {none}.", c.docs.len())?;
    } else {
        writeln!(out, "과제 {}개를 비교했어요{excluded}. 같은 구간이 있는 짝 {}쌍.", c.docs.len(), c.pairs.len())?;
    }
    if !c.same_files.is_empty() {
        writeln!(out, "\n통째로 똑같은 파일 {}묶음:", c.same_files.len())?;
        for g in &c.same_files {
            writeln!(out, "   {}", g.join(" = "))?;
        }
    }
    if !c.common.is_empty() {
        writeln!(
            out,
            "\n여러 파일에 함께 있는 글 {}곳(짝으로 세지 않았어요. 모두가 받은 글이면 --exclude로 빼고, 아니면 함께 베낀 글일 수 있어요):",
            c.common.len()
        )?;
        for p in &c.common {
            writeln!(out, "   {}", json::common_message(c, p))?;
            if p.files.len() < c.docs.len() {
                let names: Vec<&str> = p.files.iter().map(|&i| c.docs[i].name.as_str()).collect();
                writeln!(out, "      {}", names.join(", "))?;
            }
        }
    }
    let offs: Vec<Offsets> = (0..c.corpus.len()).map(|i| Offsets::new(c.corpus.text(i))).collect();
    for (k, p) in c.pairs.iter().enumerate() {
        writeln!(out, "\n{}. {}", k + 1, json::pair_message(c, p))?;
        for s in &p.spans {
            writeln!(
                out,
                "   {} {}줄 ↔ {} {}줄, {}자: {}",
                c.docs[p.a].name,
                offs[p.a].at(s.a.start).1,
                c.docs[p.b].name,
                offs[p.b].at(s.b.start).1,
                s.len(),
                excerpt(&c.corpus.text(p.a)[s.a.clone()], 60)
            )?;
        }
    }
    if !c.skipped.is_empty() {
        writeln!(out, "\n읽지 못한 파일 {}개:", c.skipped.len())?;
        for s in &c.skipped {
            writeln!(out, "   {}: {}", s.name, s.error.message_ko())?;
        }
    }
    for s in &c.handouts_skipped {
        writeln!(out, "\n안내문을 읽지 못했어요(이 글은 빼지 못했어요): {}: {}", s.name, s.error.message_ko())?;
    }
    let part = c.docs.iter().filter_map(|d| d.unread.as_ref().map(|u| (&d.name, u))).collect::<Vec<_>>();
    if !part.is_empty() {
        writeln!(out, "\n일부만 읽은 파일 {}개:", part.len())?;
        for (name, u) in part {
            writeln!(out, "   {name}: {u}")?;
        }
    }
    for (h, u) in c.handouts.iter().filter_map(|h| h.unread.as_ref().map(|u| (h, u))) {
        writeln!(out, "\n안내문을 일부만 읽었어요(읽지 못한 글은 빼지 못했어요): {}: {u}", h.name)?;
    }
    for d in c.docs.iter().filter(|d| !d.warnings.is_empty()) {
        writeln!(out, "\n{}: {}", d.name, d.warnings.join(" "))?;
    }
    let with: Vec<&Doc> = c.docs.iter().filter(|d| d.pictures > 0 && d.unread.is_none()).collect();
    if !with.is_empty() {
        let names: Vec<&str> = with.iter().map(|d| d.name.as_str()).collect();
        writeln!(out, "\n그림이 든 파일 {}개(그림 속 글자는 비교하지 않았어요): {}", with.len(), names.join(", "))?;
    }
    let g = c.corpus.options().guarantee();
    let hidden = if c.options.min_shared > 1 {
        format!(" 같은 지문이 {}개보다 적은 짧은 일치는 숨겼어요.", c.options.min_shared)
    } else {
        String::new()
    };
    writeln!(out, "\n(띄어쓰기·문장부호와 상관없이 {g}자 이상 같은 구간은 모두 찾았어요.{hidden})")
}

fn run(args: Args) -> Result<bool, String> {
    if args.files.iter().chain(&args.exclude).filter(|f| *f == "-").count() > 1 {
        return Err("- (standard input) may be given once".into());
    }
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    if args.text {
        let [f] = args.files.as_slice() else { cli::usage_error("--text takes one file") };
        return match copycheck::input::load(&read(f)?) {
            Ok(l) => {
                writeln!(out, "{}", l.text).map_err(|e| e.to_string())?;
                if let Some(u) = l.unread {
                    eprintln!("copycheck: {f}: {u}");
                }
                Ok(true)
            }
            Err(e) => {
                eprintln!("copycheck: {f}: {}", e.message_ko());
                Ok(false)
            }
        };
    }
    let (files, exclude) = (expand(&args.files)?, expand(&args.exclude)?);
    let load = |f: &Found| f.files.iter().map(|f| read(f)).collect::<Result<Vec<_>, _>>();
    let (bytes, ex) = (load(&files)?, load(&exclude)?);
    fn inputs<'a>(f: &Found, bytes: &'a [Vec<u8>]) -> Vec<Input<'a>> {
        let links = f.links.iter().map(|l| Input::failed(l, LoadError::Link));
        f.files.iter().zip(bytes).map(|(f, b)| Input::new(f, b)).chain(links).collect()
    }
    let c = check(&inputs(&files, &bytes), &inputs(&exclude, &ex), &args.opts);
    if c.docs.len() + c.skipped.len() < 2 {
        cli::usage_error(format!("need at least two assignment files, got {}", c.docs.len() + c.skipped.len()));
    }
    if let Some(path) = &args.xlsx {
        std::fs::write(path, xlsx::workbook(&c)).map_err(|e| format!("{path}: {e}"))?;
    }
    if args.json {
        writeln!(out, "{}", json::line(&c, &args.files, false)).map_err(|e| e.to_string())?;
    } else {
        text_report(&c, &mut out).map_err(|e| e.to_string())?;
    }
    Ok(c.ok())
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let mut args = match parse(cli::args().skip(1).collect()) {
        Ok(a) => a,
        Err(e) => cli::usage_error(e),
    };
    if args.files.is_empty() {
        args.files = cli::operands_or_lines(Vec::new(), USAGE);
    }
    if args.files.is_empty() {
        cli::usage_error("no assignment files");
    }
    match run(args) {
        Ok(true) => ExitCode::from(0),
        Ok(false) => ExitCode::from(1),
        Err(e) => cli::fatal(e),
    }
}
