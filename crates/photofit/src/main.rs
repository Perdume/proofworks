//! `photofit` command line (CLI.md): ID-photo specs and targets, metadata
//! removal without re-encoding, DPI, ZIP. Resizing and JPEG encoding are done
//! by the browser page (apps/photofit).
use std::path::Path;
use std::process::ExitCode;

use photofit::json::{self, Json};

// a byte-for-byte copy of scripts/cli_std.rs (scripts/cli-sync.sh): not reformatted here
#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "photofit: 사진 용량·규격 맞추기 (증명사진 규격, 화질 그대로 위치정보 지우기, DPI, ZIP)

사용법:
  photofit specs [--json]               규격 목록 (픽셀, cm, DPI, 얼굴 안내선, 출처)
  photofit plan SPEC [--kb N] [--json]  규격 하나의 목표 픽셀·DPI·용량
  photofit plan custom --cm 3.5x4.5 [--dpi 300] [--kb N] [--json]
  photofit plan custom --px 600x600 [--dpi 300] [--kb N] [--json]
  photofit inspect [--json] FILE...     위치정보·촬영정보·크기·방향·DPI
  photofit clean FILE [-o OUT] [--all] [--dpi N]
                                        화질 그대로(재인코딩 없이) 위치정보만 지우기;
                                        --all은 촬영 기기·날짜까지 지우고 방향만 남김.
                                        OUT 기본값은 <이름>_정리.<확장자>
  photofit zip OUT FILE...              여러 사진을 ZIP 하나로 (한글 이름 그대로)
  photofit -h | --help                  이 도움말
  photofit -V | --version               버전

SPEC: passport(여권) idcard(주민등록증) driver(운전면허증) foreign(외국인등록증)
      half(반명함판) card(명함판) usvisa(미국 비자) original(크기 그대로)
크기 맞추기와 JPEG 저장은 브라우저 화면(photofit.html)이 합니다.

--json은 입력마다 한 줄(JSON Lines, CLI.md)이고 input, ok, findings 뒤에 보고서 필드가 온다.
inspect는 읽을 수 있는 사진이면 ok이고, 위치정보(photofit/gps), 브라우저가 못 여는 형식
(photofit/heic, photofit/browser), 촬영 정보(photofit/exif), 사진 뒤 데이터(photofit/trailer)를
finding으로 알린다. specs --json은 입력이 없으므로 규격 목록 객체 하나다.

종료 코드: 0 성공, 1 읽을 수 없는 사진·없는 규격·맞출 수 없는 크기·지운 뒤 확인 실패,
          2 사용 오류 또는 입출력 오류(파일 없음)";

/// A failed command: exit 1 (the input was rejected) or 2 (I/O).
struct Fail(u8, String);

fn reject(msg: impl Into<String>) -> Fail {
    Fail(1, msg.into())
}

fn io(msg: impl Into<String>) -> Fail {
    Fail(2, msg.into())
}

/// A subcommand's arguments: the flags it knows, the options that take a
/// value (`--kb 200` or `--kb=200`), and operands. `--` ends the options;
/// any other option is a usage error.
#[derive(Default)]
struct Args {
    flags: Vec<String>,
    vals: Vec<(String, String)>,
    ops: Vec<String>,
}

impl Args {
    fn parse(rest: &[String], flags: &[&str], vals: &[&str]) -> Args {
        let mut a = Args::default();
        let mut it = rest.iter();
        while let Some(x) = it.next() {
            if x == "--" {
                a.ops.extend(it.by_ref().cloned());
                break;
            }
            if flags.contains(&x.as_str()) {
                a.flags.push(x.clone());
                continue;
            }
            if let Some((k, v)) = x.split_once('=').filter(|(k, _)| vals.contains(k)) {
                a.vals.push((k.into(), v.into()));
                continue;
            }
            if vals.contains(&x.as_str()) {
                match it.next() {
                    Some(v) => a.vals.push((x.clone(), v.clone())),
                    None => cli::usage_error(format_args!("'{x}' 뒤에 값을 적어 주세요")),
                }
                continue;
            }
            if x.len() > 1 && x.starts_with('-') {
                cli::usage_error(format_args!("unknown option '{x}'"));
            }
            a.ops.push(x.clone());
        }
        a
    }

    fn flag(&self, f: &str) -> bool {
        self.flags.iter().any(|x| x == f)
    }

    fn val(&self, k: &str) -> Option<&str> {
        self.vals.iter().rev().find(|(x, _)| x == k).map(|(_, v)| v.as_str())
    }

    fn num(&self, k: &str) -> Option<f64> {
        let v = self.val(k)?;
        match v.trim().parse::<f64>() {
            Ok(n) if n.is_finite() => Some(n),
            _ => cli::usage_error(format_args!("{k} {v}: 숫자가 아니에요")),
        }
    }
}

