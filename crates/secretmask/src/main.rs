//! `secretmask`: hide secrets in a log or config before sharing it, check files
//! for secrets in CI and pre-commit, and put the originals back.
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use secretmask::engine::{self, Mode, Verdict};
use secretmask::json::push_str;
use secretmask::{Item, ItemKind, Map, verdict_id, verdict_ko};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "secretmask - 비밀 가리개: mask API keys, tokens, passwords and private keys

usage:
  secretmask [FILE] [-o OUT] [--mode partial|full|token] [--map MAP] [--mask-invalid] [--pii] [--json]
  secretmask --restore MAP [FILE] [-o OUT]
  secretmask --check [--fail-on valid|unverifiable|any] [--json] PATH...

Masks API keys, tokens, passwords and private keys in FILE (standard input
when absent or `-`) and writes the result to OUT (standard output):

  secretmask < app.log > safe.log

--mode partial   keep the provider prefix and the last 4 characters (default)
--mode full      [GITHUB_TOKEN]
--mode token     [GITHUB_TOKEN_1], reversible with the map; needs --map MAP,
                 which it writes (an existing map is continued). --map alone
                 means --mode token. Keep the map private: it holds the secrets.
--restore MAP    put the originals back into a reply that has tokens
--mask-invalid   also mask documentation examples and edited values (shown,
                 not masked, by default: their checksum or structure is wrong)
--pii            also mask Korean personal data (phone, e-mail, 주민번호, …)
--json           machine-readable output

--check reports every secret in the files (directories are walked; .git,
node_modules and target are skipped, binary files too) without printing the
secrets, and exits 1 when one is real-form or cannot be verified, so a commit
or a CI job stops; examples and edited values do not fail it.
--fail-on valid  fail only on checksum- or structure-verified secrets
--fail-on any    fail on examples too
-h, --help       print this help
-V, --version    print the version

exit status: 0 done (or no secret), 1 --check found one, 2 usage or I/O error.";

struct Args {
    files: Vec<String>,
    out: Option<String>,
    mode: Option<Mode>,
    map: Option<String>,
    restore: Option<String>,
    check: bool,
    fail_on: &'static str,
    json: bool,
    mask_invalid: bool,
    pii: bool,
}

fn parse() -> Result<Option<Args>, String> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut a = Args {
        files: Vec::new(),
        out: None,
        mode: None,
        map: None,
        restore: None,
        check: false,
        fail_on: "unverifiable",
        json: false,
        mask_invalid: false,
        pii: false,
    };
    let mut i = 0;
    while i < argv.len() {
        let s = argv[i].as_str();
        let mut val = || {
            i += 1;
            argv.get(i).cloned().ok_or(format!("{s} needs a value"))
        };
        match s {
            "-h" | "--help" => return Ok(None),
            "-o" | "--out" => a.out = Some(val()?),
            "--mode" => {
                let v = val()?;
                a.mode = Some(
                    Mode::from_id(&v).ok_or(format!("--mode {v}: use partial, full or token"))?,
                );
            }
            "--map" => a.map = Some(val()?),
            "--restore" => a.restore = Some(val()?),
            "--check" => a.check = true,
            "--fail-on" => {
                a.fail_on = match val()?.as_str() {
                    "valid" => "valid",
                    "unverifiable" => "unverifiable",
                    "any" => "any",
                    v => return Err(format!("--fail-on {v}: use valid, unverifiable or any")),
                }
            }
            "--json" => a.json = true,
            "--mask-invalid" => a.mask_invalid = true,
            "--pii" => a.pii = true,
            "--" => {
                a.files.extend(argv[i + 1..].iter().cloned());
                break;
            }
            _ if s.starts_with('-') && s != "-" => {
                return Err(format!("unknown option {s} (see --help)"));
            }
            _ => a.files.push(s.to_string()),
        }
        i += 1;
    }
    Ok(Some(a))
}

