//! `hwp5read`: 한글 .hwp(HWP 5.0) 문서의 본문·표를 글자나 JSON으로 꺼낸다.

#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

use std::io::Write;
use std::process::ExitCode;

use hwp5read::{Error, Options, PuaTable, open_bytes_with, plain, to_json};

const HELP: &str = "hwp5read - 한글 .hwp(HWP 5.0) 문서의 본문·표 읽기

사용법:
  hwp5read [--info] [--pua-table 표.tbl] [파일.hwp | -]
  hwp5read --json [--pua-table 표.tbl] [파일.hwp ...]

  (기본)        본문을 글자로: 문단마다 한 줄, 표는 칸 사이 탭, 번호·글머리표 포함
  --json        파일마다 JSON 한 줄(CLI.md): input, ok, findings(경고), 그 뒤에
                판·통계·문단·표·각주·머리말·그림 참조·글자 모양. 읽지 못하면 ok false와 error
  --info        판, 구역 수, 문단·표·그림 수와 경고만
  --pua-table   옛한글(한컴 사용자 정의 영역 글자)을 첫가끝 자모로 바꿀 표 파일
                (한 줄에 'U+F53A U+1112 U+119E U+11AB' 꼴). 없으면 그대로 두고 경고.

파일을 주지 않거나 '-'이면 표준 입력을 읽습니다(터미널이면 이 안내만 보여 줌).
경고(옛한글, 옮기지 않은 수식·OLE 등)는 표준 오류로 나옵니다(--json이면 findings에만).

종료 코드: 0 읽음, 1 읽을 수 없음(한글 5.0 문서가 아니거나 손상), 2 사용법·입출력 오류,
           3 암호·배포용·보안(DRM) 문서(한글에서 제한을 푼 뒤 다시 저장해야 함).
";

fn main() -> ExitCode {
    cli::std_flags(HELP);
    let mut mode = "text";
    let mut table: Option<String> = None;
    let mut files: Vec<String> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--" => {
                files.extend(args.by_ref());
                break;
            }
            "--json" => mode = "json",
            "--info" => mode = "info",
            "--text" => mode = "text",
            "--pua-table" => match args.next() {
                Some(v) => table = Some(v),
                None => cli::usage_error("--pua-table needs a file"),
            },
            _ if a.starts_with('-') && a != "-" => cli::usage_error(format_args!("unknown option '{a}'")),
            _ => files.push(a),
        }
    }
    if files.len() > 1 && mode != "json" {
        cli::usage_error("one file at a time (several only with --json)");
    }
    let mut opts = Options::default();
    if let Some(t) = table {
        let text = std::fs::read_to_string(&t).unwrap_or_else(|e| cli::fatal(format_args!("{t}: {e}")));
        match PuaTable::parse(&text) {
            Ok(tb) => opts.pua = Some(tb),
            Err(lines) => cli::usage_error(format_args!("{t}: 읽을 수 없는 줄 {:?}", &lines[..lines.len().min(10)])),
        }
    }
    if files.is_empty() {
        files.push("-".into());
    }
    let mut out = std::io::stdout().lock();
    let mut worst = 0u8;
    for path in &files {
        let data = if path == "-" {
            cli::read_stdin(HELP)
        } else {
            std::fs::read(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")))
        };
        let r = match open_bytes_with(&data, &opts) {
            Ok(doc) => {
                let r = match mode {
                    "json" => {
                        let findings: Vec<String> = doc
                            .warnings
                            .iter()
                            .map(|w| {
                                cli::finding_with(
                                    &format!("{}/{}", cli::NAME, w.code.replace('_', "-")),
                                    severity(w.code),
                                    &w.message,
                                    &format!("\"count\":{}", w.count),
                                )
                            })
                            .collect();
                        writeln!(out, "{}", cli::json_line(path, true, &findings, &to_json(&doc)))
                    }
                    "info" => {
                        let v = doc.info.version;
                        let s = doc.stats;
                        writeln!(
                            out,
                            "판 {}.{}.{}.{}, 압축 {}, 구역 {}\n문단 {}, 표 {}, 그림 {}, 각주·미주 {}, 머리말·꼬리말 {}, 글상자 {}, 옮기지 않은 개체 {}",
                            v[0],
                            v[1],
                            v[2],
                            v[3],
                            if doc.info.compressed { "예" } else { "아니오" },
                            doc.info.sections,
                            s.paragraphs,
                            s.tables,
                            s.images,
                            s.notes,
                            s.headers_footers,
                            s.text_boxes,
                            s.skipped
                        )
                    }
                    _ => write!(out, "{}", plain(&doc)),
                };
                if mode != "json" {
                    for w in &doc.warnings {
                        eprintln!("{}: 경고: {}", cli::NAME, w.message);
                    }
                }
                r
            }
            Err(e) => {
                eprintln!("{}: {path}: {}", cli::NAME, e.message());
                worst = worst.max(match e {
                    Error::Encrypted | Error::Distribution | Error::Drm => 3,
                    _ => 1,
                });
                if mode == "json" {
                    let report = format!("{{\"error\":{}}}", cli::json_str(&e.message()));
                    writeln!(out, "{}", cli::json_line(path, false, &[], &report))
                } else {
                    Ok(())
                }
            }
        };
        if let Err(e) = r.and_then(|_| out.flush()) {
            if e.kind() == std::io::ErrorKind::BrokenPipe {
                break;
            }
            cli::fatal(format_args!("cannot write: {e}"));
        }
    }
    ExitCode::from(worst)
}

/// Severity of a warning code in `--json` findings.
fn severity(code: &str) -> &'static str {
    match code {
        "pua" | "pua_mapped" => "low",
        "damaged" | "missing_section" => "high",
        _ => "medium",
    }
}