fn read(p: &str) -> Result<Vec<u8>, Fail> {
    std::fs::read(p).map_err(|e| io(format!("{p}: {e}")))
}

fn write(p: &str, d: &[u8]) -> Result<(), Fail> {
    std::fs::write(p, d).map_err(|e| io(format!("{p}: {e}")))
}

fn opts(pairs: &[(&str, Json)]) -> Vec<u8> {
    let mut s = String::from("{");
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        json::push_str(&mut s, k);
        s.push(':');
        match v {
            Json::Str(x) => json::push_str(&mut s, x),
            Json::Num(n) => s.push_str(&format!("{n}")),
            Json::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
            _ => s.push_str("null"),
        }
    }
    s.push('}');
    s.into_bytes()
}

/// The engine's Korean sentence when `o` is an error.
fn engine_message(o: &photofit::Output) -> Option<String> {
    if !o.is_error() {
        return None;
    }
    let m = json::parse(&o.meta).ok();
    Some(m.as_ref().and_then(|m| m.get("message")).and_then(Json::as_str).unwrap_or(&o.meta).to_string())
}

fn pair(s: &str) -> (f64, f64) {
    let Some((a, b)) = s.split_once(['x', 'X', '×', '*']) else {
        cli::usage_error(format_args!("{s}: 가로x세로로 적어 주세요 (예: 3.5x4.5)"))
    };
    let p = |t: &str| match t.trim().parse::<f64>() {
        Ok(n) if n.is_finite() => n,
        _ => cli::usage_error(format_args!("{s}: 숫자가 아니에요")),
    };
    (p(a), p(b))
}

fn cm(mm10: usize) -> String {
    photofit::specs::cm_text(mm10 as u32)
}

fn specs(rest: &[String]) -> Result<(), Fail> {
    let a = Args::parse(rest, &["--json"], &[]);
    if let Some(x) = a.ops.first() {
        cli::usage_error(format_args!("specs는 인자를 받지 않아요: '{x}'"));
    }
    if a.flag("--json") {
        println!("{}", photofit::run("specs", &[], b"{}").meta);
        return Ok(());
    }
    println!("id\t이름\t크기\t픽셀\tDPI\t용량 기본\t머리(정수리~턱)\t출처");
    for s in photofit::specs::all() {
        let head = match s.guide {
            Some(g) => format!(
                "{}~{}mm ({})",
                photofit::specs::cm_text(g.head_min * 10),
                photofit::specs::cm_text(g.head_max * 10),
                if g.kind == "official" { "규정" } else { "참고" }
            ),
            None => "-".into(),
        };
        println!(
            "{}\t{}\t{}×{}cm\t{}×{}\t{}\t{}KB\t{}\t{}",
            s.id,
            s.name,
            photofit::specs::cm_text(s.w_mm10),
            photofit::specs::cm_text(s.h_mm10),
            s.w,
            s.h,
            s.dpi,
            s.kb,
            head,
            s.source
        );
    }
    Ok(())
}

fn plan(rest: &[String]) -> Result<(), Fail> {
    let a = Args::parse(rest, &["--json"], &["--kb", "--dpi", "--cm", "--px"]);
    let [spec] = &a.ops[..] else {
        cli::usage_error(if a.ops.is_empty() {
            "규격(SPEC)을 적어 주세요"
        } else {
            "규격은 하나만 적어 주세요"
        })
    };
    let mut p: Vec<(&str, Json)> = vec![("spec", Json::Str(spec.clone()))];
    if let Some(k) = a.num("--kb") {
        p.push(("kb", Json::Num(k)));
    }
    if let Some(d) = a.num("--dpi") {
        p.push(("dpi", Json::Num(d)));
    }
    if a.val("--cm").is_some() && a.val("--px").is_some() {
        cli::usage_error("--cm과 --px 중 하나만 적어 주세요");
    }
    for (f, unit) in [("--cm", "cm"), ("--px", "px")] {
        if let Some(v) = a.val(f) {
            let (w, h) = pair(v);
            p.push(("unit", Json::Str(unit.into())));
            p.push(("w", Json::Num(w)));
            p.push(("h", Json::Num(h)));
        }
    }
    let o = photofit::run("plan", &[], &opts(&p));
    let json = a.flag("--json");
    if let Some(msg) = engine_message(&o) {
        if json {
            println!("{}", cli::json_line(spec, false, &[], &format!("{{\"error\":{}}}", cli::json_str(&msg))));
        }
        return Err(reject(msg));
    }
    if json {
        println!("{}", cli::json_line(spec, true, &[], &o.meta));
        return Ok(());
    }
    let t = json::parse(&o.meta).map_err(|e| io(e.to_string()))?;
    let s = |k: &str| t.get(k).and_then(Json::as_str).unwrap_or("").to_string();
    let n = |k: &str| t.get(k).and_then(Json::as_usize).unwrap_or(0);
    println!("규격\t{} ({})", s("name"), s("id"));
    if n("w") == 0 {
        println!("픽셀\t원본 그대로 (용량에 못 맞추면 조금씩 줄임)");
    } else {
        if !s("cm").is_empty() {
            println!("크기\t{}cm", s("cm"));
        }
        println!("픽셀\t{}×{}", n("w"), n("h"));
    }
    if n("dpi") > 0 {
        println!("DPI\t{}", n("dpi"));
    }
    match n("limit") {
        0 => println!("용량\t제한 없음"),
        l => println!("용량\t{}KB 이하 ({l}바이트)", n("kb")),
    }
    if let Some(g) = t.get("guide").filter(|g| !matches!(g, Json::Null)) {
        let mm = |k: &str| g.get(k).and_then(Json::as_usize).unwrap_or(0);
        let kind = if g.get("kind").and_then(Json::as_str) == Some("official") { "규정" } else { "참고" };
        println!("머리\t정수리~턱 {}~{}cm ({kind})", cm(mm("head_min_mm10")), cm(mm("head_max_mm10")));
    }
    if !s("rule").is_empty() {
        println!("규칙\t{}", s("rule"));
    }
    if !s("source").is_empty() {
        println!("출처\t{}", s("source"));
    }
    Ok(())
}

