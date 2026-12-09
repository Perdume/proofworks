//! `photofit`: ID-photo specs, metadata removal without re-encoding, DPI, ZIP.
//! Resizing and JPEG encoding are done by the browser page (apps/photofit).
use std::process::ExitCode;

use photofit::json::{self, Json};

const USAGE: &str = "사진 용량·규격 맞추기 (photofit)

  photofit specs                        규격 목록 (픽셀, cm, DPI, 얼굴 안내선, 출처)
  photofit plan SPEC [--kb N]           규격 하나의 목표 (JSON)
  photofit plan custom --cm 3.5x4.5 [--dpi 300] [--kb N]
  photofit plan custom --px 600x600 [--dpi 300] [--kb N]
  photofit inspect FILE [--json]        위치정보·촬영정보·크기·방향·DPI
  photofit clean FILE [-o OUT] [--all] [--dpi N]
                                        화질 그대로(재인코딩 없이) 위치정보만 지우기;
                                        --all은 촬영 기기·날짜까지 지우고 방향만 남김
  photofit zip OUT FILE...              여러 사진을 ZIP 하나로 (한글 이름 그대로)

SPEC: passport(여권) idcard(주민등록증) driver(운전면허증) foreign(외국인등록증)
      half(반명함판) card(명함판) usvisa(미국 비자) original(크기 그대로)
크기 맞추기와 JPEG 저장은 브라우저 화면(photofit.html)이 합니다.";

fn read(p: &str) -> Result<Vec<u8>, String> {
    std::fs::read(p).map_err(|e| format!("{p}: {e}"))
}

fn write(p: &str, d: &[u8]) -> Result<(), String> {
    std::fs::write(p, d).map_err(|e| format!("{p}: {e}"))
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

fn checked(o: photofit::Output) -> Result<photofit::Output, String> {
    if o.is_error() {
        let m = json::parse(&o.meta).ok();
        let msg = m.as_ref().and_then(|m| m.get("message")).and_then(Json::as_str).unwrap_or(&o.meta);
        return Err(msg.to_string());
    }
    Ok(o)
}

fn pair(s: &str) -> Result<(f64, f64), String> {
    let (a, b) = s.split_once(['x', 'X', '×', '*']).ok_or(format!("{s}: 가로x세로로 적어 주세요"))?;
    let p = |t: &str| t.trim().parse::<f64>().map_err(|_| format!("{s}: 숫자가 아니에요"));
    Ok((p(a)?, p(b)?))
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        println!("{USAGE}");
        return Ok(());
    };
    let rest = &args[1..];
    let flag = |f: &str| rest.iter().any(|a| a == f);
    let val = |f: &str| rest.iter().position(|a| a == f).and_then(|i| rest.get(i + 1)).cloned();
    let positional: Vec<&String> = {
        let mut v = Vec::new();
        let mut i = 0;
        while i < rest.len() {
            if matches!(rest[i].as_str(), "-o" | "--kb" | "--dpi" | "--cm" | "--px") {
                i += 2;
                continue;
            }
            if !rest[i].starts_with("--") {
                v.push(&rest[i]);
            }
            i += 1;
        }
        v
    };
    match cmd.as_str() {
        "-h" | "--help" => println!("{USAGE}"),
        "specs" => {
            let o = photofit::run("specs", &[], b"{}");
            if flag("--json") {
                println!("{}", o.meta);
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
        }
        "plan" => {
            let spec = positional.first().map(|s| s.as_str()).unwrap_or("passport");
            let mut p: Vec<(&str, Json)> = vec![("spec", Json::Str(spec.into()))];
            if let Some(k) = val("--kb") {
                p.push(("kb", Json::Num(k.parse().map_err(|_| "--kb: 숫자가 아니에요")?)));
            }
            if let Some(d) = val("--dpi") {
                p.push(("dpi", Json::Num(d.parse().map_err(|_| "--dpi: 숫자가 아니에요")?)));
            }
            for (f, unit) in [("--cm", "cm"), ("--px", "px")] {
                if let Some(v) = val(f) {
                    let (w, h) = pair(&v)?;
                    p.push(("unit", Json::Str(unit.into())));
                    p.push(("w", Json::Num(w)));
                    p.push(("h", Json::Num(h)));
                }
            }
            println!("{}", checked(photofit::run("plan", &[], &opts(&p)))?.meta);
        }
        "inspect" => {
            let f = positional.first().ok_or(USAGE)?;
            let o = checked(photofit::inspect(&read(f)?))?;
            if flag("--json") {
                println!("{}", o.meta);
                return Ok(());
            }
            let m = json::parse(&o.meta).map_err(|e| e.to_string())?;
            let s = m.get("summary").ok_or("no summary")?;
            let b = |k: &str| s.get(k).and_then(Json::as_bool).unwrap_or(false);
            let n = |k: &str| s.get(k).and_then(Json::as_f64).map(|x| x.to_string()).unwrap_or("-".into());
            println!("형식\t{}", s.get("format").and_then(Json::as_str).unwrap_or("?"));
            println!("크기\t{}×{}", n("width"), n("height"));
            println!("방향\t{}", n("orientation"));
            println!("DPI\t{}", n("dpi"));
            println!("위치정보\t{}", if b("gps") { "있음" } else { "없음" });
            println!("촬영 정보(EXIF)\t{}", if b("exif") { "있음" } else { "없음" });
            println!("편집 정보(XMP)\t{}", if b("xmp") { "있음" } else { "없음" });
            println!("사진 뒤 데이터\t{}", if b("trailer") { "있음" } else { "없음" });
            println!("정보 바이트\t{}", n("meta_bytes"));
            if b("heic") {
                println!("\n{}", photofit::HEIC_HELP);
            }
        }
        "clean" => {
            let f = positional.first().ok_or(USAGE)?;
            let mut p: Vec<(&str, Json)> =
                vec![("mode", Json::Str(if flag("--all") { "all" } else { "location" }.into()))];
            if let Some(d) = val("--dpi") {
                p.push(("dpi", Json::Num(d.parse().map_err(|_| "--dpi: 숫자가 아니에요")?)));
            }
            let o = checked(photofit::run("clean", &read(f)?, &opts(&p)))?;
            let out = val("-o").unwrap_or_else(|| {
                let (stem, ext) = f.rsplit_once('.').unwrap_or((f, "jpg"));
                format!("{stem}_정리.{ext}")
            });
            write(&out, &o.data)?;
            let m = json::parse(&o.meta).map_err(|e| e.to_string())?;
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
                return Err("확인 실패".into());
            }
        }
        "zip" => {
            let out = positional.first().ok_or(USAGE)?;
            let mut data = Vec::new();
            let mut list = String::from("{\"files\":[");
            for (i, f) in positional[1..].iter().enumerate() {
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
            let o = checked(photofit::run("zip", &data, list.as_bytes()))?;
            write(out, &o.data)?;
            eprintln!("{out}: {}", o.meta);
        }
        _ => return Err(format!("모르는 명령 {cmd}\n\n{USAGE}")),
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("photofit: {e}");
            ExitCode::FAILURE
        }
    }
}
