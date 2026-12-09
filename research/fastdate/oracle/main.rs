//! fastdate oracle harness.
//!
//!   fastdate-oracle digests                  chrono/jiff digests of the shared streams
//!   fastdate-oracle conformance RFC.tsv HTTP.tsv   accept/reject table of Rust parsers
//!   fastdate-oracle bench                    format/parse throughput vs fastdate
mod streams;

use chrono::{DateTime, Datelike, FixedOffset, SecondsFormat, TimeZone, Utc};
use fastdate::sha256::{Sha256, hex};
use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn digest(lines: &[String]) -> String {
    let mut h = Sha256::new();
    for l in lines {
        h.update(l.as_bytes());
        h.update(b"\n");
    }
    let mut b = [0u8; 64];
    hex(&h.finish(), &mut b).to_string()
}

/// Two oracles per stream where both cover it; prints disagreements and the digest.
fn emit(name: &str, a: &[String], b: Option<(&str, &[Option<String>])>) {
    if let Some((bname, bl)) = b {
        let mut compared = 0;
        let mut diff = 0;
        for (x, y) in a.iter().zip(bl.iter()) {
            if let Some(y) = y {
                compared += 1;
                if x != y {
                    if diff < 3 {
                        eprintln!("{name}: chrono {x:?} vs {bname} {y:?}");
                    }
                    diff += 1;
                }
            }
        }
        eprintln!("{name}: chrono vs {bname}: {compared} compared, {diff} differ");
        assert_eq!(diff, 0, "oracles disagree on {name}");
    }
    println!("{name} {} {}", a.len(), digest(a));
}

fn system_time(s: i64) -> SystemTime {
    if s >= 0 { UNIX_EPOCH + Duration::from_secs(s as u64) } else { UNIX_EPOCH - Duration::from_secs(s.unsigned_abs()) }
}

fn digests() {
    println!("# stream count sha256   (research/fastdate/oracle: chrono 0.4.45, cross-checked with jiff 0.2.46 / httpdate 1.0.3)");
    let utc = streams::utc_secs();
    let a: Vec<String> =
        utc.iter().map(|&s| DateTime::<Utc>::from_timestamp(s, 0).unwrap().format("%Y-%m-%dT%H:%M:%SZ").to_string()).collect();
    let b: Vec<Option<String>> = utc.iter().map(|&s| Some(jiff::Timestamp::from_second(s).unwrap().to_string())).collect();
    emit("rfc3339-utc-secs", &a, Some(("jiff", &b)));

    let no = streams::nanos_offset();
    let a: Vec<String> = no
        .iter()
        .map(|&(s, ns, off)| {
            Utc.timestamp_opt(s, ns)
                .unwrap()
                .with_timezone(&FixedOffset::east_opt(off as i32 * 60).unwrap())
                .to_rfc3339_opts(SecondsFormat::Nanos, false)
        })
        .collect();
    let p = jiff::fmt::temporal::DateTimePrinter::new().precision(Some(9));
    let b: Vec<Option<String>> = no
        .iter()
        .map(|&(s, ns, off)| {
            let ts = jiff::Timestamp::new(s, ns as i32).unwrap();
            Some(p.timestamp_with_offset_to_string(&ts, jiff::tz::Offset::from_seconds(off as i32 * 60).unwrap()))
        })
        .collect();
    emit("rfc3339-nanos-offset", &a, Some(("jiff", &b)));
    let fixed = a;

    let sub = streams::sub_second();
    let a: Vec<String> =
        sub.iter().map(|&(s, ns)| Utc.timestamp_opt(s, ns).unwrap().to_rfc3339_opts(SecondsFormat::AutoSi, true)).collect();
    emit("rfc3339-autosi", &a, None);
    let a: Vec<String> = sub.iter().map(|&(s, ns)| jiff::Timestamp::new(s, ns as i32).unwrap().to_string()).collect();
    emit("rfc3339-trim", &a, None);

    let a: Vec<String> = utc
        .iter()
        .map(|&s| DateTime::<Utc>::from_timestamp(s, 0).unwrap().format("%a, %d %b %Y %H:%M:%S GMT").to_string())
        .collect();
    let b: Vec<Option<String>> =
        utc.iter().map(|&s| (s >= 0).then(|| httpdate::fmt_http_date(system_time(s)))).collect();
    emit("httpdate", &a, Some(("httpdate", &b)));

    let days = streams::civil_days();
    let a: Vec<String> = days
        .iter()
        .map(|&d| {
            let n = chrono::NaiveDate::from_num_days_from_ce_opt((d + 719_163) as i32).unwrap();
            format!("{} {} {}", n.year(), n.month(), n.day())
        })
        .collect();
    let b: Vec<Option<String>> = days
        .iter()
        .map(|&d| {
            let ts = jiff::Timestamp::from_second(d * 86_400).ok()?;
            let dt = ts.to_zoned(jiff::tz::TimeZone::UTC);
            Some(format!("{} {} {}", dt.year(), dt.month(), dt.day()))
        })
        .collect();
    emit("civil", &a, Some(("jiff", &b)));

    let a: Vec<String> = fixed
        .iter()
        .map(|s| {
            let t = DateTime::parse_from_rfc3339(s).unwrap();
            format!("{} {}", t.timestamp(), t.timestamp_subsec_nanos())
        })
        .collect();
    let b: Vec<Option<String>> = fixed
        .iter()
        .map(|s| {
            let t: jiff::Timestamp = s.parse().unwrap();
            // jiff splits negative instants toward zero; use floor + non-negative nanos
            let (mut secs, mut ns) = (t.as_second(), t.subsec_nanosecond());
            if ns < 0 {
                secs -= 1;
                ns += 1_000_000_000;
            }
            Some(format!("{secs} {ns}"))
        })
        .collect();
    emit("rfc3339-parse", &a, Some(("jiff", &b)));
}