/// What `inspect` points out about a readable photo.
fn findings(s: &Json) -> Vec<String> {
    let b = |k: &str| s.get(k).and_then(Json::as_bool).unwrap_or(false);
    let mut f = Vec::new();
    if b("gps") {
        f.push(cli::finding_json(
            "photofit/gps",
            "medium",
            "위치정보(GPS)가 들어 있어요. photofit clean으로 화질 그대로 지울 수 있어요.",
        ));
    }
    if b("heic") {
        f.push(cli::finding_json("photofit/heic", "medium", photofit::HEIC_HELP));
    } else if !b("browser") {
        f.push(cli::finding_json("photofit/browser", "medium", "대부분의 브라우저가 열지 못하는 형식이에요."));
    }
    if b("exif") {
        f.push(cli::finding_json("photofit/exif", "low", "촬영 정보(기기·날짜 등 EXIF)가 들어 있어요."));
    }
    if b("trailer") {
        f.push(cli::finding_json("photofit/trailer", "low", "사진 뒤에 붙은 데이터(모션 포토 동영상 등)가 있어요."));
    }
    f
}

fn inspect_one(path: &str, json: bool, header: bool) -> Result<(), Fail> {
    let line = |ok: bool, msg: &str| {
        if json {
            println!("{}", cli::json_line(path, ok, &[], &format!("{{\"error\":{}}}", cli::json_str(msg))));
        }
    };
    let d = match read(path) {
        Ok(d) => d,
        Err(Fail(c, m)) => {
            line(false, &m);
            return Err(Fail(c, m));
        }
    };
    let o = photofit::inspect(&d);
    if let Some(msg) = engine_message(&o) {
        line(false, &msg);
        return Err(reject(format!("{path}: {msg}")));
    }
    let m = json::parse(&o.meta).map_err(|e| io(e.to_string()))?;
    let s = m.get("summary").ok_or_else(|| io("no summary"))?;
    if json {
        println!("{}", cli::json_line(path, true, &findings(s), &o.meta));
        return Ok(());
    }
    let b = |k: &str| s.get(k).and_then(Json::as_bool).unwrap_or(false);
    let n = |k: &str| s.get(k).and_then(Json::as_f64).map(|x| x.to_string()).unwrap_or("-".into());
    let yes = |k: &str| if b(k) { "있음" } else { "없음" };
    if header {
        println!("== {path}");
    }
    println!("형식\t{}", s.get("format").and_then(Json::as_str).unwrap_or("?"));
    println!("크기\t{}×{}", n("width"), n("height"));
    println!("방향\t{}", n("orientation"));
    println!("DPI\t{}", n("dpi"));
    println!("위치정보\t{}", yes("gps"));
    println!("촬영 정보(EXIF)\t{}", yes("exif"));
    println!("편집 정보(XMP)\t{}", yes("xmp"));
    println!("사진 뒤 데이터\t{}", yes("trailer"));
    println!("정보 바이트\t{}", n("meta_bytes"));
    if b("heic") {
        println!("\n{}", photofit::HEIC_HELP);
    }
    Ok(())
}