fn read_input(file: Option<&String>) -> Result<Vec<u8>, String> {
    match file.map(String::as_str) {
        None | Some("-") => {
            cli::stdin_or_usage(USAGE);
            let mut v = Vec::new();
            std::io::stdin()
                .read_to_end(&mut v)
                .map_err(|e| format!("standard input: {e}"))?;
            Ok(v)
        }
        Some(f) => std::fs::read(f).map_err(|e| format!("{f}: {e}")),
    }
}

fn write_output(out: Option<&String>, bytes: &[u8]) -> Result<(), String> {
    match out {
        Some(o) => std::fs::write(o, bytes).map_err(|e| format!("{o}: {e}")),
        None => {
            let mut w = std::io::stdout().lock();
            match w.write_all(bytes).and_then(|_| w.flush()) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        }
    }
}

/// The map holds the secrets: owner-only permissions where the system has them.
fn write_private(path: &str, text: &str) -> Result<(), String> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path).map_err(|e| format!("{path}: {e}"))?;
    f.write_all(text.as_bytes())
        .map_err(|e| format!("{path}: {e}"))
}

fn this_year() -> u16 {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (1970.0 + s as f64 / 31_556_952.0) as u16
}

/// 1-based line and column (in characters) of each start offset, in one pass.
fn positions(text: &str, starts: &[usize]) -> Vec<(usize, usize)> {
    let mut out = Vec::with_capacity(starts.len());
    let (mut line, mut line_start, mut pos) = (1, 0, 0);
    for &s in starts {
        for (k, c) in text[pos..s].char_indices() {
            if c == '\n' {
                line += 1;
                line_start = pos + k + 1;
            }
        }
        pos = s;
        out.push((line, text[line_start..s].chars().count() + 1));
    }
    out
}

/// A finding as shown in reports: never the secret itself.
fn preview(text: &str, it: &Item) -> String {
    match it.kind {
        ItemKind::Secret(k) => engine::partial(k, &text[it.span.clone()])
            .replace("\r\n", "\\n")
            .replace('\n', "\\n"),
        ItemKind::Pii(k) => {
            kpii::mask_one(k, &text[it.span.clone()], it.detail, kpii::Style::Partial)
        }
    }
}

fn item_json(
    out: &mut String,
    text: &str,
    it: &Item,
    line: usize,
    col: usize,
    masked: Option<bool>,
) {
    out.push_str(&format!(
        "{{\"line\":{line},\"col\":{col},\"start\":{},\"end\":{},\"kind\":",
        it.span.start, it.span.end
    ));
    push_str(out, &it.kind.id());
    out.push_str(",\"label\":");
    push_str(out, it.kind.label());
    out.push_str(",\"verdict\":");
    push_str(out, verdict_id(it.verdict));
    out.push_str(",\"why\":");
    push_str(out, &it.why);
    out.push_str(",\"preview\":");
    push_str(out, &preview(text, it));
    if let Some(m) = masked {
        out.push_str(&format!(",\"masked\":{m}"));
    }
    out.push('}');
}

/// One item as a `--json` finding (CLI.md): severity from the verdict, then
/// the item's own fields (no secret: the preview is masked).
fn finding(text: &str, it: &Item, line: usize, col: usize, masked: Option<bool>) -> String {
    let severity = match it.verdict {
        Some(Verdict::Valid) => "high",
        Some(Verdict::Unverifiable) => "medium",
        _ => "low",
    };
    let base = cli::finding_json(
        &format!("secretmask/{}", it.kind.id()),
        severity,
        &format!("{}: {}", it.kind.label(), it.why),
    );
    let mut fields = String::new();
    item_json(&mut fields, text, it, line, col, masked);
    format!("{},{}", &base[..base.len() - 1], &fields[1..])
}

fn fails(fail_on: &str, v: Option<Verdict>) -> bool {
    match v {
        None => false,
        Some(Verdict::Valid) => true,
        Some(Verdict::Unverifiable) => fail_on != "valid",
        Some(Verdict::Invalid) => fail_on == "any",
    }
}

