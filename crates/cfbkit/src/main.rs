//! `cfbkit`: MS 복합 문서(CFB) 안의 스트림을 보고, 꺼내고, 다시 묶는다.

#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

use std::io::Write;
use std::path::{Path, PathBuf};

use cfbkit::{Builder, Cfb, Kind};

const HELP: &str = "cfbkit - MS 복합 문서(CFB) 그릇 읽기·쓰기
  옛 엑셀 .xls, 옛 워드 .doc, 파워포인트 .ppt, 암호 걸린 오피스 파일, 한글 .hwp가 쓰는 그릇입니다.

사용법:
  cfbkit [list] [--json] [파일 ...]   스트림 경로와 크기 (기본 명령). 파일이 없거나 '-'이면 표준 입력
  cfbkit cat 파일 경로                스트림 하나의 바이트를 표준 출력으로
  cfbkit extract 파일 폴더            스트림은 파일로, 저장소는 폴더로 풀기
  cfbkit pack 폴더 출력파일           폴더를 복합 문서로 묶기 (extract의 반대, 버전 3)
  cfbkit rewrite 파일 출력파일        읽고 다시 쓰기: 같은 입력이면 언제나 같은 바이트

  --json   list 결과를 파일마다 JSON 한 줄로
           {\"input\",\"ok\",\"findings\",\"version\",\"sector_size\",\"streams\":[{\"path\",\"size\"}],\"storages\"}

경로는 저장소 이름을 '/'로 잇습니다. 이름 속 제어 문자는 \\x05처럼 적습니다
(예: cfbkit cat 문서.xls '\\x05SummaryInformation').
extract·pack의 파일 이름에서는 제어 문자와 % < > : \" \\ | ? * 를 %05처럼 적습니다.
손상된 스트림은 list에 '(손상: 이유)'로 표시되고 cat·extract·rewrite는 거부합니다.

종료 코드: 0 성공, 1 복합 문서가 아니거나 손상됨(손상된 스트림이 하나라도 있으면 list도 1),
           2 사용법·입출력 오류.
";

fn main() {
    cli::std_flags(HELP);
    let (flags, ops) = cli::flags_and_operands(&["--json"]);
    let json = !flags.is_empty();
    let (cmd, rest) = match ops.first().map(String::as_str) {
        Some(c @ ("list" | "cat" | "extract" | "pack" | "rewrite")) => (c.to_string(), ops[1..].to_vec()),
        _ => ("list".to_string(), ops),
    };
    if json && cmd != "list" {
        cli::usage_error("--json goes with list only");
    }
    let code = match cmd.as_str() {
        "list" => list(&rest, json),
        "cat" => {
            let [file, path] = two(&rest, "cat needs a file and a stream path");
            cat(file, path)
        }
        "extract" => {
            let [file, dir] = two(&rest, "extract needs a file and a folder");
            extract(file, Path::new(dir))
        }
        "pack" => {
            let [dir, out] = two(&rest, "pack needs a folder and an output file");
            pack(Path::new(dir), out)
        }
        _ => {
            let [file, out] = two(&rest, "rewrite needs a file and an output file");
            rewrite(file, out)
        }
    };
    std::process::exit(code);
}

fn two<'a>(rest: &'a [String], msg: &str) -> [&'a str; 2] {
    match rest {
        [a, b] => [a.as_str(), b.as_str()],
        _ => cli::usage_error(msg),
    }
}

fn load(file: &str) -> Vec<u8> {
    if file == "-" {
        return cli::read_stdin(HELP);
    }
    std::fs::read(file).unwrap_or_else(|e| cli::fatal(format_args!("{file}: {e}")))
}

fn save(file: &str, bytes: &[u8]) {
    let r = if file == "-" { std::io::stdout().lock().write_all(bytes) } else { std::fs::write(file, bytes) };
    r.unwrap_or_else(|e| cli::fatal(format_args!("{file}: {e}")));
}

/// A stream path with control characters, DEL and backslash written as `\xNN`.
fn show(path: &str) -> String {
    let mut o = String::with_capacity(path.len());
    for c in path.chars() {
        if (c as u32) < 0x20 || c == '\u{7f}' || c == '\\' {
            o.push_str(&format!("\\x{:02x}", c as u32));
        } else {
            o.push(c);
        }
    }
    o
}

/// The inverse of [`show`]: `\xNN` becomes that character, `\\` a backslash.
fn unshow(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.peek() {
            Some('\\') => {
                it.next();
                o.push('\\');
            }
            Some('x') | Some('X') => {
                let mut look = it.clone();
                look.next();
                let h: String = look.by_ref().take(2).collect();
                match u8::from_str_radix(&h, 16) {
                    Ok(v) if h.len() == 2 => {
                        o.push(v as char);
                        it = look;
                    }
                    _ => o.push('\\'),
                }
            }
            _ => o.push('\\'),
        }
    }
    o
}

