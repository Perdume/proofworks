//! `icskit` command line: check, show and make iCalendar (.ics) files.
use std::collections::BTreeSet;
use std::io::Write;
use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

use icskit::{Check, Clock, Date, NewCalendar, NewEvent, Report, Severity, Span, Time};

const USAGE: &str = "usage:
  icskit check [--json] [--fail-on low|medium|high|never] FILE...
  icskit show [--json] FILE
  icskit make [--name NAME] [--tz ZONE] [--stamp YYYYMMDDTHHMMSSZ] [--alarm MINUTES] [-o OUT] [FILE | -]
  icskit checks

check   reads each iCalendar FILE (- is standard input) and lists what would
        make a calendar app refuse it, drop or duplicate events, shift a time
        or garble Korean text: FILE:LINE: severity: message [rule]. --json
        writes one JSON line per file (input, ok, findings, then calendars,
        events, todos, journals). --fail-on (default medium) is the least
        severity that makes the exit status 1; never only reports.
show    prints the events of FILE (- is standard input), one per line:
        start, last day (all-day events) or end, title, location, tab-separated.
        --json writes one JSON line: input, ok, findings, then the calendars
        and their events as written (DTEND of an all-day event is the day
        after its last day).
make    writes an .ics from a tab-separated table (FILE, or standard input
        when FILE is - or absent) to OUT (default standard output). The first
        row names the columns: start, end, title, location, memo (or 시작,
        끝 or 종료, 제목, 장소, 메모 or 비고; 시작일 or 종료 일시 will do).
        Only start and title are required; a column that is not used is
        named on standard error. A cell in double quotes is read as Excel
        writes it, a quote inside doubled. A start like 2026-03-02 is an
        all-day event whose end is the last day included (empty: one day);
        2026-03-02 15:00 is a timed event whose end is a time (16:00) or a
        date and time (empty: no length). --name is the calendar's name; it
        keeps events of the same day and title in two calendars apart, so
        give each calendar its own. --tz is the zone of the times:
        Asia/Seoul (default), another fixed zone such as Asia/Tokyo, utc, or
        floating. --stamp is the DTSTAMP of every event (default: now).
        --alarm adds an alarm MINUTES before each event.
checks  lists every check: severity, rule and what it means.

Exit status: 0 nothing at the --fail-on level (check), read (show), written
(make); 1 findings at that level, not a calendar (show), rows that cannot be
written (make); 2 usage or I/O error.";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("a command is required: check, show, make or checks");
    };
    let rest = args[1..].to_vec();
    match cmd.as_str() {
        "check" => check(rest),
        "show" => show(rest),
        "make" => make(rest),
        "checks" => {
            if let Some(a) = cli::operands(rest).first() {
                cli::usage_error(format_args!("checks takes no arguments ('{a}')"));
            }
            for c in Check::ALL {
                println!("{}\ticskit/{}\t{}", c.severity().as_str(), c.id(), c.about());
            }
            ExitCode::SUCCESS
        }
        other => {
            cli::reject_option(other);
            cli::usage_error(format_args!("unknown command '{other}'"))
        }
    }
}