fn walk(p: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let md = std::fs::metadata(p).map_err(|e| format!("{}: {e}", p.display()))?;
    if !md.is_dir() {
        out.push(p.to_path_buf());
        return Ok(());
    }
    let mut entries: Vec<PathBuf> = std::fs::read_dir(p)
        .map_err(|e| format!("{}: {e}", p.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for e in entries {
        let name = e
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if e.is_dir() && matches!(name.as_str(), ".git" | "node_modules" | "target") {
            continue;
        }
        walk(&e, out)?;
    }
    Ok(())
}

fn check(a: &Args) -> Result<bool, String> {
    if a.files.is_empty() {
        return Err("--check needs at least one PATH (`-` for standard input)".into());
    }
    let mut paths: Vec<(String, Option<PathBuf>)> = Vec::new();
    for f in &a.files {
        if f == "-" {
            paths.push(("-".into(), None));
        } else {
            let mut v = Vec::new();
            walk(Path::new(f), &mut v)?;
            paths.extend(v.into_iter().map(|p| (p.display().to_string(), Some(p))));
        }
    }
    let mut counts = [0usize; 3]; // valid, unverifiable, invalid
    let mut failed = false;
    let mut skipped = 0;
    let stdout = std::io::stdout();
    let mut w = std::io::BufWriter::new(stdout.lock());
    for (name, path) in &paths {
        let bytes = match path {
            None => read_input(None)?,
            Some(p) => std::fs::read(p).map_err(|e| format!("{name}: {e}"))?,
        };
        if bytes[..bytes.len().min(8000)].contains(&0) {
            skipped += 1;
            continue;
        }
        let s = secretmask::scan_bytes(&bytes, None);
        if s.items.is_empty() {
            continue;
        }
        let pos = positions(
            &s.text,
            &s.items.iter().map(|i| i.span.start).collect::<Vec<_>>(),
        );
        // --json: one line per file with secrets (CLI.md).
        let mut found = Vec::new();
        let mut file_failed = false;
        for (it, &(line, col)) in s.items.iter().zip(&pos) {
            match it.verdict {
                Some(Verdict::Valid) => counts[0] += 1,
                Some(Verdict::Unverifiable) => counts[1] += 1,
                _ => counts[2] += 1,
            }
            file_failed |= fails(a.fail_on, it.verdict);
            if a.json {
                found.push(finding(&s.text, it, line, col, None));
            } else {
                let r = writeln!(
                    w,
                    "{name}:{line}:{col}: {} {} {} ({})",
                    verdict_ko(it.verdict),
                    it.kind.label(),
                    preview(&s.text, it),
                    it.why
                );
                if r.is_err() {
                    return Ok(failed || file_failed);
                }
            }
        }
        failed |= file_failed;
        if a.json && writeln!(w, "{}", cli::json_line(name, !file_failed, &found, "{}")).is_err() {
            return Ok(failed);
        }
    }
    let _ = w.flush();
    let total = counts.iter().sum::<usize>();
    let skip = if skipped > 0 {
        format!(", 이진 파일 {skipped}개 건너뜀")
    } else {
        String::new()
    };
    if total == 0 {
        eprintln!(
            "secretmask: 파일 {}개에서 비밀을 찾지 못했어요{skip}",
            paths.len()
        );
    } else {
        eprintln!(
            "secretmask: 파일 {}개에서 진짜형 {}건, 검증 불가 {}건, 예시·변조 {}건{skip}{}",
            paths.len(),
            counts[0],
            counts[1],
            counts[2],
            if failed {
                " → 실패"
            } else {
                " → 통과 (실패 기준에 걸린 것 없음)"
            }
        );
    }
    Ok(failed)
}

fn mask(a: &Args) -> Result<(), String> {
    if a.files.len() > 1 {
        return Err("mask one FILE at a time (or use --check for many)".into());
    }
    let mode = match (a.mode, &a.map) {
        (Some(Mode::Token), None) => {
            return Err(
                "--mode token needs --map MAP (the map is written there; keep it private)".into(),
            );
        }
        (Some(m), Some(_)) if m != Mode::Token => return Err("--map is for --mode token".into()),
        (Some(m), _) => m,
        (None, Some(_)) => Mode::Token,
        (None, None) => Mode::Partial,
    };
    let input = read_input(a.files.first())?;
    let s = secretmask::scan_bytes(&input, a.pii.then(this_year));
    let chosen: Vec<Item> = s
        .items
        .iter()
        .filter(|i| a.mask_invalid || i.masked_by_default())
        .cloned()
        .collect();
    let base = match &a.map {
        Some(p) if Path::new(p).exists() => {
            let t = std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?;
            Map::from_json(&t).map_err(|e| format!("{p}: {e}"))?
        }
        _ => Map::default(),
    };
    let m = secretmask::mask_items(&s.text, &chosen, mode, &base)?;
    let mut body = Vec::with_capacity(m.text.len() + 3);
    if s.bom {
        body.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    body.extend_from_slice(m.text.as_bytes());
    if a.json {
        let pos = positions(
            &s.text,
            &s.items.iter().map(|i| i.span.start).collect::<Vec<_>>(),
        );
        // One line (CLI.md): the shared fields, then the masked text.
        let found: Vec<String> = s
            .items
            .iter()
            .zip(&pos)
            .map(|(it, &(line, col))| {
                finding(&s.text, it, line, col, Some(a.mask_invalid || it.masked_by_default()))
            })
            .collect();
        let mut report = String::from("{\"text\":");
        push_str(&mut report, &m.text);
        report.push_str(&format!(",\"masked\":{},\"mode\":\"{}\"}}", chosen.len(), mode.id()));
        let input = a.files.first().map_or("-", String::as_str);
        let line = cli::json_line(input, true, &found, &report) + "\n";
        write_output(a.out.as_ref(), line.as_bytes())?;
    } else {
        write_output(a.out.as_ref(), &body)?;
    }
    if let (Mode::Token, Some(p)) = (mode, &a.map) {
        write_private(p, &m.map.to_json())?;
    }
    let shown = s.items.len() - chosen.len();
    let mut msg = format!("secretmask: {}건을 가렸어요", chosen.len());
    if shown > 0 {
        msg.push_str(&format!(
            ". 예시·변조로 보이는 {shown}건은 그대로 두었어요 (--mask-invalid로 함께 가려요)"
        ));
    }
    if let (Mode::Token, Some(p)) = (mode, &a.map) {
        msg.push_str(&format!(
            ". 대응표: {p} ({}개, 외부에 보내지 마세요)",
            m.map.len()
        ));
    }
    if s.lossy > 0 {
        msg.push_str(&format!(
            ". UTF-8이 아닌 바이트 {}곳은 \u{FFFD}로 바꿨어요",
            s.lossy
        ));
    }
    eprintln!("{msg}");
    Ok(())
}

fn restore(a: &Args, map_path: &str) -> Result<(), String> {
    if a.files.len() > 1 {
        return Err("restore one FILE at a time".into());
    }
    let t = std::fs::read_to_string(map_path).map_err(|e| format!("{map_path}: {e}"))?;
    let map = Map::from_json(&t).map_err(|e| format!("{map_path}: {e}"))?;
    let input = read_input(a.files.first())?;
    let (text, bom, _) = secretmask::decode(&input);
    let r = secretmask::restore_text(&text, &map);
    let mut body = Vec::new();
    if bom {
        body.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    body.extend_from_slice(r.text.as_bytes());
    write_output(a.out.as_ref(), &body)?;
    let mut msg = format!("secretmask: {}곳을 원래 값으로 되돌렸어요", r.replaced);
    if r.unknown > 0 {
        msg.push_str(&format!(
            ". 대응표에 없는 표시 {}개는 그대로 두었어요",
            r.unknown
        ));
    }
    eprintln!("{msg}");
    Ok(())
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let a = match parse() {
        Ok(Some(a)) => a,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("secretmask: {e}");
            return ExitCode::from(2);
        }
    };
    let r = if a.check {
        check(&a).map(|failed| {
            if failed {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        })
    } else if let Some(m) = &a.restore {
        restore(&a, m).map(|()| ExitCode::SUCCESS)
    } else {
        mask(&a).map(|()| ExitCode::SUCCESS)
    };
    r.unwrap_or_else(|e| {
        eprintln!("secretmask: {e}");
        ExitCode::from(2)
    })
}
