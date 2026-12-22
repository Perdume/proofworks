//! `pwko` command line: password strength for Korean users.
use std::io::Write;
use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

use pwko::{Profile, Pwko, RULES, beolsik};

const USAGE: &str = "usage:
  pwko check [--json] [--min-score N] [--zxcvbn] [PASSWORD...]
  pwko decode [TEXT...]
  pwko encode [TEXT...]
  pwko rules

check   scores each PASSWORD from 0 to 4 the way zxcvbn does, with the
        patterns Korean passwords are made of: Hangul typed in English mode
        (dkssud = 안녕), Korean words and names in Hangul or romanized,
        birthdays (950315), phone and resident numbers, keyboard walks
        (1q2w3e4r, qwer1234). No list of leaked passwords is used: a common
        password can pass unless these patterns or one of 50 words people pick
        (password, admin, iloveyou) explain it. Without PASSWORD it reads one
        password per line of standard input (blank lines skipped, CR before LF
        dropped). A password on the command line stays in the shell history:
        prefer standard input (pwko check < list.txt). It prints the score,
        the guesses an attacker needs and each pattern found, in Korean;
        --json writes one JSON line per password (input, ok, findings, then
        score, guesses_log10, guesses, crack_times, warning, suggestions,
        sequence, chars, analyzed). --min-score N (0 to 4, default 3) is the
        score a password needs to pass. --zxcvbn searches zxcvbn's patterns
        only, with pwko's English lists (no password list, so a score can be
        higher than zxcvbn's). Only the first 100 characters are scored.
decode  prints what TEXT shows when typed with the keyboard in Hangul mode
        (2-beolsik, KS X 5002): dkssud -> 안녕. Without TEXT, each line of
        standard input.
encode  prints the keys that type TEXT in Hangul mode: 안녕 -> dkssud.
rules   lists every finding: rule, severity, meaning.

Exit status: 0 every password reaches --min-score (check), done (decode,
encode, rules); 1 a password scores below --min-score; 2 usage or I/O error.";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("a command is required: check, decode, encode or rules");
    };
    let rest = args[1..].to_vec();
    match cmd.as_str() {
        "check" => check(rest),
        "decode" | "encode" => {
            let texts = cli::operands_or_lines(cli::operands(rest), USAGE);
            let stdout = std::io::stdout();
            let mut out = stdout.lock();
            for t in texts {
                let r = if cmd == "decode" { beolsik::decode(&t) } else { beolsik::encode(&t) };
                let _ = writeln!(out, "{r}");
            }
            ExitCode::SUCCESS
        }
        "rules" => {
            if let Some(a) = cli::operands(rest).first() {
                cli::usage_error(format_args!("rules takes no arguments ('{a}')"));
            }
            for (rule, sev, about) in RULES {
                println!("{sev}\t{rule}\t{about}");
            }
            ExitCode::SUCCESS
        }
        other => {
            cli::reject_option(other);
            cli::usage_error(format_args!("unknown command '{other}'"))
        }
    }
}

const SCORE_NAMES: [&str; 5] = ["아주 약함", "약함", "보통", "강함", "아주 강함"];

fn check(args: Vec<String>) -> ExitCode {
    let mut json = false;
    let mut min_score = 3u8;
    let mut profile = Profile::Korean;
    let mut passwords = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => json = true,
            "--zxcvbn" => profile = Profile::Zxcvbn,
            "--min-score" => {
                let v = it.next().unwrap_or_else(|| cli::usage_error("--min-score needs a value from 0 to 4"));
                min_score = match v.parse::<u8>() {
                    Ok(n) if n <= 4 => n,
                    _ => cli::usage_error(format_args!("--min-score takes 0 to 4, not '{v}'")),
                };
            }
            "--" => passwords.extend(it.by_ref()),
            _ => {
                cli::reject_option(&a);
                passwords.push(a);
            }
        }
    }
    let passwords = cli::operands_or_lines(passwords, USAGE);
    let pw = Pwko::with_profile(profile);
    let mut failed = false;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for p in &passwords {
        let r = pw.check(p);
        let ok = r.score >= min_score;
        failed |= !ok;
        let findings = r.findings(min_score);
        if json {
            let fs: Vec<String> = findings
                .iter()
                .map(|f| {
                    let extra = f.span.map_or(String::new(), |(a, b)| {
                        format!("\"start\":{a},\"end\":{b},\"token\":{}", cli::json_str(&f.token))
                    });
                    cli::finding_with(f.rule, f.severity.as_str(), &f.message, &extra)
                })
                .collect();
            let _ = writeln!(out, "{}", cli::json_line(p, ok, &fs, &r.json()));
            continue;
        }
        let verdict = if ok { "통과" } else { "기준 미달" };
        let _ = writeln!(
            out,
            "{p}: 점수 {}/4 ({}, {verdict}), 추측 약 10^{:.1}번",
            r.score, SCORE_NAMES[r.score as usize], r.guesses_log10
        );
        for f in findings.iter().filter(|f| f.rule != "pwko/weak") {
            match f.span {
                Some((a, b)) => {
                    let _ = writeln!(out, "  {}-{} '{}': {} [{}]", a, b, f.token, f.message, f.rule);
                }
                None => {
                    let _ = writeln!(out, "  {} [{}]", f.message, f.rule);
                }
            }
        }
        if !r.warning.is_empty() {
            let _ = writeln!(out, "  경고: {}", r.warning);
        }
        for s in &r.suggestions {
            let _ = writeln!(out, "  제안: {s}");
        }
        let t = &r.crack_times;
        let _ = writeln!(
            out,
            "  맞히는 시간: 로그인 시도(시간당 100번) {}, 제한 없는 로그인(초당 10번) {}, 유출된 느린 해시(초당 1만 번) {}, 빠른 해시(초당 100억 번) {}",
            pwko::crack_time_text(t.online_throttled),
            pwko::crack_time_text(t.online),
            pwko::crack_time_text(t.offline_slow),
            pwko::crack_time_text(t.offline_fast)
        );
    }
    if failed { ExitCode::from(1) } else { ExitCode::SUCCESS }
}