/// Result of a parser on one input: None = rejected, Some(secs) = accepted.
type Parser = (&'static str, fn(&str) -> Option<i64>);

fn rfc_parsers() -> Vec<Parser> {
    vec![
        ("fastdate rfc3339::parse", |s| fastdate::rfc3339::parse_timestamp(s.as_bytes()).ok().map(|t| t.secs())),
        ("chrono DateTime::parse_from_rfc3339", |s| DateTime::parse_from_rfc3339(s).ok().map(|t| t.timestamp())),
        ("time OffsetDateTime::parse(Rfc3339)", |s| {
            time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok().map(|t| t.unix_timestamp())
        }),
        ("jiff Timestamp::from_str", |s| {
            // jiff splits negative instants toward zero; compare floor seconds
            s.parse::<jiff::Timestamp>().ok().map(|t| t.as_second() - (t.subsec_nanosecond() < 0) as i64)
        }),
        ("humantime parse_rfc3339 (UTC only)", |s| {
            humantime::parse_rfc3339(s).ok().map(|t| match t.duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_secs() as i64,
                Err(e) => -(e.duration().as_secs() as i64),
            })
        }),
        ("fasttime OffsetDateTime::from_str", |s| s.parse::<fasttime::OffsetDateTime>().ok().map(|t| t.unix_timestamp())),
    ]
}

fn http_parsers() -> Vec<Parser> {
    vec![
        ("fastdate httpdate::parse_imf_fixdate", |s| {
            fastdate::httpdate::parse_imf_fixdate(s.as_bytes()).ok().and_then(|d| d.to_timestamp()).map(|t| t.secs())
        }),
        ("httpdate parse_http_date", |s| {
            httpdate::parse_http_date(s).ok().map(|t| t.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(-1))
        }),
        ("chrono DateTime::parse_from_rfc2822 (RFC 2822 grammar, context only)", |s| DateTime::parse_from_rfc2822(s).ok().map(|t| t.timestamp())),
        ("time OffsetDateTime::parse(Rfc2822) (RFC 2822 grammar, context only)", |s| {
            time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc2822).ok().map(|t| t.unix_timestamp())
        }),
    ]
}