fn read_input(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        return Ok(cli::read_stdin(USAGE));
    }
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn check(args: Vec<String>) -> ExitCode {
    let mut json = false;
    let mut fail_on = Some(Severity::Medium);
    let mut files = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => json = true,
            "--fail-on" => {
                let v = it.next().unwrap_or_else(|| cli::usage_error("--fail-on needs a value: low, medium, high or never"));
                fail_on = match v.as_str() {
                    "never" => None,
                    s => Some(Severity::from_name(s).unwrap_or_else(|| {
                        cli::usage_error(format_args!("--fail-on takes low, medium, high or never, not '{s}'"))
                    })),
                };
            }
            "--" => files.extend(it.by_ref()),
            _ => {
                cli::reject_option(&a);
                files.push(a);
            }
        }
    }
    if files.is_empty() {
        cli::usage_error("check needs at least one FILE (- for standard input)");
    }
    let mut failed = false;
    let mut io_error = false;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for f in &files {
        let bytes = match read_input(f) {
            Ok(b) => b,
            Err(e) => {
                io_error = true;
                if json {
                    let line = format!("{{\"input\":{},\"ok\":false,\"error\":{},\"findings\":[]}}", cli::json_str(f), cli::json_str(&e));
                    let _ = writeln!(out, "{line}");
                } else {
                    eprintln!("icskit: {e}");
                }
                continue;
            }
        };
        let r = icskit::read(&bytes);
        let bad = fail_on.is_some_and(|lvl| r.findings.iter().any(|x| x.severity() >= lvl));
        failed |= bad;
        if json {
            let findings: Vec<String> = r
                .findings
                .iter()
                .map(|x| cli::finding_with(&x.rule(), x.severity().as_str(), &x.message, &format!("\"line\":{},\"count\":{}", x.line, x.count)))
                .collect();
            let _ = writeln!(out, "{}", cli::json_line(f, !bad, &findings, &r.counts_json()));
        } else if r.findings.is_empty() {
            let _ = writeln!(out, "{f}: 문제 없음 (달력 {}개, 일정 {}개)", r.calendars.len(), r.events().count());
        } else {
            for x in &r.findings {
                let _ = writeln!(out, "{f}:{}: {}: {} [{}]", x.line, x.severity().as_str(), x.message, x.rule());
            }
        }
    }
    if io_error {
        ExitCode::from(2)
    } else if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn show(args: Vec<String>) -> ExitCode {
    let (flags, ops) = split_flags(args, &["--json"]);
    let json = flags.iter().any(|f| f == "--json");
    let file = match ops.as_slice() {
        [f] => f.clone(),
        [] => String::from("-"),
        _ => cli::usage_error("show takes one FILE"),
    };
    let bytes = read_input(&file).unwrap_or_else(|e| cli::fatal(e));
    let r = icskit::read(&bytes);
    let ok = !r.calendars.is_empty();
    if json {
        let findings: Vec<String> = r
            .findings
            .iter()
            .map(|x| cli::finding_with(&x.rule(), x.severity().as_str(), &x.message, &format!("\"line\":{},\"count\":{}", x.line, x.count)))
            .collect();
        let body = r.to_json();
        // Drop the report's own "findings" (already in the common field).
        let rest = body.split_once(",\"calendars\":").map_or(String::from("{}"), |(_, c)| format!("{{\"calendars\":{c}"));
        println!("{}", cli::json_line(&file, ok, &findings, &rest));
    } else {
        print_events(&r);
        if !ok {
            eprintln!("icskit: {file}: not an iCalendar file (no BEGIN:VCALENDAR)");
        }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn print_events(r: &Report) {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for e in r.events() {
        let start = e.start.as_ref().map_or_else(|| String::from("?"), |w| w.iso().replace('T', " "));
        let end = if e.all_day() {
            e.last_day().map_or_else(String::new, |d| d.iso())
        } else {
            e.effective_end().map_or_else(String::new, |w| w.iso().replace('T', " "))
        };
        let one = |s: Option<&str>| s.unwrap_or("").replace(['\t', '\n', '\r'], " ");
        let _ = writeln!(out, "{start}\t{end}\t{}\t{}", one(e.summary.as_deref()), one(e.location.as_deref()));
    }
}

fn split_flags(args: Vec<String>, known: &[&str]) -> (Vec<String>, Vec<String>) {
    let (mut flags, mut ops) = (Vec::new(), Vec::new());
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        if a == "--" {
            ops.extend(it.by_ref());
        } else if known.contains(&a.as_str()) {
            flags.push(a);
        } else {
            cli::reject_option(&a);
            ops.push(a);
        }
    }
    (flags, ops)
}

/// `x` as a number of at most `max` digits (ASCII digits and nothing else).
fn num<T: std::str::FromStr>(x: &str, max: usize) -> Option<T> {
    if x.is_empty() || x.len() > max || !x.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    x.parse().ok()
}

/// `2026-03-02`, `2026-03-02 15:00`, `2026-03-02T15:00:30`. The year has four
/// digits: `26-03-02` is refused, not read as the year 26.
fn parse_iso(s: &str) -> Result<(Date, Option<Time>), String> {
    let s = s.trim();
    let (d, t) = match s.split_once(['T', ' ']) {
        Some((d, t)) => (d, Some(t.trim())),
        None => (s, None),
    };
    let p: Vec<&str> = d.split('-').collect();
    let date = match p.as_slice() {
        [y, m, dd] if y.len() == 4 => {
            num(y, 4).zip(num(m, 2)).zip(num(dd, 2)).and_then(|((y, m), dd)| Date::new(y, m, dd))
        }
        _ => None,
    }
    .ok_or_else(|| format!("'{d}' is not a date like 2026-03-02"))?;
    let time = match t {
        None => None,
        Some(t) => Some(parse_hm(t).ok_or_else(|| format!("'{t}' is not a time like 15:00"))?),
    };
    Ok((date, time))
}

fn parse_hm(t: &str) -> Option<Time> {
    let p: Vec<&str> = t.split(':').collect();
    match p.as_slice() {
        [h, m] => Time::new(num(h, 2)?, num(m, 2)?, 0),
        [h, m, s] => Time::new(num(h, 2)?, num(m, 2)?, num(s, 2)?),
        _ => None,
    }
}

/// What a column of the table holds.
#[derive(Clone, Copy)]
enum Col {
    Start,
    End,
    Title,
    Location,
    Memo,
}

/// What a heading names; spaces and case do not matter. The start and the end
/// may say that they are a date or a time: `시작일`, `종료 일시`, `End Date`.
fn col_of(heading: &str) -> Option<Col> {
    let h = heading.split_whitespace().collect::<String>().to_lowercase();
    match h.as_str() {
        "title" | "summary" | "제목" => return Some(Col::Title),
        "location" | "장소" => return Some(Col::Location),
        "memo" | "description" | "메모" | "비고" => return Some(Col::Memo),
        _ => {}
    }
    let spans = [("start", Col::Start), ("시작", Col::Start), ("end", Col::End), ("끝", Col::End), ("종료", Col::End), ("마침", Col::End)];
    let (rest, col) = spans.iter().find_map(|(word, col)| Some((h.strip_prefix(word)?, *col)))?;
    ["", "일", "일자", "일시", "날짜", "시간", "시각", "date", "time"].contains(&rest).then_some(col)
}

/// The rows of a tab-separated table as spreadsheets write it: a cell with a
/// tab, a line break or a quote in it stands in double quotes, and a quote
/// inside is doubled. `Err` is the row of a quote that is never closed.
fn table_rows(text: &str) -> Result<Vec<Vec<String>>, usize> {
    let mut rows = vec![Vec::new()];
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text);
    loop {
        let row = rows.len();
        let (cell, after) = first_cell(rest).ok_or(row)?;
        rows[row - 1].push(cell);
        rest = match after.strip_prefix('\t') {
            Some(r) => r,
            None if after.is_empty() => return Ok(rows),
            None => {
                rows.push(Vec::new());
                after.strip_prefix("\r\n").unwrap_or(&after[1..])
            }
        };
    }
}

