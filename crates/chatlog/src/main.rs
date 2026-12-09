//! `chatlog 대화.txt`: a KakaoTalk chat export as a table, counts and an
//! evidence document.
use chatlog::{
    ExportOptions, Filter, Kind, MaskOptions, at_text, date_text, evidence_html, evidence_xlsx, filter_text, load, load_json, parse_date,
    query_json, select, sha256, stats, table_tsv, words,
};
use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "사용법: chatlog 대화.txt [선택]

카카오톡 '대화 내보내기' 파일(.txt, .csv, 휴대폰이 만든 .zip)을 읽어
요약을 보여 주고, 거른 대화를 증거 문서(인쇄용 HTML, 엑셀)로 저장합니다.
파일 대신 '-'를 주거나 파이프로 넘기면 표준입력을 읽습니다.

  --list               거른 메시지를 TSV로 출력
                       (원본 줄, 끝 줄, 날짜, 시각, 보낸 사람, 종류, 확인, 내용)
  --stats              사람별·날짜별 메시지 수 출력
  --json               JSON 한 줄: input, ok, findings(확인이 필요한 메시지 등), 그 뒤에
                       파일 정보, 사람, 거른 결과
  --person 이름        이 사람의 메시지만 (여러 번 줄 수 있음)
  --from 날짜          이날부터 (2024-01-31)
  --to 날짜            이날까지
  --find 낱말          낱말이 모두 든 메시지만 (\"두 낱말\"처럼 묶을 수 있음)
  --kind 종류[,종류]   text, photo, video, voice, file, emoticon, deleted, system
  --doubt              붙여 넣은 대화일 수 있어 확인이 필요한 메시지만
  --context N          찾은 메시지 앞뒤 N건도 함께 (최대 50)
  --hide 이름          증거 문서에서 이 사람 이름 가리기 (여러 번)
  --hide-numbers       전화번호·주민등록번호·이메일·계좌번호도 가리기
  --html 파일          증거 문서(인쇄용 HTML) 저장
  --xlsx 파일          증거 문서(엑셀 .xlsx) 저장
  --now 시각           증거 문서의 '만든 시각' (기본: 지금, UTC)
  -h, --help           이 도움말
  -V, --version        판 번호

종료 코드: 0 성공, 1 카카오톡 대화 내보내기 파일이 아님, 2 사용 오류나 입출력 오류";

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("chatlog: {msg}");
    eprintln!("Try 'chatlog --help'.");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let before_dashes = args.iter().take_while(|a| *a != "--");
    for a in before_dashes {
        if a == "-h" || a == "--help" {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        if a == "-V" || a == "--version" {
            println!("chatlog {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
    }
    match real(&args) {
        Ok(code) => code,
        Err(Usage(m)) => usage_error(&m),
        Err(Io(m)) => {
            eprintln!("chatlog: {m}");
            ExitCode::from(2)
        }
    }
}

enum Fail {
    Usage(String),
    Io(String),
}
use Fail::{Io, Usage};

/// Unix seconds → `YYYY-MM-DD HH:MM:SS (UTC)`.
fn utc_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // civil from days (H. Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} (UTC)", rem / 3600, rem / 60 % 60, rem % 60)
}

fn real(args: &[String]) -> Result<ExitCode, Fail> {
    let mut file: Option<String> = None;
    let mut f = Filter::default();
    let mut mask = MaskOptions { given: true, ..MaskOptions::default() };
    let (mut list, mut show_stats, mut json) = (false, false, false);
    let (mut html, mut xlsx, mut now) = (None::<String>, None::<String>, None::<String>);
    let mut i = 0;
    let mut dashes = false;
    while i < args.len() {
        let a = args[i].as_str();
        let mut value = |what: &str| -> Result<String, Fail> {
            i += 1;
            args.get(i).cloned().ok_or_else(|| Usage(format!("{what} 뒤에 값을 주세요")))
        };
        match a {
            _ if dashes => {
                if file.replace(a.to_string()).is_some() {
                    return Err(Usage("파일은 하나만 주세요".into()));
                }
            }
            "--" => dashes = true,
            "--list" => list = true,
            "--stats" => show_stats = true,
            "--json" => json = true,
            "--doubt" => f.doubt_only = true,
            "--hide-numbers" => mask.pii = true,
            "--person" => f.people.push(value("--person")?),
            "--hide" => mask.people.push(value("--hide")?),
            "--from" => f.from = Some(parse_date(&value("--from")?).ok_or_else(|| Usage("--from: 날짜는 2024-01-31 모양으로".into()))?),
            "--to" => f.to = Some(parse_date(&value("--to")?).ok_or_else(|| Usage("--to: 날짜는 2024-01-31 모양으로".into()))?),
            "--find" => f.words.extend(words(&value("--find")?)),
            "--kind" => {
                for k in value("--kind")?.split(',') {
                    f.kinds.push(Kind::from_id(k.trim()).ok_or_else(|| Usage(format!("--kind: 모르는 종류 '{}'", k.trim())))?);
                }
            }
            "--context" => {
                f.context =
                    value("--context")?.parse::<usize>().map_err(|_| Usage("--context 뒤에는 0 이상의 수를 주세요".into()))?.min(50);
            }
            "--html" => html = Some(value("--html")?),
            "--xlsx" => xlsx = Some(value("--xlsx")?),
            "--now" => now = Some(value("--now")?),
            "-" => {
                if file.replace(a.to_string()).is_some() {
                    return Err(Usage("파일은 하나만 주세요".into()));
                }
            }
            _ if a.starts_with('-') => return Err(Usage(format!("unknown option '{a}'"))),
            _ => {
                if file.replace(a.to_string()).is_some() {
                    return Err(Usage("파일은 하나만 주세요".into()));
                }
            }
        }
        i += 1;
    }
    let stdin = std::io::stdin();
    let (bytes, name) = match file.as_deref() {
        Some("-") | None => {
            if file.is_none() && stdin.is_terminal() {
                eprintln!("{USAGE}");
                return Ok(ExitCode::from(2));
            }
            let mut b = Vec::new();
            stdin.lock().read_to_end(&mut b).map_err(|e| Io(format!("표준입력을 읽지 못했어요: {e}")))?;
            (b, String::new())
        }
        Some(p) => {
            let b = std::fs::read(p).map_err(|e| Io(format!("{p}: {e}")))?;
            let n = std::path::Path::new(p).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            (b, n)
        }
    };
    if bytes.is_empty() && file.is_none() {
        return Err(Usage("입력이 비어 있어요".into()));
    }
    let input = file.as_deref().unwrap_or("-");
    let l = match load(&bytes, &name) {
        Ok(l) => l,
        Err(p) => {
            if json {
                // Not a chat export is a line too (CLI.md), still exit 1.
                let f = cli::finding_json("chatlog/not-a-chat-export", "high", &p.message);
                let report = format!("{{\"error\":{}}}", cli::json_str(&p.message));
                println!("{}", cli::json_line(input, false, &[f], &report));
            }
            eprintln!("chatlog: {}", p.message);
            return Ok(ExitCode::from(1));
        }
    };
    let e = ExportOptions { filter: f, mask, now: now.unwrap_or_else(utc_now) };
    let sel = select(&l, &e.filter);
    let mut out = std::io::stdout().lock();
    let w = |out: &mut std::io::StdoutLock<'_>, s: &str| out.write_all(s.as_bytes()).map_err(|e| Io(e.to_string()));
    if json {
        let q = query_json(&l, &e.filter, &e.mask, 0, usize::MAX);
        let report = format!("{{\"load\":{},\"query\":{q}}}", load_json(&l));
        let doubt = sel.hits.iter().filter(|&&i| l.chat.messages[i].doubt.is_some()).count();
        let unparsed = l.chat.unparsed.len();
        let mut found = Vec::new();
        if doubt > 0 {
            let msg = format!("붙여 넣은 대화일 수 있어 확인이 필요한 메시지 {doubt}건 (--doubt로 보기)");
            found.push(cli::finding_with("chatlog/doubt", "medium", &msg, &format!("\"count\":{doubt}")));
        }
        if unparsed > 0 {
            let msg = format!("메시지로 읽지 못한 줄 {unparsed}개");
            found.push(cli::finding_with("chatlog/unparsed-lines", "low", &msg, &format!("\"count\":{unparsed}")));
        }
        w(&mut out, &format!("{}\n", cli::json_line(input, true, &found, &report)))?;
    } else if list {
        w(&mut out, &table_tsv(&l, &sel, &chatlog::Masker::new(&e.mask, &l.names())))?;
    } else if show_stats {
        let st = stats(&l, sel.hits.iter().copied());
        w(&mut out, "사람별\n")?;
        for (n, c, ch) in &st.people {
            w(&mut out, &format!("  {n}\t{c}건\t{ch}자\n"))?;
        }
        w(&mut out, "날짜별\n")?;
        for (d, c) in &st.days {
            w(&mut out, &format!("  {}\t{c}건\n", date_text(*d)))?;
        }
    } else {
        let c = &l.chat;
        let st = stats(&l, 0..c.messages.len());
        let mut s = String::new();
        s.push_str(&format!("파일: {} ({} 바이트)\n", if l.name.is_empty() { "(표준입력)" } else { &l.name }, l.size));
        s.push_str(&format!("SHA-256: {}\n", sha256::hex(&l.sha256)));
        if let Some((n, size, h)) = &l.inner {
            s.push_str(&format!("압축 안의 대화 파일: {n} ({size} 바이트), SHA-256 {}\n", sha256::hex(h)));
        }
        s.push_str(&format!("형식: {} ({})\n", c.format.label_ko(), l.encoding()));
        if let Some(r) = &c.room {
            s.push_str(&format!("대화방: {r}\n"));
        }
        if let Some((a, b)) = st.span {
            s.push_str(&format!("기간: {} ~ {}\n", at_text(a), at_text(b)));
        }
        s.push_str(&format!("메시지: {}건 (알림 줄 포함), {}명\n", c.messages.len(), l.people.len()));
        s.push_str(&format!("확인이 필요한 메시지(붙여 넣은 대화일 수 있음): {}건\n", c.doubtful()));
        if !c.unparsed.is_empty() {
            s.push_str(&format!("읽지 못한 줄: {}줄\n", c.unparsed.len()));
        }
        let mk = chatlog::Masker::new(&e.mask, &l.names());
        s.push_str(&format!("거른 조건: {} → {}건\n", filter_text(&e.filter, &mk), sel.hits.len()));
        w(&mut out, &s)?;
    }
    if let Some(p) = html {
        std::fs::write(&p, evidence_html(&l, &sel, &e)).map_err(|err| Io(format!("{p}: {err}")))?;
    }
    if let Some(p) = xlsx {
        std::fs::write(&p, evidence_xlsx(&l, &sel, &e)).map_err(|err| Io(format!("{p}: {err}")))?;
    }
    Ok(ExitCode::SUCCESS)
}