struct Tally {
    false_accept: BTreeMap<String, (usize, Vec<String>)>,
    false_reject: BTreeMap<String, (usize, Vec<String>)>,
    wrong_value: (usize, Vec<String>),
    n_valid: usize,
    n_invalid: usize,
}

fn run_corpus(path: &str, parsers: &[Parser], skip_class: &[&str]) -> Vec<(&'static str, Tally)> {
    let text = std::fs::read_to_string(path).expect("corpus");
    let rows: Vec<Vec<String>> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split('\t').map(str::to_string).collect())
        .filter(|r: &Vec<String>| !skip_class.contains(&r[1].as_str()))
        .collect();
    parsers
        .iter()
        .map(|(name, f)| {
            let mut t = Tally {
                false_accept: BTreeMap::new(),
                false_reject: BTreeMap::new(),
                wrong_value: (0, vec![]),
                n_valid: 0,
                n_invalid: 0,
            };
            for r in &rows {
                let (valid, class, input) = (r[0] == "valid", &r[1], &r[2]);
                let got = f(input);
                if valid {
                    t.n_valid += 1;
                    match got {
                        None => {
                            let e = t.false_reject.entry(class.clone()).or_default();
                            e.0 += 1;
                            if e.1.len() < 3 {
                                e.1.push(input.clone());
                            }
                        }
                        Some(secs) => {
                            let want: i64 = r[3].parse().unwrap();
                            // leap seconds: libraries map 23:59:60 differently; only compare others
                            let leap = input.contains(":60");
                            if !leap && secs != want {
                                t.wrong_value.0 += 1;
                                if t.wrong_value.1.len() < 3 {
                                    t.wrong_value.1.push(format!("{input} -> {secs} (want {want})"));
                                }
                            }
                        }
                    }
                } else {
                    t.n_invalid += 1;
                    if got.is_some() {
                        let e = t.false_accept.entry(class.clone()).or_default();
                        e.0 += 1;
                        if e.1.len() < 3 {
                            e.1.push(input.clone());
                        }
                    }
                }
            }
            (*name, t)
        })
        .collect()
}

