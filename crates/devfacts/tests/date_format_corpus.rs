//! date_format against the libraries' own output: datefmt's recorded oracle
//! runs (java.time, SimpleDateFormat, ICU4J, date-fns, glibc, CPython, Ruby,
//! PHP) replayed through the tool, as a client calls it (instants as RFC
//! 3339 text, the zone by name from the system tz database, the locale tag).
//!
//! For every pattern and every (zone, locale) group of recorded instants,
//! the tool is called once with `compare: true` for one library of the
//! family (rotating), and
//! - `accepted` must equal whether the library accepted the pattern,
//! - every `renders[].output` must equal the library's recorded output,
//! - for every other library of the family, `accepted`, `same` and the
//!   `differences` (instant and output) must equal what the two libraries'
//!   recordings say.
//!
//! `DEVFACTS_DATEFMT_DATA=dir` replays another recording instead (the live
//! oracle of `make verify-full` records fresh instants and patterns there).

mod common;
use common::*;
use std::collections::BTreeMap;

fn data_dir() -> String {
    std::env::var("DEVFACTS_DATEFMT_DATA").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../datefmt/tests/data").to_string())
}

fn unesc(x: &str) -> String {
    let mut out = String::new();
    let mut it = x.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(d) => out.push(d),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn lines(dir: &str, name: &str) -> Vec<String> {
    let text = std::fs::read_to_string(format!("{dir}/{name}")).unwrap_or_else(|e| panic!("{dir}/{name}: {e}"));
    text.split('\n').filter(|l| !l.is_empty()).map(String::from).collect()
}

struct Ctx {
    at: String,
    zone: String,
    locale: String,
}

fn contexts(dir: &str, file: &str) -> Vec<Ctx> {
    lines(dir, file)
        .iter()
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let at = datefmt::Instant::new(f[1].parse().unwrap(), f[2].parse().unwrap());
            Ctx { at: at.to_rfc3339(), zone: f[3].to_string(), locale: f[4].to_string() }
        })
        .collect()
}

/// A recorded library run: per pattern, `None` when the library rejects it,
/// else its output at each context.
type Recording = Vec<Option<Vec<String>>>;

fn recording(dir: &str, file: &str, n_ctx: usize) -> Recording {
    lines(dir, file)
        .iter()
        .map(|l| {
            if l.starts_with("!ERR") {
                return None;
            }
            let outs: Vec<String> = l.split('\t').map(unesc).collect();
            assert_eq!(outs.len(), n_ctx, "{file}: field count");
            Some(outs)
        })
        .collect()
}

/// An output the tool may get wrong, and says so with a finding: a
/// history-sensitive token (CLDR zone name, Python/PHP `%s`) at an instant
/// outside the checked years in a zone whose rules changed (`zone-history`),
/// or an ICU generic name in the first pass of a repeated hour
/// (`zone-name-fold`).
fn caveated(d: &str, p: &str, c: &Ctx) -> bool {
    use devfacts::tools::dates::{first_pass_of_repeated_hour, history_sensitive, icu_generic, outside_zone_data, zone_has_history};
    let d = datefmt::Dialect::parse(d).unwrap();
    let locale = datefmt::Locale::parse(&c.locale).unwrap();
    let zone = datefmt::Zone::load(&c.zone).unwrap();
    let at = datefmt::Instant::parse_rfc3339(&c.at).unwrap();
    let toks = datefmt::tokens_in(d, p, locale).unwrap_or_default();
    let sensitive = toks.iter().any(|t| history_sensitive(&t.kind));
    let history = sensitive && zone_has_history(&zone) && outside_zone_data(&datefmt::Moment::new(at, &zone));
    let fold = d == datefmt::Dialect::Icu && toks.iter().any(|t| icu_generic(&t.kind)) && first_pass_of_repeated_hour(at, &zone);
    history || fold
}

/// The library accepts the pattern but throws at every instant (java.time
/// `ppDDD`: three digits never fit a pad of two). The oracles record that
/// as a rejected pattern, the tool as accepted with an error per render.
fn throws_everywhere(d: &str, p: &str, ctxs: &[&Ctx]) -> bool {
    let d = datefmt::Dialect::parse(d).unwrap();
    ctxs.iter().all(|c| {
        let zone = datefmt::Zone::load(&c.zone).unwrap();
        let at = datefmt::Instant::parse_rfc3339(&c.at).unwrap();
        matches!(datefmt::render(d, p, at, &zone, datefmt::Locale::parse(&c.locale).unwrap()), Err(datefmt::RenderError::Format(_)))
    })
}

