//! `hangulkit` command line: one es-hangul function per subcommand, over arguments or stdin lines.

use std::io::{self, BufRead, Write};
use std::process::ExitCode;

use hangulkit::*;

const USAGE: &str = "\
hangulkit — Hangul toolkit (es-hangul 2.4.0 behaviour)

usage: hangulkit <command> [options] [text...]
  with no text, each line of stdin is one input

jamo
  disassemble            값 → ㄱㅏㅂㅅ
  assemble               ㄱㅏㅂㅅ → 값
  choseong [--keep]      띄어 쓰기 → ㄸㅇ ㅆㄱ (--keep: keep non-Hangul text)
  jungseong | jongseong  vowels / finals of every syllable
  remove-last            값 → 갑
search
  search <query> [text]  print the lines (or texts) whose initials contain <query> (ㄱㅅ → 검색)
particles
  josa <pair> [word]     pair is one of 이/가 을/를 은/는 으로/로 와/과 이나/나 이란/란 아/야
                         이랑/랑 이에요/예요 으로서/로서 으로써/로써 으로부터/로부터 이라/라
numbers
  number [--spacing]     12345 → 일만이천삼백사십오
  mixed [--spacing]      12345678 → 1,234만5,678
  amount                 113560 → 일십일만삼천오백육십 (es-hangul amountToHangul)
  gongmun [--words]      113560 → 금113,560원(금일십일만삼천오백육십원) (공문서 금액 표기)
  to-number              일억이천만 → 120000000
  days | seosusa         10 → 열흘 / 2 → 둘째
  susa [--classifier]    21 → 스물하나 (--classifier: 스물한)
pronunciation
  pronounce [--soft]     굳이 → 구지 (--soft: no 된소리되기)
  romanize               백마 → baengma
keyboard
  qwerty                 dkssud → 안녕
  to-qwerty              안녕 → dkssud
";

const COMMANDS: &[&str] = &[
    "disassemble",
    "assemble",
    "choseong",
    "jungseong",
    "jongseong",
    "remove-last",
    "search",
    "josa",
    "number",
    "mixed",
    "amount",
    "gongmun",
    "to-number",
    "days",
    "susa",
    "seosusa",
    "pronounce",
    "romanize",
    "qwerty",
    "to-qwerty",
];

fn num(s: &str) -> Result<f64, String> {
    s.trim().replace(',', "").parse::<f64>().map_err(|_| format!("not a number: {s}"))
}

fn run(cmd: &str, flags: &[String], extra: Option<&str>, input: &str) -> Result<Option<String>, String> {
    let has = |f: &str| flags.iter().any(|x| x == f);
    let e = |e: Error| e.to_string();
    Ok(Some(match cmd {
        "disassemble" => disassemble(input),
        "assemble" => assemble_str(input).map_err(e)?,
        "choseong" => get_choseong(input, has("--keep")),
        "jungseong" => get_jungseong(input),
        "jongseong" => get_jongseong(input),
        "remove-last" => remove_last_character(input),
        "search" => {
            let q = extra.ok_or("search needs a query")?;
            return Ok(choseong_includes(input, q).then(|| input.to_string()));
        }
        "josa" => {
            let pair: Josa = extra.ok_or("josa needs a pair such as 이/가")?.parse().map_err(e)?;
            josa(input, pair)
        }
        "number" => number_to_hangul(num(input)?, has("--spacing")).map_err(e)?,
        "mixed" => number_to_hangul_mixed(num(input)?, has("--spacing")).map_err(e)?,
        "amount" => amount_to_hangul(input).map_err(e)?,
        "gongmun" => {
            // Digits with optional thousands commas; anything else (a sign, a decimal point) is refused.
            let digits: String = input.trim().chars().filter(|c| *c != ',').collect();
            let n: u128 = match digits.bytes().all(|b| b.is_ascii_digit()) {
                true => digits.parse().map_err(|_| format!("not a whole amount: {input}"))?,
                false => return Err(format!("not a whole amount: {input}")),
            };
            let r = if has("--words") { gongmun_words(n) } else { gongmun_amount(n) };
            r.ok_or_else(|| format!("{input}: larger than {GONGMUN_MAX}"))?
        }
        "to-number" => hangul_to_number(input).ok_or_else(|| format!("not Korean number words: {input}"))?.to_string(),
        "days" => days(num(input)?).map_err(e)?,
        "susa" => susa(num(input)?, has("--classifier")).map_err(e)?,
        "seosusa" => seosusa(num(input)?).map_err(e)?,
        "pronounce" => standardize_pronunciation(input, !has("--soft")).map_err(e)?,
        "romanize" => romanize(input).map_err(e)?,
        "qwerty" => convert_qwerty_to_hangul(input),
        "to-qwerty" => convert_hangul_to_qwerty(input),
        _ => return Err(format!("unknown command: {cmd}\n\n{USAGE}")),
    }))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    if cmd == "-h" || cmd == "--help" {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if !COMMANDS.contains(&cmd.as_str()) {
        eprint!("hangulkit: unknown command: {cmd}\n\n{USAGE}");
        return ExitCode::from(2);
    }
    let (flags, mut rest): (Vec<String>, Vec<String>) = args[1..].iter().cloned().partition(|a| a.starts_with("--"));
    let extra = if matches!(cmd.as_str(), "josa" | "search") {
        if rest.is_empty() { None } else { Some(rest.remove(0)) }
    } else {
        None
    };
    let inputs: Vec<String> =
        if rest.is_empty() { io::stdin().lock().lines().map_while(Result::ok).collect() } else { vec![rest.join(" ")] };
    let mut out = io::stdout().lock();
    let mut failed = false;
    for input in &inputs {
        match run(cmd, &flags, extra.as_deref(), input) {
            Ok(Some(s)) => {
                let _ = writeln!(out, "{s}");
            }
            Ok(None) => {}
            Err(m) => {
                eprintln!("hangulkit: {m}");
                failed = true;
            }
        }
    }
    if failed { ExitCode::from(1) } else { ExitCode::SUCCESS }
}
