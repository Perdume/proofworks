//! `vidshrink`: plan and check making a phone video smaller.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::process::ExitCode;

use vidshrink::plan::{self, Goal, MB, Quality, Res};
use vidshrink::{Inspected, Source};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "vidshrink - 동영상 용량 줄이기: plan and check making a phone video smaller

usage:
  vidshrink info FILE... [--json]
  vidshrink plan FILE [--size MB | --quality high|medium|low]
                 [--res auto|original|1080|720|480] [--mute] [--json]
  vidshrink check ORIGINAL RESULT [--size MB] [--json]

The re-encoding itself runs in a browser (WebCodecs H.264) in the offline web
app apps/vidshrink; this tool shows what it will do and checks what it made.

info   what an MP4 / MOV file holds: video codec, size, rotation, frame rate
       (variable or not), length, bitrate, and the sound the app copies as it is.
plan   the encoder settings for a size limit (--size 10 = at most 10,000,000
       bytes: 1 MB is counted as 1,000,000 bytes so the result also fits sites
       that mean 1,048,576) or a quality step (--quality, default medium):
       resolution, video bitrate after the sound's share and the index, H.264
       codec strings, expected size. --res picks the resolution (by the short
       side); auto lets the plan choose. --mute leaves the sound out.
check  a result against its original: H.264 video with every frame, the
       rotation kept, the same length within one frame, the sound's samples
       byte for byte, the index in front, and at most --size MB.

  --json      one JSON line per input: input, ok, findings, then the report
              (check: input is the two files)
  -h, --help     this text;  -V, --version  the version

exit status: 0 ok; 1 info: a file is not a video vidshrink can read; plan: the
limit is too small for this video (the message says how small it can get);
check: the result breaks a promise above; 2 usage error or a file that cannot
be read.
";

struct FileSrc(std::cell::RefCell<File>, u64);

impl Source for FileSrc {
    fn size(&self) -> u64 {
        self.1
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
        let mut f = self.0.borrow_mut();
        offset.checked_add(buf.len() as u64).is_some_and(|e| e <= self.1)
            && f.seek(SeekFrom::Start(offset)).is_ok()
            && f.read_exact(buf).is_ok()
    }
}

fn open(path: &str) -> FileSrc {
    match File::open(path).and_then(|f| f.metadata().map(|m| (f, m.len()))) {
        Ok((f, n)) => FileSrc(std::cell::RefCell::new(f), n),
        Err(e) => cli::fatal(format_args!("{path}: {e}")),
    }
}

fn parse_size(v: Option<&String>) -> u64 {
    match v.and_then(|s| s.parse::<f64>().ok()).filter(|x| x.is_finite() && *x > 0.0 && *x < 1e7) {
        Some(x) => (x * MB as f64).round() as u64,
        None => cli::usage_error("--size needs a number of megabytes (for example 10 or 24.5)"),
    }
}

fn mb(b: u64) -> String {
    let m = b as f64 / MB as f64;
    if m < 1.0 { format!("{m:.3} MB") } else { format!("{m:.1} MB") }
}

fn summary(i: &Inspected) -> String {
    let mut s = format!("{:.1} s", i.duration_us as f64 / 1e6);
    match &i.video {
        Some(v) => {
            let (w, h) = v.display();
            s += &format!(", {} {}×{}", v.codec, w, h);
            if v.rotation != 0 {
                s += &format!(" (stored {}×{}, turned {}°)", v.width, v.height, v.rotation);
            }
            s += &format!(", {:.2} fps{}", v.fps, if v.vfr { " variable" } else { "" });
            let rate = if v.duration_us() > 0 { v.bytes as f64 * 8.0 / v.duration_us() as f64 } else { 0.0 };
            s += &format!(", {rate:.2} Mb/s");
        }
        None => s += ", no video",
    }
    match &i.audio {
        Some(a) => s += &format!(", sound {} {} Hz {} ch", a.codec, a.sample_rate, a.channels),
        None => s += ", no sound",
    }
    s + &format!(", {} bytes", i.size)
}

fn note_findings(i: &Inspected) -> Vec<String> {
    let mut f = Vec::new();
    if i.video.is_none() {
        f.push(cli::finding_json("vidshrink/no-video", "high", "the file has no video track"));
    }
    if let Some(v) = &i.video {
        if v.family == "hevc" {
            let msg = "HEVC (H.265): many browsers cannot decode it; on an iPhone, Settings > Camera > Formats > Most Compatible records H.264";
            f.push(cli::finding_json("vidshrink/hevc", "medium", msg));
        } else if v.family == "other" {
            f.push(cli::finding_json(
                "vidshrink/old-codec",
                "medium",
                &format!("{}: browsers do not decode this video format", v.codec),
            ));
        }
    }
    for n in &i.notes {
        let (sev, msg) = match *n {
            "past_end" => ("medium", "the file is cut off: frames at the end are missing"),
            "audio_not_copyable" => ("medium", "the sound cannot be copied into MP4 and is left out"),
            "audio_uncommon" => {
                ("low", "the sound is neither AAC nor Opus: copied as it is, some players may not play it")
            }
            "several_video" => ("low", "more than one video track: the first is used"),
            "several_audio" => ("low", "more than one sound track: AAC first, then Opus, is copied"),
            _ => continue,
        };
        f.push(cli::finding_json(&format!("vidshrink/{}", n.replace('_', "-")), sev, msg));
    }
    f
}

