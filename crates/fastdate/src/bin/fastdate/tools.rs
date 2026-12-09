//! Everyday commands: convert timestamps, lint files of timestamps, and scan text
//! (fixtures, API examples, configs, logs) for RFC 3339 date-times that a strict
//! parser rejects.
use fastdate::httpdate::{self, HttpOptions};
use fastdate::rfc3339::{self, LeapSeconds, ParseOptions, Precision};
use fastdate::{DateTime, Offset, Timestamp};
use std::io::{BufRead, IsTerminal, Read};
use std::process::ExitCode;

fn ymd(dt: &DateTime) -> String {
    let y = dt.date.year();
    let ys = if (0..=9999).contains(&y) { format!("{y:04}") } else { format!("{y:+05}") };
    format!("{ys}-{:02}-{:02}", dt.date.month(), dt.date.day())
}

/// Seconds since the epoch, with an optional fraction or a unit suffix (ms, us, ns).
fn parse_epoch(s: &str) -> Option<Timestamp> {
    let s = s.strip_prefix('@').unwrap_or(s);
    let (num, scale) = if let Some(n) = s.strip_suffix("ms") {
        (n, 1_000_000u32)
    } else if let Some(n) = s.strip_suffix("us") {
        (n, 1_000)
    } else if let Some(n) = s.strip_suffix("ns") {
        (n, 1)
    } else {
        (s, 0)
    };
    if scale > 0 {
        let v: i128 = num.parse().ok()?;
        let per = 1_000_000_000 / scale as i128;
        let secs = i64::try_from(v.div_euclid(per)).ok()?;
        return Timestamp::new(secs, (v.rem_euclid(per) * scale as i128) as u32);
    }
    let (int, frac) = num.split_once('.').unwrap_or((num, ""));
    if frac.len() > 9 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let neg = int.starts_with('-');
    let secs: i64 = int.parse().ok()?;
    let mut nanos: u32 = if frac.is_empty() { 0 } else { format!("{frac:0<9}").parse().ok()? };
    if neg && nanos > 0 {
        // -1.25 is 1.25 s before the epoch: secs -2, nanos 0.75 s
        nanos = 1_000_000_000 - nanos;
        return Timestamp::new(secs.checked_sub(1)?, nanos);
    }
    Timestamp::new(secs, nanos)
}

fn describe(input: &str, now: Timestamp) -> Result<String, String> {
    let t = input.trim();
    let (ts, given): (Timestamp, Option<DateTime>) = if let Some(ts) = parse_epoch(t) {
        (ts, None)
    } else if t.len() >= 10 && t.as_bytes().get(4) == Some(&b'-') {
        // a bare date is midnight UTC
        let full = if t.len() == 10 { format!("{t}T00:00:00Z") } else { t.to_string() };
        let dt = rfc3339::parse(full.as_bytes()).map_err(|e| e.to_string())?;
        (dt.to_timestamp().ok_or("out of range")?, Some(dt))
    } else {
        let dt = httpdate::parse(t.as_bytes(), now).map_err(|e| e.to_string())?;
        (dt.to_timestamp().ok_or("out of range")?, Some(dt))
    };
    let utc = DateTime::from_timestamp(ts, Offset::Z).ok_or("out of range")?;
    let mut out = String::new();
    let total = ts.secs() as i128 * 1_000_000_000 + ts.nanos() as i128;
    let sign = if total < 0 { "-" } else { "" };
    out += &format!("unix      {sign}{}", total.unsigned_abs() / 1_000_000_000);
    if ts.nanos() > 0 {
        out += &format!(".{:09}", total.unsigned_abs() % 1_000_000_000);
    }
    out += &format!("\nmillis    {}\n", ts.secs() as i128 * 1000 + (ts.nanos() / 1_000_000) as i128);
    match rfc3339::format(ts, Offset::Z, Precision::AutoSi) {
        Ok(s) => out += &format!("rfc3339   {s}\n"),
        Err(_) => out += &format!("rfc3339   (year outside 0000..9999) {}T{:02}:{:02}:{:02}Z\n", ymd(&utc), utc.hour, utc.minute, utc.second),
    }
    if let Some(dt) = given.filter(|d| d.offset != Offset::Z) {
        let local = rfc3339::format(ts, dt.offset, Precision::AutoSi).map(|s| s.to_string()).unwrap_or_default();
        out += &format!("as given  {local}\n");
        if dt.second == 60 {
            out += "note      leap second: POSIX time maps 23:59:60 to the next 00:00:00\n";
        }
    } else if given.is_some_and(|d| d.second == 60) {
        out += "note      leap second: POSIX time maps 23:59:60 to the next 00:00:00\n";
    }
    let mut h = [0u8; 29];
    if httpdate::format(ts.secs(), &mut h).is_ok() {
        out += &format!("http-date {}\n", std::str::from_utf8(&h).unwrap());
    }
    out += &format!("weekday   {}, day {} of the year", utc.date.weekday().long_name(), utc.date.ordinal());
    Ok(out)
}