fn list(files: &[String], json: bool) -> i32 {
    let files: Vec<String> = if files.is_empty() { vec!["-".to_string()] } else { files.to_vec() };
    let mut code = 0;
    let mut out = std::io::stdout().lock();
    for f in &files {
        let data = load(f);
        let cfb = match Cfb::open(&data) {
            Ok(c) => c,
            Err(e) => {
                code = 1;
                if json {
                    let report = format!("{{\"error\":{}}}", cli::json_str(&e.to_string()));
                    let _ = writeln!(out, "{}", cli::json_line(f, false, &[], &report));
                } else {
                    eprintln!("cfbkit: {f}: {e}");
                }
                continue;
            }
        };
        let mut findings = Vec::new();
        let (mut streams, mut storages) = (Vec::new(), Vec::new());
        if !json && files.len() > 1 {
            let _ = writeln!(out, "{f}:");
        }
        for (i, e) in cfb.entries().iter().enumerate() {
            let path = cfb.path(i);
            match e.kind() {
                Kind::Root => {}
                Kind::Storage => storages.push(cli::json_str(&path)),
                Kind::Stream => {
                    let mut s = format!("{{\"path\":{},\"size\":{}", cli::json_str(&path), e.size());
                    if let Some(d) = e.damage() {
                        s.push_str(&format!(",\"damage\":{}", cli::json_str(&d.to_string())));
                        findings.push(cli::finding_with(
                            "cfbkit/damaged-stream",
                            "high",
                            &format!("{}: {d}", show(&path)),
                            &format!("\"path\":{}", cli::json_str(&path)),
                        ));
                    }
                    s.push('}');
                    streams.push(s);
                    if !json {
                        let note = e.damage().map(|d| format!("\t(손상: {d})")).unwrap_or_default();
                        let _ = writeln!(out, "{}\t{}{note}", e.size(), show(&path));
                    }
                }
            }
        }
        if !findings.is_empty() {
            code = 1;
        }
        if json {
            let report = format!(
                "{{\"version\":{},\"sector_size\":{},\"streams\":[{}],\"storages\":[{}]}}",
                cfb.version(),
                cfb.sector_size(),
                streams.join(","),
                storages.join(",")
            );
            let _ = writeln!(out, "{}", cli::json_line(f, findings.is_empty(), &findings, &report));
        }
    }
    code
}

fn open_or_exit<'a>(file: &str, data: &'a [u8]) -> Cfb<'a> {
    Cfb::open(data).unwrap_or_else(|e| {
        eprintln!("cfbkit: {file}: {e}");
        std::process::exit(1)
    })
}

fn cat(file: &str, path: &str) -> i32 {
    let data = load(file);
    let cfb = open_or_exit(file, &data);
    match cfb.read(&unshow(path)) {
        Ok(bytes) => {
            save("-", &bytes);
            0
        }
        Err(e) => {
            eprintln!("cfbkit: {file}: {}: {e}", show(&unshow(path)));
            1
        }
    }
}

/// A name as a file name: control characters, DEL and `% < > : " \ | ? *` as `%XX`.
fn to_file_name(name: &str) -> String {
    let mut o = String::with_capacity(name.len());
    for c in name.chars() {
        if (c as u32) < 0x20 || c == '\u{7f}' || "%<>:\"\\|?*/".contains(c) {
            o.push_str(&format!("%{:02X}", c as u32));
        } else {
            o.push(c);
        }
    }
    o
}

fn from_file_name(name: &str) -> String {
    let b = name.as_bytes();
    let mut o: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = |c: u8| (c as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                o.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        o.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&o).into_owned()
}

fn extract(file: &str, dir: &Path) -> i32 {
    let data = load(file);
    let cfb = open_or_exit(file, &data);
    let mut files: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut dirs: Vec<PathBuf> = vec![dir.to_path_buf()];
    for (i, e) in cfb.entries().iter().enumerate() {
        let path = cfb.path(i);
        let mut p = dir.to_path_buf();
        if !path.is_empty() {
            for c in path.split('/') {
                p.push(to_file_name(c));
            }
        }
        match e.kind() {
            Kind::Root => {}
            Kind::Storage => dirs.push(p),
            Kind::Stream => match cfb.read_entry(i) {
                Ok(b) => files.push((p, b)),
                Err(err) => {
                    eprintln!("cfbkit: {file}: {}: {err}", show(&path));
                    return 1;
                }
            },
        }
    }
    for d in &dirs {
        std::fs::create_dir_all(d).unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", d.display())));
    }
    for (p, b) in &files {
        std::fs::write(p, b).unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", p.display())));
    }
    0
}

fn pack(dir: &Path, out: &str) -> i32 {
    if !dir.is_dir() {
        cli::fatal(format_args!("{}: not a folder", dir.display()));
    }
    let mut streams: Vec<(String, Vec<u8>)> = Vec::new();
    let mut storages: Vec<String> = Vec::new();
    let mut todo: Vec<(PathBuf, String)> = vec![(dir.to_path_buf(), String::new())];
    while let Some((d, prefix)) = todo.pop() {
        let rd = std::fs::read_dir(&d).unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", d.display())));
        for ent in rd {
            let ent = ent.unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", d.display())));
            let fname = ent.file_name();
            let Some(fname) = fname.to_str() else {
                cli::fatal(format_args!("{}: a file name is not UTF-8", d.display()));
            };
            let path = format!("{prefix}{}", from_file_name(fname));
            let p = ent.path();
            if p.is_dir() {
                storages.push(path.clone());
                todo.push((p, format!("{path}/")));
            } else {
                let b = std::fs::read(&p).unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", p.display())));
                streams.push((path, b));
            }
        }
    }
    let mut b = Builder::new();
    for s in &storages {
        b.storage(s);
    }
    for (p, d) in &streams {
        b.stream(p, d);
    }
    match b.finish() {
        Ok(bytes) => {
            save(out, &bytes);
            0
        }
        Err(e) => {
            eprintln!("cfbkit: {}: {e}", dir.display());
            1
        }
    }
}

fn rewrite(file: &str, out: &str) -> i32 {
    let data = load(file);
    match cfbkit::rewrite(&data) {
        Ok(bytes) => {
            save(out, &bytes);
            0
        }
        Err(e) => {
            eprintln!("cfbkit: {file}: {e}");
            1
        }
    }
}