/// Every file is reported; the exit code is the worst one (2 over 1).
fn inspect(rest: &[String]) -> Result<(), Fail> {
    let a = Args::parse(rest, &["--json"], &[]);
    if a.ops.is_empty() {
        cli::usage_error("사진 파일을 적어 주세요");
    }
    let mut worst: Option<Fail> = None;
    for (i, path) in a.ops.iter().enumerate() {
        if i > 0 && !a.flag("--json") {
            println!();
        }
        if let Err(f) = inspect_one(path, a.flag("--json"), a.ops.len() > 1) {
            eprintln!("{}: {}", cli::tool(), f.1);
            if worst.as_ref().is_none_or(|w| f.0 > w.0) {
                worst = Some(f);
            }
        }
    }
    match worst {
        // Each message is already on stderr.
        Some(Fail(c, _)) => Err(Fail(c, String::new())),
        None => Ok(()),
    }
}

/// `<dir>/<stem>_정리.<ext>` next to the input.
fn clean_name(input: &str) -> String {
    let p = Path::new(input);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "사진".into());
    let ext = p.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "jpg".into());
    p.with_file_name(format!("{stem}_정리.{ext}")).to_string_lossy().into_owned()
}

fn clean(rest: &[String]) -> Result<(), Fail> {
    let a = Args::parse(rest, &["--all"], &["-o", "--dpi"]);
    let [f] = &a.ops[..] else {
        cli::usage_error(if a.ops.is_empty() {
            "사진 파일을 적어 주세요"
        } else {
            "사진은 하나만 적어 주세요"
        })
    };
    let mut p: Vec<(&str, Json)> = vec![("mode", Json::Str(if a.flag("--all") { "all" } else { "location" }.into()))];
    if let Some(d) = a.num("--dpi") {
        p.push(("dpi", Json::Num(d)));
    }
    let o = photofit::run("clean", &read(f)?, &opts(&p));
    if let Some(msg) = engine_message(&o) {
        return Err(reject(format!("{f}: {msg}")));
    }
    let out = a.val("-o").map(str::to_string).unwrap_or_else(|| clean_name(f));
    write(&out, &o.data)?;
    let m = json::parse(&o.meta).map_err(|e| io(e.to_string()))?;
    let gps = m.get("after").and_then(|a| a.get("gps")).and_then(Json::as_bool).unwrap_or(true);
    let same = m.get("pixels_same").and_then(Json::as_bool).unwrap_or(false);
    eprintln!(
        "{out}: {} → {} 바이트, 위치정보 {}, 그림 데이터 {}",
        m.get("size_before").and_then(Json::as_usize).unwrap_or(0),
        o.data.len(),
        if gps { "남음" } else { "없음" },
        if same { "원본과 같음" } else { "달라짐" }
    );
    if gps || !same {
        return Err(reject(format!("{out}: 확인 실패")));
    }
    Ok(())
}

fn zip(rest: &[String]) -> Result<(), Fail> {
    let a = Args::parse(rest, &[], &[]);
    let [out, files @ ..] = &a.ops[..] else { cli::usage_error("ZIP 파일 이름과 사진을 적어 주세요") };
    if files.is_empty() {
        cli::usage_error("ZIP에 넣을 사진을 적어 주세요");
    }
    let mut data = Vec::new();
    let mut list = String::from("{\"files\":[");
    for (i, f) in files.iter().enumerate() {
        let d = read(f)?;
        if i > 0 {
            list.push(',');
        }
        list.push('[');
        json::push_str(&mut list, f);
        list.push_str(&format!(",{}]", d.len()));
        data.extend_from_slice(&d);
    }
    list.push_str("]}");
    let o = photofit::run("zip", &data, list.as_bytes());
    if let Some(msg) = engine_message(&o) {
        return Err(reject(msg));
    }
    write(out, &o.data)?;
    eprintln!("{out}: {}", o.meta);
    Ok(())
}

fn run(args: &[String]) -> Result<(), Fail> {
    let Some(cmd) = args.first() else {
        // Nothing to do: the usage on stderr, exit 2 (CLI.md).
        eprintln!("{USAGE}");
        std::process::exit(cli::EXIT_USAGE);
    };
    let rest = &args[1..];
    match cmd.as_str() {
        "specs" => specs(rest),
        "plan" => plan(rest),
        "inspect" => inspect(rest),
        "clean" => clean(rest),
        "zip" => zip(rest),
        s if s.starts_with('-') => cli::usage_error(format_args!("unknown option '{s}'")),
        s => cli::usage_error(format_args!("모르는 명령 '{s}'")),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail(code, msg)) => {
            if !msg.is_empty() {
                eprintln!("{}: {msg}", cli::tool());
            }
            ExitCode::from(code)
        }
    }
}
