//! `vcardkit` command line: check, show and make vCard (.vcf) contact files.
use std::collections::BTreeMap;
use std::io::Write;
use std::process::ExitCode;

// A byte-for-byte copy of scripts/cli_std.rs (scripts/cli-sync.sh): never
// reformatted here.
#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

use vcardkit::{Check, Column, NewCards, PhoneStyle, Report, Severity, Version};

const USAGE: &str = "usage:
  vcardkit check [--json] [--fail-on low|medium|high|never] FILE...
  vcardkit show [--json] FILE
  vcardkit make [--vcard 3.0|2.1|4.0] [--intl] [--no-uid] [-o OUT] [TABLE | -]
  vcardkit checks

check   reads each vCard FILE (- is standard input) and lists what would make
        a phone, or Google, Naver or Outlook contacts, refuse it, lose or
        duplicate contacts, or garble Korean names: FILE:LINE: severity:
        message [rule]. --json writes one JSON line per file (input, ok,
        findings, then contacts, phones, emails, photos). --fail-on (default
        medium) is the least severity that makes the exit status 1; never
        only reports.
show    prints the contacts of FILE (- is standard input), one per line:
        name, phone numbers (normalized), email addresses, organization and
        title, groups, tab-separated. --json writes one JSON line: input, ok,
        findings, then the contacts with every value as written.
make    writes a .vcf from a table (TABLE, or standard input when TABLE is
        - or absent) to OUT (default standard output): tab-separated (cells
        copied from a spreadsheet, Excel's 유니코드 텍스트) or comma-separated
        (Excel's CSV UTF-8). The first row names the columns, in Korean
        or English: 이름 (name), 성 (family name), 휴대폰 or 전화 (mobile),
        집전화, 직장전화, 팩스, 이메일 (email), 회사 or 소속 (org), 부서, 직책
        (title), 주소 or 회사 주소 (address), 메모 (note), 생일 (birthday;
        solar, so a 음력 생일 column is not used), 그룹 (groups), 홈페이지
        (url); a cell may hold several numbers or groups separated by commas.
        Of two columns for a name, 회사, 부서, 직책 or birthday the first
        filled one counts; other kinds are all kept. Columns and cells that
        are not used are listed on standard error. A Korean name is split
        into family and given names (남궁민수: 남궁 + 민수); next to a 성
        column, 이름 is the given name, or the whole name when it has three
        syllables or more and starts with 성 (김 and 김민수). Numbers are
        written 010-1234-5678 (--intl: +82-10-1234-5678). --vcard is the
        vCard version: 3.0 (the default, which every phone reads), 2.1 (old
        phones and Outlook; Korean as quoted-printable) or 4.0. Each contact
        gets a UID made from its name and first number, the same every time
        (--no-uid: none).
checks  lists every check: severity, rule and what it means.

Exit status: 0 nothing at the --fail-on level (check), read (show), written
(make); 1 findings at that level, not a vCard (show), rows that cannot be
written, each listed and nothing written (make); 2 usage or I/O error, or a
table with no name column, no rows or a quote that does not close (make).";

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
                println!("{}\tvcardkit/{}\t{}", c.severity().as_str(), c.id(), c.about());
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

fn findings_json(r: &Report) -> Vec<String> {
    r.findings
        .iter()
        .map(|x| {
            cli::finding_with(
                &x.rule(),
                x.severity().as_str(),
                &x.message,
                &format!("\"line\":{},\"count\":{}", x.line, x.count),
            )
        })
        .collect()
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
                let v = it
                    .next()
                    .unwrap_or_else(|| cli::usage_error("--fail-on needs a value: low, medium, high or never"));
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
                    let line = format!(
                        "{{\"input\":{},\"ok\":false,\"error\":{},\"findings\":[]}}",
                        cli::json_str(f),
                        cli::json_str(&e)
                    );
                    let _ = writeln!(out, "{line}");
                } else {
                    eprintln!("vcardkit: {e}");
                }
                continue;
            }
        };
        let r = vcardkit::read(&bytes);
        let bad = fail_on.is_some_and(|lvl| r.findings.iter().any(|x| x.severity() >= lvl));
        failed |= bad;
        if json {
            let _ = writeln!(out, "{}", cli::json_line(f, !bad, &findings_json(&r), &r.counts_json()));
        } else if r.findings.is_empty() {
            let phones: usize = r.contacts.iter().map(|c| c.tels.len()).sum();
            let _ = writeln!(out, "{f}: 문제 없음 (연락처 {}개, 전화번호 {phones}개)", r.contacts.len());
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
    let mut json = false;
    let mut ops = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => json = true,
            "--" => ops.extend(it.by_ref()),
            _ => {
                cli::reject_option(&a);
                ops.push(a);
            }
        }
    }
    let file = match ops.as_slice() {
        [f] => f.clone(),
        [] => String::from("-"),
        _ => cli::usage_error("show takes one FILE"),
    };
    let bytes = read_input(&file).unwrap_or_else(|e| cli::fatal(e));
    let r = vcardkit::read(&bytes);
    let ok = !r.contacts.is_empty();
    if json {
        let cs: Vec<String> = r.contacts.iter().map(|c| c.to_json()).collect();
        let rest = format!("{{\"contacts\":[{}]}}", cs.join(","));
        println!("{}", cli::json_line(&file, ok, &findings_json(&r), &rest));
    } else {
        let stdout = std::io::stdout();
        let mut out = stdout.lock();
        let one = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        for c in &r.contacts {
            let phones: Vec<String> =
                c.tels.iter().map(|t| t.phone.as_ref().map_or_else(|| t.value.clone(), |p| p.domestic())).collect();
            let emails: Vec<&str> = c.emails.iter().map(|e| e.value.as_str()).collect();
            let mut org = c.org.join(" ");
            if let Some(t) = &c.title {
                if !org.is_empty() {
                    org.push(' ');
                }
                org.push_str(t);
            }
            let _ = writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}",
                one(&c.display_name()),
                one(&phones.join(", ")),
                one(&emails.join(", ")),
                one(&org),
                one(&c.categories.join(", "))
            );
        }
        if !ok {
            eprintln!("vcardkit: {file}: not a vCard file (no BEGIN:VCARD)");
        }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