fn report(title: &str, res: &[(&'static str, Tally)]) {
    println!("## {title}\n");
    println!("| parser | accepts invalid | rejects valid | wrong instant |");
    println!("|---|---|---|---|");
    for (name, t) in res {
        let fa: usize = t.false_accept.values().map(|v| v.0).sum();
        let fr: usize = t.false_reject.values().map(|v| v.0).sum();
        println!(
            "| {name} | {fa} / {} ({:.1}%) | {fr} / {} ({:.1}%) | {} |",
            t.n_invalid,
            100.0 * fa as f64 / t.n_invalid as f64,
            t.n_valid,
            100.0 * fr as f64 / t.n_valid as f64,
            t.wrong_value.0
        );
    }
    println!();
    for (name, t) in res {
        if t.false_accept.is_empty() && t.false_reject.is_empty() && t.wrong_value.0 == 0 {
            continue;
        }
        println!("### {name}\n");
        for (class, (n, ex)) in &t.false_accept {
            println!("- accepts invalid `{class}` ({n}): {}", ex.iter().map(|e| format!("`{e}`")).collect::<Vec<_>>().join(", "));
        }
        for (class, (n, ex)) in &t.false_reject {
            println!("- rejects valid `{class}` ({n}): {}", ex.iter().map(|e| format!("`{e}`")).collect::<Vec<_>>().join(", "));
        }
        if t.wrong_value.0 > 0 {
            println!("- wrong instant ({}): {}", t.wrong_value.0, t.wrong_value.1.join("; "));
        }
        println!();
    }
}

const WS: usize = 8192;

fn best(passes: usize, mut f: impl FnMut() -> u64) -> f64 {
    let mut b = f64::MAX;
    for _ in 0..7 {
        let t = Instant::now();
        for _ in 0..passes {
            black_box(f());
        }
        b = b.min(t.elapsed().as_nanos() as f64 / (passes * WS) as f64);
    }
    b
}

fn bench() {
    let passes = 300;
    let mut r = streams::Rng(42);
    let ts: Vec<i64> = (0..WS).map(|_| 1_577_836_800 + (r.next() % 315_576_000) as i64).collect();
    let mut rows: Vec<(String, f64)> = vec![];
    let mut s = String::with_capacity(64);
    use std::fmt::Write;
    rows.push((
        "format UTC seconds: fastdate rfc3339::format_utc_secs".into(),
        best(passes, || {
            let mut b = [0u8; 20];
            ts.iter().map(|&t| {
                fastdate::rfc3339::format_utc_secs(black_box(t), &mut b).unwrap();
                b[18] as u64
            }).sum()
        }),
    ));
    rows.push((
        "format UTC seconds: chrono to_rfc3339_opts(Secs, true)".into(),
        best(passes, || ts.iter().map(|&t| black_box(DateTime::<Utc>::from_timestamp(black_box(t), 0).unwrap().to_rfc3339_opts(SecondsFormat::Secs, true)).len() as u64).sum()),
    ));
    rows.push((
        "format UTC seconds: chrono format(\"%Y-%m-%dT%H:%M:%SZ\")".into(),
        best(passes / 10, || {
            ts.iter().map(|&t| {
                s.clear();
                write!(s, "{}", DateTime::<Utc>::from_timestamp(black_box(t), 0).unwrap().format("%Y-%m-%dT%H:%M:%SZ")).unwrap();
                black_box(&s).len() as u64
            }).sum()
        }),
    ));
    rows.push((
        "format UTC seconds: jiff Timestamp Display".into(),
        best(passes, || {
            ts.iter().map(|&t| {
                s.clear();
                write!(s, "{}", jiff::Timestamp::from_second(black_box(t)).unwrap()).unwrap();
                black_box(&s).len() as u64
            }).sum()
        }),
    ));
    rows.push((
        "format UTC seconds: time format(&Rfc3339)".into(),
        best(passes, || {
            ts.iter().map(|&t| {
                black_box(time::OffsetDateTime::from_unix_timestamp(black_box(t)).unwrap().format(&time::format_description::well_known::Rfc3339).unwrap()).len() as u64
            }).sum()
        }),
    ));
    rows.push((
        "format UTC seconds: humantime format_rfc3339_seconds".into(),
        best(passes, || {
            ts.iter().map(|&t| {
                s.clear();
                write!(s, "{}", humantime::format_rfc3339_seconds(system_time(black_box(t)))).unwrap();
                black_box(&s).len() as u64
            }).sum()
        }),
    ));
    rows.push((
        "format UTC seconds: fasttime OffsetDateTime Display".into(),
        best(passes, || {
            ts.iter().map(|&t| {
                s.clear();
                let dt = fasttime::DateTime::from_unix_timestamp(black_box(t), 0).unwrap();
                write!(s, "{}", fasttime::OffsetDateTime::from_utc(dt, fasttime::UtcOffset::from_seconds(0).unwrap())).unwrap();
                black_box(&s).len() as u64
            }).sum()
        }),
    ));
    let mut out = vec![0u8; 20 * WS];
    rows.push((
        format!("format UTC seconds: fastdate {}", fastdate::batch::kernel_name()),
        best(passes, || {
            fastdate::batch::format_rfc3339_utc(black_box(&ts), &mut out).unwrap();
            out[100] as u64
        }),
    ));
    let strs: Vec<String> = ts.iter().map(|&t| jiff::Timestamp::from_second(t).unwrap().to_string()).collect();
    rows.push((
        "parse UTC seconds: fastdate rfc3339::parse_timestamp".into(),
        best(passes, || strs.iter().map(|x| fastdate::rfc3339::parse_timestamp(black_box(x.as_bytes())).unwrap().secs() as u64).sum()),
    ));
    rows.push((
        "parse UTC seconds: chrono DateTime::parse_from_rfc3339".into(),
        best(passes, || strs.iter().map(|x| DateTime::parse_from_rfc3339(black_box(x)).unwrap().timestamp() as u64).sum()),
    ));
    rows.push((
        "parse UTC seconds: jiff Timestamp::from_str".into(),
        best(passes, || strs.iter().map(|x| black_box(x).parse::<jiff::Timestamp>().unwrap().as_second() as u64).sum()),
    ));
    rows.push((
        "parse UTC seconds: time parse(&Rfc3339)".into(),
        best(passes, || {
            strs.iter().map(|x| time::OffsetDateTime::parse(black_box(x), &time::format_description::well_known::Rfc3339).unwrap().unix_timestamp() as u64).sum()
        }),
    ));
    rows.push((
        "parse UTC seconds: humantime parse_rfc3339".into(),
        best(passes, || strs.iter().map(|x| humantime::parse_rfc3339(black_box(x)).unwrap().duration_since(UNIX_EPOCH).unwrap().as_secs()).sum()),
    ));
    let h: Vec<String> = ts.iter().map(|&t| httpdate::fmt_http_date(system_time(t))).collect();
    rows.push((
        "format HTTP-date: fastdate httpdate::format".into(),
        best(passes, || {
            let mut b = [0u8; 29];
            ts.iter().map(|&t| {
                fastdate::httpdate::format(black_box(t), &mut b).unwrap();
                b[20] as u64
            }).sum()
        }),
    ));
    rows.push(("format HTTP-date: httpdate fmt_http_date".into(), best(passes, || ts.iter().map(|&t| black_box(httpdate::fmt_http_date(system_time(black_box(t)))).len() as u64).sum())));
    rows.push((
        "parse HTTP-date: fastdate httpdate::parse_imf_fixdate".into(),
        best(passes, || h.iter().map(|x| fastdate::httpdate::parse_imf_fixdate(black_box(x.as_bytes())).unwrap().hour as u64).sum()),
    ));
    rows.push((
        "parse HTTP-date: httpdate parse_http_date".into(),
        best(passes, || h.iter().map(|x| httpdate::parse_http_date(black_box(x)).unwrap().duration_since(UNIX_EPOCH).unwrap().as_secs()).sum()),
    ));
    let days: Vec<i64> = ts.iter().map(|t| t.div_euclid(86_400)).collect();
    rows.push(("days -> civil: fastdate civil_from_days".into(), best(passes, || days.iter().map(|&d| fastdate::civil_from_days(black_box(d)).0 as u64).sum())));
    rows.push((
        "days -> civil: chrono NaiveDate::from_num_days_from_ce_opt".into(),
        best(passes, || days.iter().map(|&d| chrono::NaiveDate::from_num_days_from_ce_opt(black_box(d) as i32 + 719_163).unwrap().year() as u64).sum()),
    ));
    rows.push((
        "days -> civil: fasttime Date::from_days_since_unix_epoch".into(),
        best(passes, || days.iter().map(|&d| fasttime::Date::from_days_since_unix_epoch(black_box(d)).unwrap().year as u64).sum()),
    ));
    println!("| operation (ns per value, best of 7, {WS}-value working set) | ns |\n|---|---|");
    for (n, v) in rows {
        println!("| {n} | {v:.1} |");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("digests") => digests(),
        Some("conformance") => {
            let res = run_corpus(&args[2], &rfc_parsers(), &[]);
            report("RFC 3339 (crates/fastdate/tests/data/rfc3339_corpus.tsv)", &res);
            // obsolete forms are valid HTTP-dates (RFC 9110 requires accepting them); the
            // corpus labels IMF-fixdate only, so they are left out for other parsers
            let res = run_corpus(&args[3], &http_parsers(), &["obsolete"]);
            report("HTTP-date, IMF-fixdate (crates/fastdate/tests/data/httpdate_corpus.tsv)", &res);
        }
        Some("bench") => bench(),
        _ => eprintln!("usage: fastdate-oracle digests | conformance RFC.tsv HTTP.tsv | bench"),
    }
}