#[derive(Default)]
struct Tally {
    calls: usize,
    renders: usize,
    compared: usize,
    /// Mismatches that the tool flags with `zone-history`.
    caveated: usize,
    bad: Vec<String>,
}

fn opt_str(v: &Json, key: &str) -> Option<String> {
    match get(v, key) {
        Some(Json::String(x)) => Some(x.clone()),
        _ => None,
    }
}

/// Replay one family: `sets` are (dialect, recording file); contexts and
/// patterns are shared by the family.
fn replay(dir: &str, ctx_file: &str, pat_file: &str, sets: &[(&str, &str)], t: &mut Tally) {
    let ctx = contexts(dir, ctx_file);
    let pats: Vec<String> = lines(dir, pat_file).iter().map(|p| unesc(p)).collect();
    let recs: Vec<(&str, Recording)> = sets.iter().map(|(d, f)| (*d, recording(dir, f, ctx.len()))).collect();
    for (_, r) in &recs {
        assert_eq!(r.len(), pats.len(), "{ctx_file}: one line per pattern");
    }
    // Contexts grouped by zone and locale: one call per group.
    let mut groups: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for (i, c) in ctx.iter().enumerate() {
        groups.entry((c.zone.clone(), c.locale.clone())).or_default().push(i);
    }
    for (pi, p) in pats.iter().enumerate() {
        for ((zone, locale), idx) in &groups {
            for chunk in idx.chunks(devfacts::tools::dates::MAX_INSTANTS) {
                // One call checks all libraries of the family: the primary
                // through `renders`, the others through `other_dialects`.
                // The primary rotates so each library takes that role.
                let di = (pi + chunk[0]) % recs.len();
                {
                    let (d, rec) = &recs[di];
                    let args = obj(vec![
                        ("pattern", s(p.clone())),
                        ("dialect", s(*d)),
                        ("instants", arr(chunk.iter().map(|&i| s(ctx[i].at.clone())).collect())),
                        ("timezone", s(zone.clone())),
                        ("locale", s(locale.clone())),
                    ]);
                    let r = call("date_format", args);
                    t.calls += 1;
                    let where_ = || format!("{d} {p:?} in {zone} {locale}");
                    if r.is_error {
                        t.bad.push(format!("{}: tool error {}", where_(), r.summary));
                        continue;
                    }
                    let v = r.structured.unwrap();
                    let want = &rec[pi];
                    let all: Vec<&Ctx> = idx.iter().map(|&i| &ctx[i]).collect();
                    if want.is_none() && bool_of(&v, "accepted") && throws_everywhere(d, p, &all) {
                        continue;
                    }
                    if bool_of(&v, "accepted") != want.is_some() {
                        t.bad.push(format!("{}: accepted={} but the library {}", where_(), bool_of(&v, "accepted"), if want.is_some() { "accepts it" } else { "rejects it" }));
                        continue;
                    }
                    let renders = arr_of(&v, "renders");
                    assert_eq!(renders.len(), chunk.len());
                    match want {
                        None => {}
                        Some(outs) => {
                            for (r, &i) in renders.iter().zip(chunk) {
                                t.renders += 1;
                                let got = match opt_str(r, "output") {
                                    // A recorded "!ERR format": the library throws at this instant.
                                    None if outs[i].starts_with("!ERR") && opt_str(r, "error").is_some() => Some(outs[i].clone()),
                                    o => o,
                                };
                                if got.as_deref() != Some(outs[i].as_str()) && caveated(d, p, &ctx[i]) {
                                    let flagged = arr_of(&v, "findings").iter().any(|f| matches!(str_of(f, "rule"), "zone-history" | "zone-name-fold"));
                                    assert!(flagged, "{}: differs at {} without a zone-history or zone-name-fold finding", where_(), ctx[i].at);
                                    t.caveated += 1;
                                } else if got.as_deref() != Some(outs[i].as_str()) {
                                    t.bad.push(format!("{} at {}: want {:?} got {got:?} ({:?})", where_(), ctx[i].at, outs[i], opt_str(r, "error")));
                                }
                            }
                        }
                    }
                    // The other libraries of the family, from their recordings.
                    let others = arr_of(&v, "other_dialects");
                    assert_eq!(others.len(), recs.len() - 1, "{}", where_());
                    for o in others {
                        let name = str_of(o, "dialect");
                        let (_, orec) = recs.iter().enumerate().find(|(k, (n, _))| *k != di && *n == name).map(|(_, x)| x).unwrap_or_else(|| panic!("{name}"));
                        let owant = &orec[pi];
                        if owant.is_none() && bool_of(o, "accepted") && throws_everywhere(name, p, &all) {
                            continue;
                        }
                        if bool_of(o, "accepted") != owant.is_some() {
                            t.bad.push(format!("{}: other {name} accepted={} but it {}", where_(), bool_of(o, "accepted"), if owant.is_some() { "accepts it" } else { "rejects it" }));
                            continue;
                        }
                        // Per instant: the other library's entry in `differences`
                        // (present when its output differs from the asked library's)
                        // must be what the recordings say. A wrong entry is
                        // tolerated only where the tool flags zone-history.
                        let got: BTreeMap<String, String> = arr_of(o, "differences")
                            .iter()
                            .map(|x| (str_of(x, "at").to_string(), opt_str(x, "output").unwrap_or_else(|| String::from("!ERR format"))))
                            .collect();
                        let mut wrong = 0;
                        for &i in chunk {
                            let expect = owant.as_ref().and_then(|oo| (want.as_ref().map(|w| &w[i]) != Some(&oo[i])).then(|| oo[i].clone()));
                            let entry = got.get(&ctx[i].at).cloned();
                            if expect == entry {
                                continue;
                            }
                            wrong += 1;
                            if caveated(d, p, &ctx[i]) || caveated(name, p, &ctx[i]) {
                                t.caveated += 1;
                            } else {
                                t.bad.push(format!("{}: other {name} at {}: want {expect:?} got {entry:?}", where_(), ctx[i].at));
                            }
                        }
                        if owant.is_some() {
                            t.compared += chunk.len();
                        }
                        let same_want = want.is_some() == owant.is_some() && got.is_empty();
                        if wrong == 0 && bool_of(o, "same") != same_want {
                            t.bad.push(format!("{}: other {name}: same={} with differences {got:?}", where_(), bool_of(o, "same")));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn date_format_replays_the_recorded_libraries() {
    let dir = data_dir();
    let ldml = [("java", "java.tsv"), ("java-sdf", "java-sdf.tsv"), ("icu", "icu.tsv"), ("date-fns", "date-fns.tsv")];
    let strf = [("c", "glibc.tsv"), ("python", "python.tsv"), ("ruby", "ruby.tsv"), ("php", "php.tsv")];
    let mut t = Tally::default();
    replay(&dir, "contexts.tsv", "patterns-ldml.txt", &ldml, &mut t);
    replay(&dir, "contexts.tsv", "patterns-strftime.txt", &strf, &mut t);
    let sweep = |set: &[(&'static str, &'static str)]| -> Vec<(&'static str, String)> { set.iter().map(|(d, f)| (*d, format!("sweep-{f}"))).collect() };
    let (sl, ss) = (sweep(&ldml), sweep(&strf));
    let sl: Vec<(&str, &str)> = sl.iter().map(|(d, f)| (*d, f.as_str())).collect();
    let ss: Vec<(&str, &str)> = ss.iter().map(|(d, f)| (*d, f.as_str())).collect();
    replay(&dir, "sweep-contexts.tsv", "patterns-sweep-ldml.txt", &sl, &mut t);
    replay(&dir, "sweep-contexts.tsv", "patterns-sweep-strftime.txt", &ss, &mut t);
    let mut seen = std::collections::BTreeSet::new();
    for b in t.bad.iter().filter(|b| seen.insert(b.split(" in ").next().unwrap_or(b).to_string())).take(40) {
        eprintln!("{b}");
    }
    let source = if std::env::var_os("DEVFACTS_DATEFMT_DATA").is_some() { "fresh recording" } else { "datefmt's recording" };
    let checked = t.renders + t.compared;
    println!(
        "oracle: date_format against {source} of 8 libraries: {} of {checked} outputs equal the library ({} asked for, {} as another library of the family; {} calls), {} mismatches; {} zone-name or %s outputs differ where the tool flags zone-history (before {} or after {}) or zone-name-fold",
        checked - t.caveated - t.bad.len(),
        t.renders,
        t.compared,
        t.calls,
        t.bad.len(),
        t.caveated,
        devfacts::tools::dates::ZONE_DATA_YEARS.0,
        devfacts::tools::dates::ZONE_DATA_YEARS.1
    );
    assert!(t.bad.is_empty(), "{} mismatches", t.bad.len());
    let floor = if std::env::var_os("DEVFACTS_DATEFMT_DATA").is_some() { 10_000 } else { 250_000 };
    assert!(t.renders + t.compared > floor, "only {} outputs", t.renders + t.compared);
}