/// `fastdate conv [VALUE...]`: one block per value (stdin lines if none).
pub fn conv(values: &[String]) -> ExitCode {
    let now = Timestamp::now();
    let values = crate::cli::operands(values.to_vec());
    let interactive = values.is_empty() && std::io::stdin().is_terminal();
    let inputs: Vec<String> = if values.is_empty() && !interactive {
        std::io::stdin().lock().lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()).collect()
    } else {
        values
    };
    if inputs.is_empty() {
        let v = describe(&now.secs().to_string(), now).unwrap();
        println!("{v}");
        return ExitCode::SUCCESS;
    }
    let mut ok = true;
    for (i, v) in inputs.iter().enumerate() {
        if i > 0 {
            println!();
        }
        match describe(v, now) {
            Ok(s) => println!("{s}"),
            Err(e) => {
                println!("{v}: {e}");
                ok = false;
            }
        }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

struct LintOpts {
    http: bool,
    rfc: ParseOptions,
}

fn lint_opts(flags: &[String]) -> Result<(LintOpts, Vec<String>), String> {
    let mut o = LintOpts { http: false, rfc: ParseOptions::default() };
    let mut files = vec![];
    for f in flags {
        match f.as_str() {
            "--http" => o.http = true,
            "--abnf" => o.rfc = ParseOptions::ABNF,
            "--no-lowercase" => o.rfc.lowercase = false,
            "--allow-space" => o.rfc.space_separator = true,
            "--any-leap-second" => o.rfc.leap_seconds = LeapSeconds::Syntax,
            "--no-leap-second" => o.rfc.leap_seconds = LeapSeconds::Reject,
            "--exact-fraction" => o.rfc.exact_fraction = true,
            x if x.starts_with("--") => return Err(format!("unknown option '{x}'")),
            _ => files.push(f.clone()),
        }
    }
    if files.is_empty() {
        files.push("-".into());
    }
    Ok((o, files))
}

fn read_input(path: &str) -> std::io::Result<Vec<u8>> {
    if path == "-" {
        crate::cli::stdin_or_usage(crate::USAGE);
        let mut v = vec![];
        std::io::stdin().lock().read_to_end(&mut v)?;
        Ok(v)
    } else {
        std::fs::read(path)
    }
}

fn line_starts(text: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    text.split(|&b| b == b'\n').enumerate().map(|(i, l)| (i + 1, l.strip_suffix(b"\r").unwrap_or(l)))
}

/// `fastdate lint [--http] [options] [FILE...]`: every non-empty line must be one
/// valid date-time; reports `file:line:col: reason`.
pub fn lint(flags: &[String]) -> ExitCode {
    let (o, files) = match lint_opts(flags) {
        Ok(x) => x,
        Err(e) => crate::cli::usage_error(format_args!("lint: {e}")),
    };
    let now = Timestamp::now();
    let (mut n, mut bad) = (0u64, 0u64);
    for f in &files {
        let text = match read_input(f) {
            Ok(t) => t,
            Err(e) => crate::cli::fatal(format_args!("lint: {f}: {e}")),
        };
        for (ln, line) in line_starts(&text) {
            if line.is_empty() {
                continue;
            }
            n += 1;
            let err = if o.http {
                httpdate::parse_with(line, now, &HttpOptions::default()).err().map(|e| match e {
                    httpdate::HttpDateError::Syntax(p) => (p, format!("{e}")),
                    _ => (0, format!("{e}")),
                })
            } else {
                rfc3339::parse_with(line, &o.rfc).err().map(|e| (e.pos, format!("{:?}", e.kind)))
            };
            if let Some((pos, why)) = err {
                bad += 1;
                println!("{f}:{ln}:{}: {why}: {}", pos + 1, String::from_utf8_lossy(line));
            }
        }
    }
    eprintln!("lint: {n} values, {bad} invalid");
    if bad == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Start of something that looks like a date-time: `DDDD-DD-DD` + `T`/`t`/space + `DD:DD`.
fn looks_like(s: &[u8], i: usize) -> bool {
    let d = |k: usize| s.get(i + k).is_some_and(u8::is_ascii_digit);
    let c = |k: usize, b: u8| s.get(i + k) == Some(&b);
    (0..4).all(d)
        && c(4, b'-')
        && d(5)
        && d(6)
        && c(7, b'-')
        && d(8)
        && d(9)
        && matches!(s.get(i + 10), Some(b'T' | b't' | b' '))
        && d(11)
        && d(12)
        && c(13, b':')
        && d(14)
        && d(15)
        && (i == 0 || !s[i - 1].is_ascii_alphanumeric())
}

/// `fastdate scan [options] [FILE...]`: finds date-time-looking tokens in any text
/// and reports the ones a strict RFC 3339 parser rejects (and, with `--strict-space`,
/// the space-separated ones; with `--allow-local`, offset-less ones pass). Exit
/// status 1 if any.
pub fn scan(flags: &[String]) -> ExitCode {
    let strict_space = flags.iter().any(|f| f == "--strict-space");
    let allow_local = flags.iter().any(|f| f == "--allow-local");
    let rest: Vec<String> = flags.iter().filter(|f| *f != "--strict-space" && *f != "--allow-local").cloned().collect();
    let (o, files) = match lint_opts(&rest) {
        Ok(x) => x,
        Err(e) => crate::cli::usage_error(format_args!("scan: {e}")),
    };
    let (mut n, mut bad) = (0u64, 0u64);
    for f in &files {
        let text = match read_input(f) {
            Ok(t) => t,
            Err(e) => crate::cli::fatal(format_args!("scan: {f}: {e}")),
        };
        for (ln, line) in line_starts(&text) {
            let mut i = 0;
            while i + 16 <= line.len() {
                if !looks_like(line, i) {
                    i += 1;
                    continue;
                }
                // the token: date-time characters up to the first byte none of them uses
                let mut j = i + 16;
                while j < line.len() && matches!(line[j], b'0'..=b'9' | b':' | b'.' | b',' | b'+' | b'-' | b'Z' | b'z') {
                    j += 1;
                }
                let tok = &line[i..j];
                n += 1;
                let space = line[i + 10] == b' ';
                let mut opts = o.rfc;
                opts.space_separator = true;
                let verdict = match rfc3339::parse_with(tok, &opts) {
                    // a local date-time (TOML, ISO 8601) ends where the offset would start
                    Err(e) if e.kind == rfc3339::ParseErrorKind::Truncated && e.pos == tok.len() && tok.len() >= 19 => {
                        if allow_local {
                            None
                        } else {
                            Some("no offset (local date-time; --allow-local accepts it)".into())
                        }
                    }
                    Err(e) => Some(format!("{:?} at byte {}", e.kind, e.pos)),
                    Ok(_) if space && strict_space => Some("space separator (RFC 3339 ABNF requires T)".into()),
                    Ok(_) => None,
                };
                if let Some(why) = verdict {
                    bad += 1;
                    println!("{f}:{ln}:{}: {why}: {}", i + 1, String::from_utf8_lossy(tok));
                }
                i = j.max(i + 1);
            }
        }
    }
    eprintln!("scan: {n} date-times found, {bad} invalid");
    if bad == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

// ---------------------------------------------------------------------------------
// db-check: what PostgreSQL, SQLite, DuckDB and MariaDB do with a date.

/// `YYYY-MM-DD` with an optional sign (astronomical year, 0 = 1 BC), or a positive
/// year followed by ` BC` or ` (BC)`. Returns days since 1970-01-01.
fn parse_db_date(s: &str) -> Result<i64, String> {
    let t = s.trim();
    let (t, bc) = match t.strip_suffix(" (BC)").or_else(|| t.strip_suffix(" BC")) {
        Some(r) => (r.trim_end(), true),
        None => (t, false),
    };
    let bad = || format!("expected YYYY-MM-DD, -YYYY-MM-DD or YYYY-MM-DD BC, got {s:?}");
    let (neg, body) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let mut parts = body.splitn(3, '-');
    let (ys, ms, ds) = (parts.next().ok_or_else(bad)?, parts.next().ok_or_else(bad)?, parts.next().ok_or_else(bad)?);
    let digits = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
    if !digits(ys) || ys.len() > 13 || ms.len() != 2 || ds.len() != 2 || !digits(ms) || !digits(ds) || (bc && neg) {
        return Err(bad());
    }
    let y: i64 = ys.parse().map_err(|_| bad())?;
    let y = if bc {
        if y == 0 {
            return Err(format!("{s:?}: there is no year 0 BC"));
        }
        1 - y
    } else if neg {
        -y
    } else {
        y
    };
    let (m, d): (u8, u8) = (ms.parse().map_err(|_| bad())?, ds.parse().map_err(|_| bad())?);
    fastdate::db::days_of(y, m, d).ok_or_else(|| format!("{s:?}: not a date in the proleptic Gregorian calendar"))
}

const DB_INT: [&str; 4] = ["days since 2000-01-01", "iJD: Julian day x 86400000", "days since 1970-01-01", "TO_DAYS"];

pub fn db_check(args: &[String]) -> ExitCode {
    use fastdate::db::Db;
    let mut dbs: Vec<Db> = Db::ALL.to_vec();
    let mut rest = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--db" {
            let v = it.next().unwrap_or_else(|| crate::cli::usage_error("--db needs a list such as postgres,sqlite"));
            dbs = v
                .split(',')
                .map(|n| Db::from_name(n.trim()).unwrap_or_else(|| crate::cli::usage_error(format_args!("unknown database {n:?} (postgres, sqlite, duckdb, mariadb)"))))
                .collect();
        } else {
            rest.push(a.clone());
        }
    }
    let inputs = crate::cli::operands_or_lines(crate::cli::operands(rest), crate::USAGE);
    let mut all_stored = true;
    for (i, s) in inputs.iter().enumerate() {
        if i > 0 {
            println!();
        }
        let days = match parse_db_date(s) {
            Ok(d) => d,
            Err(e) => {
                println!("{e}");
                all_stored = false;
                continue;
            }
        };
        let (y, m, d) = fastdate::civil_from_days(days);
        let bc = if y <= 0 { format!(" = {:04}-{m:02}-{d:02} BC", 1 - y) } else { String::new() };
        let ys = if (0..=9999).contains(&y) { format!("{y:04}") } else { format!("{y:+05}") };
        println!("date      {ys}-{m:02}-{d:02}{bc}, day {days} from 1970-01-01");
        for &db in &dbs {
            let idx = Db::ALL.iter().position(|&x| x == db).unwrap();
            match (db.store(days), db.text(days)) {
                (Some(v), Some(t)) => {
                    let note = if db == Db::MariaDb && (1..60).contains(&v) { " (one more than the proleptic count: year 0 has no Feb 29 here)" } else { "" };
                    println!("{:<9} stored as {v} ({}){note}, prints {t}", db.name(), DB_INT[idx]);
                }
                _ => {
                    all_stored = false;
                    let (lo, hi) = db.range();
                    if db == Db::MariaDb && (lo..=hi).contains(&days) {
                        println!("{:<9} rejected: no 0000-02-29 (MariaDB's isleap(0) is false)", db.name());
                    } else {
                        println!("{:<9} out of range: {} ..= {}", db.name(), db.text(lo).unwrap(), db.text(hi).unwrap());
                    }
                }
            }
        }
    }
    if all_stored { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_forms() {
        assert_eq!(parse_epoch("0"), Timestamp::new(0, 0));
        assert_eq!(parse_epoch("-1.25"), Timestamp::new(-2, 750_000_000));
        assert_eq!(parse_epoch("1700000000123ms"), Timestamp::new(1_700_000_000, 123_000_000));
        assert_eq!(parse_epoch("-1ns"), Timestamp::new(-1, 999_999_999));
        assert_eq!(parse_epoch("@1.5"), Timestamp::new(1, 500_000_000));
        assert_eq!(parse_epoch("2024-01-01"), None);
    }
}