/// A table's text: UTF-8 (a byte order mark is dropped) or UTF-16 with a
/// byte order mark, as Excel saves "유니코드 텍스트".
fn table_text(path: &str, bytes: Vec<u8>) -> String {
    match bytes.as_slice() {
        [0xff, 0xfe, rest @ ..] | [0xfe, 0xff, rest @ ..] => {
            let le = bytes[0] == 0xff;
            let units = rest
                .chunks_exact(2)
                .map(|p| if le { u16::from_le_bytes([p[0], p[1]]) } else { u16::from_be_bytes([p[0], p[1]]) });
            char::decode_utf16(units).map(|r| r.unwrap_or('\u{fffd}')).collect()
        }
        _ => match String::from_utf8(bytes) {
            Ok(t) if !vcardkit::looks_cp949(t.as_bytes()) => t.strip_prefix('\u{feff}').map(String::from).unwrap_or(t),
            _ => cli::fatal(format_args!(
                "{path}: the table is not UTF-8 (in Excel, save it as 'CSV UTF-8' or '유니코드 텍스트')"
            )),
        },
    }
}

/// The inside of a quoted cell, up to the first quote that is not doubled, and
/// what follows that quote. `s` starts after the opening quote.
fn quoted_cell(s: &str) -> Option<(&str, &str)> {
    let mut at = 0;
    loop {
        let end = at + s[at..].find('"')?;
        if !s[end + 1..].starts_with('"') {
            return Some((&s[..end], &s[end + 1..]));
        }
        at = end + 2;
    }
}

/// Rows as a spreadsheet writes them, cells separated by `sep` (a tab when
/// copied or saved as text, a comma in CSV): a cell in double quotes may hold
/// separators, line breaks and doubled quotes. Each row with its number in the
/// spreadsheet, blank rows counted. `Err` names the row with a cell that opens
/// a quote and does not end with one: the rows after it would be read into it.
fn table_rows(text: &str, sep: char) -> Result<Vec<(usize, Vec<String>)>, String> {
    let ends = |c: char| c == sep || c == '\n' || c == '\r';
    let ended = |s: &str| s.is_empty() || s.starts_with(ends);
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() || !row.is_empty() {
        row.push(match rest.strip_prefix('"').map(quoted_cell) {
            Some(Some((inside, after))) if ended(after.trim_start_matches(' ')) => {
                rest = after.trim_start_matches(' ');
                inside.replace("\"\"", "\"").replace('\r', "")
            }
            Some(cell) if cell.is_none_or(|(inside, _)| inside.contains(ends)) => {
                return Err(format!(
                    "row {}: a cell starts with a quote (\") and does not end with one; delete it, or put the whole cell in quotes and double the ones inside",
                    rows.len() + 1
                ));
            }
            // Not quoted, or copied with quotes of its own: "급함" 표시.
            _ => {
                let (cell, after) = rest.split_at(rest.find(ends).unwrap_or(rest.len()));
                rest = after;
                cell.to_string()
            }
        });
        if let Some(next) = rest.strip_prefix(sep) {
            rest = next;
            continue;
        }
        rest = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix(['\n', '\r'])).unwrap_or(rest);
        rows.push((rows.len() + 1, std::mem::take(&mut row)));
    }
    rows.retain(|(_, r)| r.iter().any(|c| !c.trim().is_empty()));
    Ok(rows)
}