fn run() -> Result<(), u8> {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { cli::usage_error("give a command: info, plan or check") };
    let mut json = false;
    let mut size = None;
    let mut quality = None;
    let mut res = Res::Auto;
    let mut mute = false;
    let mut ops = Vec::new();
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => {
                ops.extend(it.by_ref().cloned());
            }
            "--json" => json = true,
            "--mute" => mute = true,
            "--size" => size = Some(parse_size(it.next())),
            "--quality" => {
                quality = match it.next().map(String::as_str).and_then(Quality::parse) {
                    Some(q) => Some(q),
                    None => cli::usage_error("--quality is high, medium or low"),
                }
            }
            "--res" => {
                res = match it.next().and_then(|s| Res::parse(s)) {
                    Some(r) => r,
                    None => cli::usage_error("--res is auto, original or a short side such as 720"),
                }
            }
            _ => {
                cli::reject_option(a);
                ops.push(a.clone());
            }
        }
    }
    match cmd.as_str() {
        "info" => {
            if ops.is_empty() {
                cli::usage_error("info needs at least one file");
            }
            let mut bad = false;
            for f in &ops {
                let src = open(f);
                match vidshrink::inspect(&src) {
                    Ok(i) => {
                        let findings = note_findings(&i);
                        let ok = i.video.is_some();
                        bad |= !ok;
                        if json {
                            println!("{}", cli::json_line(f, ok, &findings, &i.to_json()));
                        } else {
                            println!("{f}: {}", summary(&i));
                        }
                    }
                    Err(e) => {
                        bad = true;
                        let msg = vidshrink::json::parse(&e.meta)
                            .ok()
                            .and_then(|j| j.get("message").and_then(|m| m.as_str().map(str::to_string)))
                            .unwrap_or_default();
                        if json {
                            println!(
                                "{{\"input\":{},\"ok\":false,\"findings\":[],\"error\":{}}}",
                                cli::json_str(f),
                                cli::json_str(&msg)
                            );
                        } else {
                            eprintln!("{}: {f}: {msg}", cli::NAME);
                        }
                    }
                }
            }
            if bad { Err(1) } else { Ok(()) }
        }
        "plan" => {
            let [f] = ops.as_slice() else { cli::usage_error("plan needs one file") };
            if size.is_some() && quality.is_some() {
                cli::usage_error("give --size or --quality, not both");
            }
            let src = open(f);
            let i = match vidshrink::inspect(&src) {
                Ok(i) => i,
                Err(e) => {
                    eprintln!("{}: {f}: {}", cli::NAME, e.meta);
                    return Err(1);
                }
            };
            let Some(facts) = i.facts() else {
                eprintln!("{}: {f}: the file has no video track", cli::NAME);
                return Err(1);
            };
            let goal = match size {
                Some(b) => Goal::Size(b),
                None => Goal::Quality(quality.unwrap_or(Quality::Medium)),
            };
            let p = plan::plan(&facts, goal, res, mute, 1.0);
            let mut findings = Vec::new();
            match p.verdict {
                plan::Verdict::TooSmall { min_bytes } => findings.push(cli::finding_json(
                    "vidshrink/too-small",
                    "high",
                    &format!(
                        "too small for this video at {}p: try {} or more, a lower resolution, or no sound",
                        p.short,
                        mb(min_bytes)
                    ),
                )),
                plan::Verdict::AlreadySmall => findings.push(cli::finding_json(
                    "vidshrink/already-small",
                    "low",
                    "the original already fits: nothing to do",
                )),
                plan::Verdict::LowGain => findings.push(cli::finding_json(
                    "vidshrink/low-gain",
                    "low",
                    "this quality step barely shrinks the file (the original is already lean)",
                )),
                plan::Verdict::Ok => {}
            }
            let ok = !matches!(p.verdict, plan::Verdict::TooSmall { .. });
            if json {
                println!("{}", cli::json_line(f, ok, &findings, &vidshrink::plan_json(&p)));
            } else {
                println!(
                    "{f}: {}×{} H.264{} at {:.0} kb/s{}, about {} (from {}); try {}",
                    p.width,
                    p.height,
                    if facts.width.min(facts.height) == p.short { " (original size)" } else { "" },
                    p.bitrate as f64 / 1000.0,
                    if mute { ", no sound" } else { "" },
                    mb(p.estimate),
                    mb(i.size),
                    p.codecs.join(" / ")
                );
                if let plan::Verdict::TooSmall { min_bytes } = p.verdict {
                    println!("  too small: {} or more works at {}p", mb(min_bytes), p.short);
                } else if p.verdict == plan::Verdict::AlreadySmall {
                    println!("  the original already fits");
                }
            }
            if ok { Ok(()) } else { Err(1) }
        }
        "check" => {
            let [a, b] = ops.as_slice() else { cli::usage_error("check needs ORIGINAL and RESULT") };
            let (sa, sb) = (open(a), open(b));
            match vidshrink::check::check(&sa, &sb, size) {
                Ok(r) => {
                    if json {
                        let found: Vec<String> =
                            r.findings.iter().map(|x| cli::finding_json(x.rule, x.severity, &x.message)).collect();
                        println!("{}", cli::json_line_all(&[a.clone(), b.clone()], r.ok, &found, &r.facts));
                    } else {
                        for x in &r.findings {
                            println!("{}: {}", x.severity, x.message);
                        }
                        println!("{}", if r.ok { "ok" } else { "not ok" });
                    }
                    if r.ok { Ok(()) } else { Err(1) }
                }
                Err(e) => {
                    if json {
                        let ins = [a.clone(), b.clone()];
                        let f = [cli::finding_json("vidshrink/unreadable", "high", &e.to_string())];
                        println!("{}", cli::json_line_all(&ins, false, &f, "{}"));
                    } else {
                        eprintln!("{}: {e}", cli::NAME);
                    }
                    Err(1)
                }
            }
        }
        other => cli::usage_error(format_args!("unknown command '{other}'")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(c) => ExitCode::from(c),
    }
}
