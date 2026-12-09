//! OP-10 commands: the Go date certificate, its mutants, and the model side of the
//! comparison with real Go (research/fastdate/gotime/harness).

use fastdate::gotime::{GO, GoConsts, GoTime};
use fastdate::gotime_proof::{self, Calendar, MUTANT_NAMES, Mutant, SplitMix};
use fastdate::sha256::{self, Sha256};
use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::time::Instant;

fn fields(s: &str) -> Vec<(&str, &str)> {
    s.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).filter_map(|l| l.split_once(" = ").map(|(k, v)| (k.trim(), v.trim()))).collect()
}

pub fn gen_cert() -> ExitCode {
    let t = Instant::now();
    let cal = Calendar::new();
    let d = gotime_proof::derive(&GO, &cal, false);
    print!("{}", d.text());
    for m in &d.mismatches {
        eprintln!("gotime-cert: {m}");
    }
    eprintln!("gotime-cert: {} evaluations, {} mismatches, {:.2} s", d.evaluations, d.mismatches.len(), t.elapsed().as_secs_f64());
    if d.mismatches.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

pub fn check_cert(path: &str) -> ExitCode {
    let file = match std::fs::read_to_string(path) {
        Ok(f) => f,
        Err(e) => crate::cli::fatal(format_args!("check-gotime: {path}: {e}")),
    };
    let t = Instant::now();
    let cal = Calendar::new();
    let d = gotime_proof::derive(&GO, &cal, false);
    let text = d.text();
    let (want, got) = (fields(&file), fields(&text));
    let mut ok = want == got;
    if !ok {
        for (w, g) in want.iter().zip(got.iter()) {
            if w != g {
                eprintln!("check-gotime: certificate says {} = {}, derived {} = {}", w.0, w.1, g.0, g.1);
            }
        }
        if want.len() != got.len() {
            eprintln!("check-gotime: {} fields in the certificate, {} derived", want.len(), got.len());
        }
    }
    for m in &d.mismatches {
        eprintln!("check-gotime: {m}");
        ok = false;
    }
    let get = |k: &str| d.get(k).unwrap_or("?");
    for (k, v) in [
        ("k1_mismatches", "0"),
        ("k2_mismatches", "0"),
        ("t1_boundary_mismatches", "0"),
        ("t2_mismatches", "0"),
        ("t2_pre_epoch_correct", "0"),
        ("t2_pre_epoch_period_mismatches", "0"),
        ("side_conditions", "ok"),
    ] {
        if get(k) != v {
            eprintln!("check-gotime: {k} = {}", get(k));
            ok = false;
        }
    }
    println!(
        "check-gotime: {} evaluations over 146097 residues (K1 absDays->date, K2 dateToAbsDays, T1 Unix->Date, T2 Date->Unix): \
         {} mismatches, certificate {}, {:.2} s: {}",
        d.evaluations,
        d.mismatches.len(),
        if want == got { "matches" } else { "DIFFERS" },
        t.elapsed().as_secs_f64(),
        if ok { "PROVED" } else { "FAILED" }
    );
    println!("check-gotime: time.Unix(s, 0).Date() and time.Date(...).Unix() are correct for {}", get("t1_instants"));
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Every constant moved by one (absoluteYears by 400, the smallest change Go
/// compiles). Prints one verdict per mutant; the Makefile diffs the table with
/// proofs/gotime-mutants.txt.
pub fn mutants() -> ExitCode {
    let t = Instant::now();
    let cal = Calendar::new();
    let base = gotime_proof::derive(&GO, &cal, false);
    let mut caught = 0;
    let mut n = 0;
    for name in MUTANT_NAMES {
        let step = if name == "absolute_years" { 400 } else { 1 };
        for delta in [-step, step] {
            let c = gotime_proof::mutate(Mutant { name, delta });
            let d = gotime_proof::derive(&c, &cal, true);
            n += 1;
            let side_ok = d.get("side_conditions") == Some("ok");
            let verdict = match d.mismatches.first() {
                Some(m) => {
                    caught += 1;
                    format!("counterexample  {m}")
                }
                None if !side_ok => String::from("no counterexample found, but the proof's side conditions fail: not proved"),
                None => {
                    // no mismatch: does it at least claim the same range?
                    let differs: Vec<&str> = ["k1_first_wrong", "k2_dates", "t1_instants"].into_iter().filter(|k| d.get(k) != base.get(k)).collect();
                    if differs.is_empty() { String::from("equivalent on the whole range") } else { format!("correct, other range ({})", differs.join(", ")) }
                }
            };
            println!("{name} {delta:+}: {verdict}");
        }
    }
    eprintln!("gotime-mutants: {caught} of {n} mutants give a counterexample, {:.1} s", t.elapsed().as_secs_f64());
    ExitCode::SUCCESS
}

/// `gotime-exhaustive LO HI`: every absDays in LO..=HI against a stepped calendar.
pub fn exhaustive(args: &[String]) -> ExitCode {
    let n = |i: usize| args.get(i).and_then(|s| s.parse::<u64>().ok());
    let (Some(lo), Some(hi)) = (n(0), n(1)) else {
        crate::cli::usage_error("gotime-exhaustive needs LO HI");
    };
    if lo > hi || hi > gotime_proof::K1_HI {
        crate::cli::usage_error(format_args!("gotime-exhaustive: need LO <= HI <= {}", gotime_proof::K1_HI));
    }
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let t = Instant::now();
    let cal = Calendar::new();
    let (count, bad) = gotime_proof::exhaustive(&cal, lo, hi, threads);
    println!(
        "gotime-exhaustive: absDays {lo}..={hi}: {count} days of date/yearYday/weekday against a stepped calendar, {bad} mismatches, {:.1} s on {threads} threads",
        t.elapsed().as_secs_f64()
    );
    if bad == 0 && count == hi - lo + 1 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// One harness case: `U sec nsec off` or `D y m d hh mi ss ns off`, `off` = `utc` or seconds.
#[derive(Clone, Copy, Debug)]
pub enum Case {
    U { sec: i64, nsec: i64, off: Option<i64> },
    D { y: i64, m: i64, d: i64, hh: i64, mi: i64, ss: i64, ns: i64, off: Option<i64> },
}

fn off_str(o: Option<i64>) -> String {
    o.map_or(String::from("utc"), |v| v.to_string())
}

impl Case {
    fn input(&self) -> String {
        match *self {
            Case::U { sec, nsec, off } => format!("U {sec} {nsec} {}", off_str(off)),
            Case::D { y, m, d, hh, mi, ss, ns, off } => format!("D {y} {m} {d} {hh} {mi} {ss} {ns} {}", off_str(off)),
        }
    }
    fn parse(line: &str) -> Option<Case> {
        let w: Vec<&str> = line.split_whitespace().collect();
        let off = |s: &str| if s == "utc" { Some(None) } else { s.parse().ok().map(Some) };
        let n = |s: &str| s.parse::<i64>().ok();
        match (w.first().copied(), w.len()) {
            (Some("U"), 4) => Some(Case::U { sec: n(w[1])?, nsec: n(w[2])?, off: off(w[3])? }),
            (Some("D"), 9) => Some(Case::D { y: n(w[1])?, m: n(w[2])?, d: n(w[3])?, hh: n(w[4])?, mi: n(w[5])?, ss: n(w[6])?, ns: n(w[7])?, off: off(w[8])? }),
            _ => None,
        }
    }
    /// The case followed by what the transcription computes, in the harness's format.
    fn run(&self, c: &GoConsts) -> String {
        match *self {
            Case::U { sec, nsec, off } => {
                let t = GoTime::unix(c, sec, nsec, off);
                let (y, m, d) = t.ymd(c);
                let (iy, iw) = t.iso_week(c);
                let (hh, mi, ss) = t.clock(c);
                format!("{} -> {y} {m} {d} {} {} {iy} {iw} {hh} {mi} {ss} {}", self.input(), t.year_day(c), t.weekday(c), t.unix_sec(c))
            }
            Case::D { y, m, d, hh, mi, ss, ns, off } => {
                let t = GoTime::date(c, y, m, d, hh, mi, ss, ns, off);
                let (y2, m2, d2) = t.ymd(c);
                format!("{} -> {} {} {y2} {m2} {d2}", self.input(), t.unix_sec(c), t.nsec)
            }
        }
    }
}

/// The random cases; research/fastdate/gotime/harness/main.go generates the same.
pub fn random_case(r: &mut SplitMix, i: u64) -> Case {
    let (a, b, c) = (r.next(), r.next(), r.next());
    let lo = GO.absolute_to_unix();
    let off = match (a >> 16) % 4 {
        1 => Some(((c >> 40) % 100_001) as i64 - 50_000),
        2 => Some((c as i64) >> 30),
        _ => None,
    };
    if i.is_multiple_of(2) {
        let sec = match a % 8 {
            0 | 1 => b as i64,
            2 => lo.wrapping_add((b as i64) >> 30),
            3 => i64::MAX.wrapping_sub((b >> 31) as i64),
            4 => i64::MIN.wrapping_add((b >> 31) as i64),
            5 => (b as i64) >> 20,
            6 => (b as i64) >> 32,
            _ => (b as i64) >> 1,
        };
        let nsec = if (a >> 8) % 4 == 0 { (c as i64) >> 20 } else { (c % 1_000_000_000) as i64 };
        Case::U { sec, nsec, off }
    } else {
        let y = match a % 6 {
            0 => (b as i64) >> 24,
            1 => -292_277_022_400 + ((b as i64) >> 52),
            2 => 292_277_026_596 + ((b as i64) >> 52),
            3 => (b as i64) >> 50,
            4 => b as i64,
            _ => -292_277_022_400 - (b >> 55) as i64,
        };
        let (mut m, mut d, mut hh) = (1 + (c % 12) as i64, 1 + ((c >> 8) % 31) as i64, ((c >> 16) % 24) as i64);
        let (mi, ss, ns) = (((c >> 24) % 60) as i64, ((c >> 32) % 60) as i64, (c >> 40) as i64);
        if (a >> 8) % 8 == 0 {
            d = ((c >> 20) % 1000) as i64 - 500;
            hh = ((c >> 30) % 100) as i64 - 50;
            m = ((c >> 50) % 40) as i64 - 20;
        }
        Case::D { y, m, d, hh, mi, ss, ns, off }
    }
}

/// Is the transcription right on this case, and does the theorem say it should be?
/// `None` when the case has no single right answer (unnormalized or invalid fields).
fn judge(cal: &Calendar, case: &Case) -> Option<(bool, bool)> {
    let c = &GO;
    let u2a = c.unix_to_absolute() as i128;
    let unix0 = cal.unix_epoch();
    let abs0 = cal.march0(-(c.absolute_years as i128), 3, 1)?;
    match *case {
        Case::U { sec, nsec, off } => {
            let inst = sec as i128 + (nsec as i128).div_euclid(1_000_000_000);
            let local = inst + off.unwrap_or(0) as i128;
            let t = GoTime::unix(c, sec, nsec, off);
            let a = (local + u2a).div_euclid(86_400);
            let tr = gotime_proof::truth(cal, abs0, a, true);
            let (y, m, d) = t.ymd(c);
            let (iy, iw) = t.iso_week(c);
            let g = [y, m, d, t.year_day(c), t.weekday(c), iy, iw];
            let sod = (local + u2a).rem_euclid(86_400);
            let (hh, mi, ss) = t.clock(c);
            let right = g.iter().zip(tr.iter()).all(|(x, y)| *x as i128 == *y)
                && (hh as i128, mi as i128, ss as i128) == (sod / 3600, sod % 3600 / 60, sod % 60)
                && t.unix_sec(c) as i128 == inst;
            let inside = (i64::MIN as i128..=i64::MAX as i128).contains(&inst) && local + u2a >= 0 && local + u2a < 1 << 64;
            Some((right, inside))
        }
        Case::D { y, m, d, hh, mi, ss, ns, off } => {
            if !(0..24).contains(&hh) || !(0..60).contains(&mi) || !(0..60).contains(&ss) || !(0..1_000_000_000).contains(&ns) {
                return None;
            }
            let day = cal.march0(y as i128, u8::try_from(m).ok()?, u8::try_from(d).ok()?)?;
            let local = (day - unix0) * 86_400 + (hh * 3600 + mi * 60 + ss) as i128;
            let unix = local - off.unwrap_or(0) as i128;
            let t = GoTime::date(c, y, m, d, hh, mi, ss, ns, off);
            let rt_inside = local + u2a >= 0 && local + u2a < 1 << 64;
            let right = t.unix_sec(c) as i128 == unix && (!rt_inside || t.ymd(c) == (y, m, d));
            let inside = day >= abs0 && (i64::MIN as i128..=i64::MAX as i128).contains(&unix);
            Some((right, inside))
        }
    }
}

#[derive(Default)]
struct Tally {
    n: u64,
    judged: u64,
    inside_right: u64,
    inside_wrong: u64,
    outside_right: u64,
    outside_wrong: u64,
}

impl Tally {
    fn add(&mut self, j: Option<(bool, bool)>) {
        self.n += 1;
        if let Some((right, inside)) = j {
            self.judged += 1;
            match (inside, right) {
                (true, true) => self.inside_right += 1,
                (true, false) => self.inside_wrong += 1,
                (false, true) => self.outside_right += 1,
                (false, false) => self.outside_wrong += 1,
            }
        }
    }
    fn report(&self, what: &str) -> ExitCode {
        eprintln!(
            "gotime-model {what}: {} cases, {} with a calendar answer: inside the proved range {} right / {} wrong, outside {} right / {} wrong",
            self.n, self.judged, self.inside_right, self.inside_wrong, self.outside_right, self.outside_wrong
        );
        if self.inside_wrong == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
    }
}

/// `gotime-model random N SEED [--print]` or `gotime-model lines FILE`.
pub fn model(args: &[String]) -> ExitCode {
    let cal = Calendar::new();
    let mut tally = Tally::default();
    let out = std::io::stdout();
    let mut out = std::io::BufWriter::new(out.lock());
    match args.first().map(String::as_str) {
        Some("random") => {
            let n: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10_000_000);
            let seed: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            let print = args.iter().any(|a| a == "--print");
            let t = Instant::now();
            let mut r = SplitMix(seed);
            let mut h = Sha256::new();
            for i in 0..n {
                let case = random_case(&mut r, i);
                let line = case.run(&GO);
                h.update(line.as_bytes());
                h.update(b"\n");
                if print {
                    writeln!(out, "{line}").ok();
                }
                tally.add(judge(&cal, &case));
            }
            let mut hex = [0u8; 64];
            writeln!(out, "cases {n} seed {seed} sha256 {}", sha256::hex(&h.finish(), &mut hex)).ok();
            out.flush().ok();
            eprintln!("gotime-model: {:.1} s", t.elapsed().as_secs_f64());
            tally.report("random")
        }
        Some("lines") => {
            let path = args.get(1).map(String::as_str).unwrap_or("-");
            let input: Box<dyn BufRead> = if path == "-" {
                Box::new(std::io::BufReader::new(std::io::stdin()))
            } else {
                match std::fs::File::open(path) {
                    Ok(f) => Box::new(std::io::BufReader::new(f)),
                    Err(e) => crate::cli::fatal(format_args!("gotime-model: {path}: {e}")),
                }
            };
            for line in input.lines().map_while(Result::ok) {
                if line.trim().is_empty() || line.starts_with('#') {
                    continue;
                }
                let Some(case) = Case::parse(&line) else {
                    crate::cli::fatal(format_args!("gotime-model: cannot parse {line:?}"));
                };
                writeln!(out, "{}", case.run(&GO)).ok();
                tally.add(judge(&cal, &case));
            }
            out.flush().ok();
            tally.report("lines")
        }
        _ => crate::cli::usage_error("gotime-model needs 'random N SEED [--print]' or 'lines FILE'"),
    }
}

/// The boundary cases: every limit the certificate names, with neighbours, in
/// UTC and in fixed zones.
pub fn boundaries() -> ExitCode {
    let lo = GO.absolute_to_unix();
    let ay = GO.absolute_years as i64;
    let mut cases = Vec::new();
    let offs = [None, Some(0), Some(-50_400), Some(-3600), Some(3600), Some(50_400), Some(86_400 * 400)];
    let secs: Vec<i64> = [
        lo,
        lo + 1,
        lo - 1,
        lo + 86_399,
        lo + 86_400,
        lo - 86_400,
        lo + 59 * 86_400,
        lo + 60 * 86_400,
        lo + 365 * 86_400,
        i64::MIN,
        i64::MIN + 1,
        i64::MAX,
        i64::MAX - 1,
        i64::MAX - 86_400,
        i64::MAX - GO.unix_to_internal(),
        i64::MAX - GO.unix_to_internal() + 1,
        -1,
        0,
        1,
        951_782_400,
        253_402_300_799,
        253_402_300_800,
        -62_135_596_800,
        -62_135_596_801,
    ]
    .to_vec();
    for &s in &secs {
        for &o in &offs {
            cases.push(Case::U { sec: s, nsec: 0, off: o });
            if let Some(o) = o {
                // the same local instant from the other side of the offset
                cases.push(Case::U { sec: s.wrapping_sub(o), nsec: 0, off: Some(o) });
            }
        }
    }
    cases.push(Case::U { sec: i64::MAX, nsec: 999_999_999, off: None });
    cases.push(Case::U { sec: i64::MAX, nsec: 1_000_000_000, off: None });
    cases.push(Case::U { sec: lo, nsec: -1, off: None });
    let dates: Vec<(i64, i64, i64, i64, i64, i64)> = vec![
        (-ay, 3, 1, 0, 0, 0),
        (-ay, 2, 29, 23, 59, 59),
        (-ay, 2, 28, 0, 0, 0),
        (-ay, 1, 1, 0, 0, 0),
        (-ay - 1, 12, 31, 0, 0, 0),
        (-ay - 257, 3, 1, 0, 0, 0),
        (-292_277_022_657, 1, 27, 8, 29, 52),
        (-292_277_022_657, 1, 27, 8, 29, 51),
        (292_277_026_596, 12, 4, 15, 30, 7),
        (292_277_026_596, 12, 4, 15, 30, 8),
        (292_277_026_596, 12, 31, 23, 59, 59),
        (292_277_026_853, 12, 26, 0, 0, 0),
        (1970, 1, 1, 0, 0, 0),
        (2000, 2, 29, 0, 0, 0),
        (1, 1, 1, 0, 0, 0),
        (0, 2, 29, 0, 0, 0),
        (-1, 12, 31, 23, 59, 59),
        (i64::MAX, 12, 31, 0, 0, 0),
        (i64::MIN, 1, 1, 0, 0, 0),
        (-ay + 400, 3, 1, 0, 0, 0),
        (-ay - 400, 3, 1, 0, 0, 0),
    ];
    for &(y, m, d, hh, mi, ss) in &dates {
        for &o in &offs {
            cases.push(Case::D { y, m, d, hh, mi, ss, ns: 0, off: o });
        }
    }
    let mut out = std::io::stdout().lock();
    writeln!(out, "# fastdate gotime-boundaries: {} cases (U sec nsec off | D y m d hh mi ss ns off)", cases.len()).ok();
    for c in cases {
        writeln!(out, "{}", c.input()).ok();
    }
    ExitCode::SUCCESS
}