/// The cell `s` starts with, and what follows it; `None` when it opens with a
/// quote that is never closed.
fn first_cell(s: &str) -> Option<(String, &str)> {
    let as_typed = || {
        let end = s.find(['\t', '\r', '\n']).unwrap_or(s.len());
        Some((s[..end].to_string(), &s[end..]))
    };
    let Some(mut rest) = s.strip_prefix('"') else { return as_typed() };
    let mut cell = String::new();
    loop {
        let (text, after) = rest.split_once('"')?;
        cell.push_str(text);
        rest = match after.strip_prefix('"') {
            Some(more) => more,
            None if after.is_empty() || after.starts_with(['\t', '\r', '\n']) => return Some((cell, after)),
            // `"새 출발" 개학식`: the quotes are part of the text.
            None => return as_typed(),
        };
        cell.push('"');
    }
}

fn now_stamp() -> (Date, Time) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let date = Date::from_days(secs.div_euclid(86_400)).unwrap_or(Date { y: 1970, m: 1, d: 1 });
    let r = secs.rem_euclid(86_400);
    (date, Time::new((r / 3600) as u8, (r / 60 % 60) as u8, (r % 60) as u8).unwrap_or(Time { h: 0, mi: 0, s: 0 }))
}

fn make(args: Vec<String>) -> ExitCode {
    let mut name = None;
    let mut tz = String::from("Asia/Seoul");
    let mut stamp = None;
    let mut alarm = None;
    let mut out_path = None;
    let mut files = Vec::new();
    let mut it = args.into_iter();
    let value = |it: &mut std::vec::IntoIter<String>, opt: &str| -> String {
        it.next().unwrap_or_else(|| cli::usage_error(format_args!("{opt} needs a value")))
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--name" => name = Some(value(&mut it, "--name")),
            "--tz" => tz = value(&mut it, "--tz"),
            "--stamp" => stamp = Some(value(&mut it, "--stamp")),
            "--alarm" => {
                let v = value(&mut it, "--alarm");
                alarm = Some(v.parse::<u32>().unwrap_or_else(|_| cli::usage_error(format_args!("--alarm takes minutes, not '{v}'"))));
            }
            "-o" => out_path = Some(value(&mut it, "-o")),
            "--" => files.extend(it.by_ref()),
            _ => {
                cli::reject_option(&a);
                files.push(a);
            }
        }
    }
    if files.len() > 1 {
        cli::usage_error("make takes one table FILE");
    }
    let clock = match tz.as_str() {
        "floating" => Clock::Floating,
        "utc" | "UTC" => Clock::Utc,
        z => Clock::named(z).unwrap_or_else(|| {
            cli::usage_error(format_args!("--tz '{z}' is not a fixed zone icskit can write (Asia/Seoul, Asia/Tokyo, utc, floating, ...)"))
        }),
    };
    let stamp = match stamp {
        None => now_stamp(),
        Some(s) => match icskit::parse_date_time(&s) {
            Ok((d, t, true)) => (d, t),
            _ => cli::usage_error(format_args!("--stamp takes a UTC time like 20260301T000000Z, not '{s}'")),
        },
    };
    let path = files.pop().unwrap_or_else(|| String::from("-"));
    let bytes = read_input(&path).unwrap_or_else(|e| cli::fatal(e));
    let text = match String::from_utf8(bytes) {
        Ok(t) if icskit::scan(t.as_bytes()).1.not_utf8.n == 0 => t,
        _ => cli::fatal(format_args!("{path}: the table is not UTF-8")),
    };
    let mut cal = NewCalendar::new(clock, stamp);
    cal.name = name;
    let table = match table_rows(&text) {
        Ok(t) => t,
        Err(row) => {
            eprintln!("icskit: {path}: row {row}: a cell opens with a double quote that is never closed");
            return ExitCode::from(1);
        }
    };
    let mut table = table.iter().enumerate().filter(|(_, cells)| cells.iter().any(|c| !c.trim().is_empty()));
    let Some((_, head)) = table.next() else { cli::fatal(format_args!("{path}: the table is empty")) };
    let head: Vec<&str> = head.iter().map(|h| h.trim()).collect();
    let mut at = [None; 5]; // where each Col is
    let mut unused = BTreeSet::new();
    for (i, h) in head.iter().enumerate() {
        match col_of(h) {
            Some(c) if at[c as usize].is_none() => at[c as usize] = Some(i),
            // Often the time of the date before it: an event must not lose it.
            Some(c @ (Col::Start | Col::End)) => cli::fatal(format_args!(
                "{path}: '{}' and '{h}' name the same column; write date and time in one cell, like 2026-03-02 15:00",
                at[c as usize].map_or("", |i: usize| head[i])
            )),
            None if h.is_empty() => {} // reported when it holds something
            _ => {
                unused.insert(i);
            }
        }
    }
    let [Some(c_start), c_end, Some(c_title), c_loc, c_memo] = at else {
        cli::fatal(format_args!("{path}: the first row must name the columns start and title (시작, 제목)"))
    };
    let mut errors = Vec::new();
    let mut rows = Vec::new();
    for (n, cells) in table {
        let cell = |c: Option<usize>| c.and_then(|c| cells.get(c)).map_or("", |s| s.trim());
        let nameless = |i: &usize| head.get(*i).is_none_or(|h| h.is_empty()) && !cell(Some(*i)).is_empty();
        unused.extend((0..cells.len()).filter(nameless));
        let row = n + 1;
        let span = match parse_iso(cell(Some(c_start))) {
            Err(e) => {
                errors.push(format!("row {row}: start {e}"));
                continue;
            }
            Ok((d, None)) => {
                let last = match cell(c_end) {
                    "" => Ok(d),
                    e => parse_iso(e).and_then(|(ld, t)| if t.is_some() { Err(format!("'{e}' has a time but the start is a whole day")) } else { Ok(ld) }),
                };
                match last {
                    Ok(last) => Span::Days { first: d, last },
                    Err(e) => {
                        errors.push(format!("row {row}: end {e}"));
                        continue;
                    }
                }
            }
            Ok((d, Some(t))) => {
                let end = match cell(c_end) {
                    "" => Ok(None),
                    e if !e.contains('-') => parse_hm(e).map(|t2| Some((d, t2))).ok_or_else(|| format!("'{e}' is not a time like 16:00")),
                    e => parse_iso(e).and_then(|(d2, t2)| t2.map(|t2| Some((d2, t2))).ok_or_else(|| format!("'{e}' has no time"))),
                };
                match end {
                    Ok(end) => Span::Timed { start: (d, t), end },
                    Err(e) => {
                        errors.push(format!("row {row}: end {e}"));
                        continue;
                    }
                }
            }
        };
        let mut ev = NewEvent::new(span, cell(Some(c_title)));
        ev.location = cell(c_loc).to_string();
        ev.description = cell(c_memo).replace("\\n", "\n");
        if let Some(m) = alarm {
            ev.alarms.push(m);
        }
        rows.push(row);
        cal.events.push(ev);
    }
    for i in unused {
        match head.get(i) {
            Some(h) if !h.is_empty() => eprintln!("icskit: {path}: column '{h}' is not used"),
            _ => eprintln!("icskit: {path}: column {} has no name and is not used", i + 1),
        }
    }
    let ics = match icskit::write(&cal) {
        Ok(s) => s,
        Err(errs) => {
            for e in errs {
                errors.push(format!("row {}: {}", rows[e.event], e.message));
            }
            String::new()
        }
    };
    if !errors.is_empty() {
        for e in &errors {
            eprintln!("icskit: {path}: {e}");
        }
        return ExitCode::from(1);
    }
    match out_path {
        Some(p) if p != "-" => {
            if let Err(e) = std::fs::write(&p, ics.as_bytes()) {
                cli::fatal(format_args!("{p}: {e}"));
            }
        }
        _ => {
            let _ = std::io::stdout().lock().write_all(ics.as_bytes());
        }
    }
    ExitCode::SUCCESS
}