fn make(args: Vec<String>) -> ExitCode {
    let mut version = Version::V30;
    let mut style = PhoneStyle::Domestic;
    let mut uids = true;
    let mut out_path = None;
    let mut files = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--vcard" => {
                let v = it.next().unwrap_or_else(|| cli::usage_error("--vcard needs a value: 3.0, 2.1 or 4.0"));
                version = Version::from_name(&v)
                    .unwrap_or_else(|| cli::usage_error(format_args!("--vcard takes 3.0, 2.1 or 4.0, not '{v}'")));
            }
            "--intl" => style = PhoneStyle::International,
            "--no-uid" => uids = false,
            "-o" => out_path = Some(it.next().unwrap_or_else(|| cli::usage_error("-o needs a value"))),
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
    let path = files.pop().unwrap_or_else(|| String::from("-"));
    let bytes = read_input(&path).unwrap_or_else(|e| cli::fatal(e));
    let text = table_text(&path, bytes);
    // Tabs, unless the first row has none and has commas (CSV). A quoted
    // heading may hold a line break.
    let mut quoted = false;
    let outside = text.chars().filter(|c| {
        quoted ^= *c == '"';
        !quoted
    });
    let first: String = outside.take_while(|c| !matches!(c, '\n' | '\r')).collect();
    let sep = if !first.contains('\t') && first.contains(',') { ',' } else { '\t' };
    let rows = table_rows(&text, sep).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")));
    let Some(((_, head), body)) = rows.split_first() else { cli::fatal(format_args!("{path}: the table is empty")) };
    let cols: Vec<Option<Column>> = head.iter().map(|h| vcardkit::column_of(h)).collect();
    let named = cols.iter().any(|c| matches!(c, Some(Column::Name | Column::Family | Column::Given | Column::Org)));
    if !named {
        cli::fatal(format_args!(
            "{path}: the first row must name a name column (이름, 성 or name; 회사 for companies)"
        ));
    }
    // On one line: a heading cell may hold a line break.
    let heading =
        |i: usize| head.get(i).map(|h| h.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
    for (i, c) in cols.iter().enumerate() {
        let h = heading(i);
        if c.is_none() && !h.is_empty() {
            let why = match h.as_str() {
                "번호" => " (row numbers? name it 전화번호 if it holds phone numbers)",
                _ if vcardkit::is_lunar_birthday(&h) => {
                    " (BDAY is a solar date; a lunar one would show on the wrong day)"
                }
                _ => "",
            };
            eprintln!("vcardkit: {path}: column '{h}' is not used{why}");
        }
    }
    let mut cards = NewCards::new(version);
    cards.phone_style = style;
    cards.uids = uids;
    // Every problem of every row, in row order: (row, message).
    let mut errors: Vec<(usize, String)> = Vec::new();
    let mut numbers = Vec::new();
    // The rows in which a cell is left out, by its column and the one used.
    let mut unused: BTreeMap<(usize, Option<usize>), usize> = BTreeMap::new();
    for (row, cells) in body {
        let cells: Vec<&str> = cells.iter().map(String::as_str).collect();
        for u in vcardkit::left_out(&cols, &cells) {
            *unused.entry(u).or_default() += 1;
        }
        match vcardkit::contact_from_row(&cols, &cells) {
            Ok(c) => {
                numbers.push(*row);
                cards.contacts.push(c);
            }
            Err(es) => errors.extend(es.into_iter().map(|e| (*row, e))),
        }
    }
    for ((i, used), n) in &unused {
        let rows = if *n == 1 { "1 row".to_string() } else { format!("{n} rows") };
        let column = format!("vcardkit: {path}: column {}", i + 1);
        match used {
            Some(j) => eprintln!(
                "{column} '{}' is not used where column {} '{}' is filled in ({rows})",
                heading(*i),
                j + 1,
                heading(*j)
            ),
            None if heading(*i).is_empty() => eprintln!("{column} has no heading and is not used ({rows})"),
            None => {} // named above
        }
    }
    if cards.contacts.is_empty() && errors.is_empty() {
        cli::fatal(format_args!("{path}: no rows under the first row"));
    }
    let vcf = match vcardkit::write(&cards) {
        Ok(s) => s,
        Err(errs) => {
            errors.extend(errs.into_iter().map(|e| (numbers[e.contact], e.message)));
            String::new()
        }
    };
    if !errors.is_empty() {
        errors.sort_by_key(|e| e.0);
        for (row, e) in &errors {
            eprintln!("vcardkit: {path}: row {row}: {e}");
        }
        return ExitCode::from(1);
    }
    match out_path {
        Some(p) if p != "-" => {
            if let Err(e) = std::fs::write(&p, vcf.as_bytes()) {
                cli::fatal(format_args!("{p}: {e}"));
            }
        }
        _ => {
            let _ = std::io::stdout().lock().write_all(vcf.as_bytes());
        }
    }
    ExitCode::SUCCESS
}
