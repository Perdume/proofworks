//! `hwp5read`: 한글 .hwp(HWP 5.0) 문서의 본문·표를 글자나 JSON으로 꺼낸다.

use std::io::Write;
use std::process::ExitCode;

use hwp5read::{Error, Options, PuaTable, open_bytes_with, plain, to_json};

const HELP: &str = "hwp5read - 한글 .hwp(HWP 5.0) 문서의 본문·표 읽기

사용법:
  hwp5read [--json | --info] [--pua-table 표.tbl] 파일.hwp

  (기본)        본문을 글자로: 문단마다 한 줄, 표는 칸 사이 탭, 번호·글머리표 포함
  --json        문단·표·각주·머리말·그림 참조·글자 모양을 JSON으로
  --info        판, 구역 수, 문단·표·그림 수와 경고만
  --pua-table   옛한글(한컴 사용자 정의 영역 글자)을 첫가끝 자모로 바꿀 표 파일
                (한 줄에 'U+F53A U+1112 U+119E U+11AB' 꼴). 없으면 그대로 두고 경고.

경고(옛한글, 옮기지 않은 수식·OLE 등)는 표준 오류로 나옵니다.
종료 코드: 0 읽음, 1 사용법·파일 오류, 2 손상·한글 문서 아님, 3 암호·배포용·보안 문서.";

fn main() -> ExitCode {
    let mut mode = "text";
    let mut table: Option<String> = None;
    let mut file: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("hwp5read {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--json" => mode = "json",
            "--info" => mode = "info",
            "--text" => mode = "text",
            "--pua-table" => match args.next() {
                Some(v) => table = Some(v),
                None => {
                    eprintln!("--pua-table 다음에 파일 이름이 필요합니다");
                    return ExitCode::from(1);
                }
            },
            _ if a.starts_with('-') && a != "-" => {
                eprintln!("알 수 없는 옵션: {a}\n\n{HELP}");
                return ExitCode::from(1);
            }
            _ => file = Some(a),
        }
    }
    let Some(path) = file else {
        eprintln!("{HELP}");
        return ExitCode::from(1);
    };
    let mut opts = Options::default();
    if let Some(t) = table {
        let text = match std::fs::read_to_string(&t) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{t}: {e}");
                return ExitCode::from(1);
            }
        };
        match PuaTable::parse(&text) {
            Ok(tb) => opts.pua = Some(tb),
            Err(lines) => {
                eprintln!("{t}: 읽을 수 없는 줄 {:?}", &lines[..lines.len().min(10)]);
                return ExitCode::from(1);
            }
        }
    }
    let data = if path == "-" {
        let mut v = Vec::new();
        if let Err(e) = std::io::Read::read_to_end(&mut std::io::stdin(), &mut v) {
            eprintln!("표준 입력: {e}");
            return ExitCode::from(1);
        }
        v
    } else {
        match std::fs::read(&path) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("{path}: {e}");
                return ExitCode::from(1);
            }
        }
    };
    let doc = match open_bytes_with(&data, &opts) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{path}: {}", e.message());
            let code = match e {
                Error::Encrypted | Error::Distribution | Error::Drm => 3,
                _ => 2,
            };
            return ExitCode::from(code);
        }
    };
    let mut out = std::io::stdout().lock();
    let r = match mode {
        "json" => writeln!(out, "{}", to_json(&doc)),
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
    if r.is_err() {
        return ExitCode::from(1);
    }
    for w in &doc.warnings {
        eprintln!("경고: {}", w.message);
    }
    ExitCode::SUCCESS
}
