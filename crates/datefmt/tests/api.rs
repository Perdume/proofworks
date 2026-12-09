//! translate and lint: fixed cases, and every verified translation of the
//! practical patterns rechecked at the corpus instants (independent of the
//! sample set translate verifies with).

use datefmt::{Dialect, Instant, Locale, Moment, Severity, Zone, check_translation, lint, lint_in, render, tokens, translate};

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");

fn tr(from: &str, to: &str, p: &str, locale: Locale) -> (String, bool, Vec<String>) {
    let t = translate(Dialect::parse(from).unwrap(), Dialect::parse(to).unwrap(), p, locale).unwrap();
    (t.pattern, t.verified, t.untranslatable.into_iter().map(|u| u.text).collect())
}

#[test]
fn translate_cases() {
    let en = Locale::En;
    let ok = |from: &str, to: &str, p: &str, want: &str, locale: Locale| {
        let (got, verified, bad) = tr(from, to, p, locale);
        assert_eq!((got.as_str(), verified, bad.len()), (want, true, 0), "{from} -> {to} {p:?} ({locale})");
    };
    ok("python", "java", "%Y-%m-%d %H:%M:%S", "yyyy-MM-dd HH:mm:ss", en);
    // glibc %z drops offset seconds like ZZZ; Python %z prints them like xxxx.
    ok("c", "java", "%Y-%m-%dT%H:%M:%S%z", "yyyy-MM-dd'T'HH:mm:ssZZZ", en);
    ok("python", "java", "%Y-%m-%dT%H:%M:%S%z", "yyyy-MM-dd'T'HH:mm:ssxxxx", en);
    ok("java", "python", "yyyy-MM-dd HH:mm:ss", "%Y-%m-%d %H:%M:%S", en);
    ok("java", "date-fns", "yyyy-MM-dd'T'HH:mm:ss.SSSXXX", "yyyy-MM-dd'T'HH:mm:ss.SSSXXX", en);
    ok("java", "c", "EEE, dd MMM yyyy HH:mm:ss", "%a, %d %b %Y %H:%M:%S", en);
    ok("java", "c", "MMMM d, yyyy h:mm a", "%B %-d, %Y %-I:%M %p", en);
    // ISO week dates: java.time locale weeks are ISO weeks only in en-GB.
    ok("java", "c", "YYYY-'W'ww-e", "%G-W%V-%u", Locale::EnGb);
    ok("python", "date-fns", "%G-W%V-%u", "RRRR-'W'II-i", en);
    ok("ruby", "python", "%Y%m%d", "%Y%m%d", en);
    ok("c", "java", "%c", "EEE MMM ppd HH:mm:ss yyyy", en);
    // Ruby prints microseconds as %6N (a width on %N is the digit count).
    ok("python", "ruby", "%H:%M:%S.%f", "%H:%M:%S.%6N", en);
    ok("ruby", "java", "%H:%M:%S.%6N", "HH:mm:ss.SSSSSS", en);

    // moment, Day.js, Go, PHP date(), PostgreSQL, MySQL, .NET.
    ok("java", "moment", "yyyy-MM-dd'T'HH:mm:ss.SSSxxx", "YYYY-MM-DD[T]HH:mm:ss.SSSZ", en);
    ok("java", "dayjs", "EEEE, d MMMM yyyy h:mm a", "dddd, D MMMM YYYY h:mm A", en);
    ok("java", "go", "yyyy-MM-dd'T'HH:mm:ss.SSSXXX", "2006-01-02T15:04:05.000Z07:00", en);
    ok("java", "php-date", "EEE, dd MMM yyyy HH:mm:ss Z", "D, d M Y H:i:s O", en);
    ok("java", "postgres", "yyyy-MM-dd HH:mm:ss xxx", "YYYY-MM-DD HH24:MI:SS TZH:TZM", en);
    ok("java", "mysql", "MMMM d, yyyy h:mm a", "%M %e, %Y %l:%i %p", en);
    ok("java", "dotnet", "yyyy-MM-dd'T'HH:mm:ss.SSSSSSSxxx", "yyyy-MM-dd'T'HH:mm:ss.fffffffzzz", en);
    ok("dotnet", "java", "d", "M/d/yyyy", en);
    ok("dotnet", "java", "d", "dd/MM/yyyy", Locale::EnGb);
    ok("java", "dotnet", "d", "%d", en);
    ok("go", "python", "Mon Jan _2 15:04:05 MST 2006", "%a %b %e %H:%M:%S %Z %Y", en);
    ok("go", "dotnet", "2006-01-02T15:04:05.9999999-07:00", "yyyy-MM-dd'T'HH:mm:ss.FFFFFFFzzz", en);
    // Ordinals: PHP jS, PostgreSQL FMDDth, MySQL %D and moment Do.
    ok("php-date", "moment", "jS F Y", "Do MMMM YYYY", en);
    ok("moment", "php-date", "Do MMMM YYYY", "jS F Y", en);
    ok("mysql", "postgres", "%D %M %Y", "FMDDth FMMonth YYYY", en);
    ok("postgres", "dayjs", "FMDD FMMonth YYYY", "D MMMM YYYY", en);
    // Adjacent fields kept apart with an empty quote where the dialect has one.
    ok("java", "moment", "dD", "D[]DDD", en);
    ok("python", "dotnet", "%d%-d", "dd''d", en);

    // No equivalent: copied as a quoted literal and reported.
    let (p, verified, bad) = tr("python", "java", "%G-W%V-%u", en);
    assert_eq!((p.as_str(), verified), ("'%G'-'W%V'-'%u'", false));
    assert_eq!(bad, ["%G", "%V", "%u"]);
    let (p, verified, bad) = tr("python", "java", "%s", en);
    assert_eq!((p.as_str(), verified, bad.len()), ("'%s'", false, 1));
    // Java YYYY in en (US weeks) is not ISO %G.
    let (_, verified, bad) = tr("java", "c", "YYYY", en);
    assert!(!verified && bad == ["YYYY"]);
    // date-fns rejects YYYY outright.
    assert!(translate(Dialect::DateFns, Dialect::Java, "YYYY", en).is_err());
    // A wrong hand translation is caught by check_translation.
    assert!(check_translation(Dialect::Java, "YYYY-MM-dd", Dialect::Python, "%Y-%m-%d", en).is_some());
    assert!(check_translation(Dialect::Java, "yyyy-MM-dd", Dialect::Python, "%Y-%m-%d", en).is_none());
}

fn rules(d: Dialect, p: &str) -> Vec<(&'static str, Severity)> {
    lint(d, p).into_iter().map(|f| (f.rule, f.severity)).collect()
}

fn has(d: Dialect, p: &str, rule: &str, sev: Severity) {
    let r = rules(d, p);
    assert!(r.contains(&(rule_static(rule), sev)), "{d} {p:?}: want {rule} {sev:?}, got {r:?}");
}

fn rule_static(r: &str) -> &'static str {
    // Rules are 'static in the API; leak once per distinct test literal.
    Box::leak(r.to_string().into_boxed_str())
}

fn clean(d: Dialect, p: &str, at_least: Severity) {
    let bad: Vec<_> = lint(d, p).into_iter().filter(|f| f.severity >= at_least).collect();
    assert!(bad.is_empty(), "{d} {p:?}: unexpected {bad:?}");
}

#[test]
fn lint_cases() {
    use Dialect::*;
    use Severity::*;
    has(Java, "YYYY-MM-dd", "week-year", High);
    has(Icu, "YYYY-MM-dd", "week-year", High);
    has(JavaSdf, "YYYY-MM-dd", "week-year", High);
    has(Java, "YYYY-'W'ww", "week-year", Low);
    has(Java, "yyyy-MM-DD", "day-of-year", High);
    has(Java, "yyyy-mm-dd", "minute-as-month", High);
    has(Java, "HH:MM", "month-as-minute", High);
    has(Java, "yyyy-MM-dd hh:mm", "hour12-without-marker", Medium);
    has(Java, "kk:mm", "hour-1-24", Medium);
    has(Java, "yyyy-MM-dd'T'HH:mm:ss'Z'", "literal-z", High);
    has(JavaSdf, "HH:mm:ss.SSSSSS", "sdf-millis", High);
    has(JavaSdf, "u", "sdf-u-weekday", High);
    has(Icu, "HH:mm:ss.SSSSSS", "fraction-zeros", Medium);
    has(DateFns, "YYYY-MM-dd", "rejected", High);
    has(DateFns, "yyyy-MM-DD", "rejected", High);
    has(Java, "yy", "two-digit-year", Low);
    has(Java, "EEE MMM", "locale-dependent", Low);
    has(Icu, "OO", "quirk", High);
    has(Java, "''''", "quote-escaping", Low);
    has(Icu, "''''", "quote-escaping", Low);
    has(Python, "%s", "epoch-wall-clock", High);
    has(Php, "%s", "epoch-wall-clock", High);
    has(Glibc, "%G-%m-%d", "iso-week-year", High);
    has(Python, "%Y-W%V", "iso-week-with-calendar-year", High);
    has(Glibc, "%G-W%V %U", "week-systems-mixed", Medium);
    has(Glibc, "%Y-%M-%d", "minute-as-month", High);
    has(Glibc, "%H:%m", "month-as-minute", High);
    has(Glibc, "%I:%M", "hour12-without-marker", Medium);
    has(Python, "%-d", "gnu-extension", Low);
    has(Python, "%q", "unknown-conversion", High);

    // moment and Day.js
    has(Moment, "yyyy-MM-dd", "weekday-as-day", High);
    has(Moment, "gggg-MM-DD", "week-year", High);
    has(Moment, "YYYY-MM-DD HH:mm z", "quirk", High);
    has(Moment, "D MMMM YYYY at h:mm A", "letters-in-word", High);
    has(Moment, "HH:mm:ss.SSSSSS", "fraction-zeros", Medium);
    has(Dayjs, "Do MMMM YYYY", "not-a-token", High);
    has(Dayjs, "yyyy-MM-DD", "not-a-token", High);
    // Go
    has(Go, "YYYY-MM-DD", "no-reference", High);
    has(Go, "2006-MM-DD", "not-a-reference", High);
    has(Go, "2006-01-02T15:04:05Z", "literal-z", High);
    has(Go, "2006-01-02 at 10:30", "stray-digit", High);
    has(Go, "2006-01-02 03:04", "hour12-without-marker", Medium);
    // PHP date()
    has(PhpDate, "Y-m-dTH:i:s", "unescaped-t", High);
    has(PhpDate, "jS F Y at g:ia", "letters-in-word", High);
    has(PhpDate, "H:m", "month-as-minute", High);
    has(PhpDate, "o-m-d", "week-year", High);
    has(PhpDate, "Y-\\WW", "week-with-calendar-year", High);
    // PostgreSQL
    has(Postgres, "YYYY-MM-DD HH:MI:SS", "hour12-without-marker", High);
    has(Postgres, "HH24:MM:SS", "month-as-minute", High);
    has(Postgres, "YYYY-MM-DDTHH24:MI:SS", "th-suffix", High);
    has(Postgres, "Day, DD Month YYYY", "padded-name", Medium);
    has(Postgres, "Date: YYYY-MM-DD", "letters-in-word", High);
    has(Postgres, "HH24:MI:SS.SSSS", "seconds-of-day", Medium);
    // MySQL
    has(Mysql, "%Y-%m-%d %H:%M:%S", "month-name-as-minute", High);
    has(Mysql, "%Y-%m-%d %T%z", "unknown-conversion", High);
    has(Mysql, "YYYY-MM-DD", "no-specifier", High);
    has(Mysql, "%s", "seconds-not-epoch", Medium);
    // .NET
    has(Dotnet, "YYYY-MM-DD", "not-a-specifier", High);
    has(Dotnet, "yyyy-MM-ddTHH:mm:ssZ", "literal-z", High);
    has(Dotnet, "dd/MM/yyyy hh:mm", "hour12-without-marker", Medium);
    has(Dotnet, "dd/MM/yyyy", "culture-separator", Low);
    has(Dotnet, "d", "locale-dependent", Low);
    has(Dotnet, "U", "rejected", High);

    clean(Moment, "YYYY-MM-DDTHH:mm:ss.SSSZ", Low);
    clean(Dayjs, "YYYY-MM-DDTHH:mm:ssZ", Low);
    clean(Go, "2006-01-02T15:04:05.000Z07:00", Low);
    clean(PhpDate, "Y-m-d\\TH:i:sP", Low);
    clean(Postgres, "YYYY-MM-DD\"T\"HH24:MI:SS.MSOF", Low);
    clean(Mysql, "%Y-%m-%d %H:%i:%s.%f", Low);
    clean(Dotnet, "yyyy-MM-dd'T'HH:mm:ss.fffK", Low);
    clean(Dotnet, "o", Low);

    clean(Java, "yyyy-MM-dd'T'HH:mm:ss.SSSXXX", Low);
    clean(Java, "uuuu-MM-dd HH:mm:ss", Low);
    clean(Icu, "yyyy-MM-dd HH:mm:ss.SSS", Low);
    clean(DateFns, "yyyy-MM-dd'T'HH:mm:ss.SSSxxx", Low);
    clean(JavaSdf, "yyyy-MM-dd HH:mm:ss.SSS", Low);
    clean(Glibc, "%Y-%m-%dT%H:%M:%S%z", Low);
    clean(Python, "%G-W%V-%u", Low);
    clean(Java, "h:mm a", Medium);
    clean(Glibc, "%I:%M %p", Medium);
    clean(Ruby, "%s %-d", Low);
    // Ruby's %3N / %6N is the fraction at that many digits, not a quirk.
    clean(Ruby, "%Y-%m-%dT%H:%M:%S.%6N%:z", Low);
    clean(Ruby, "%H:%M:%S.%3N", Low);

    // Findings are sorted by position and carry the token's byte range.
    let f = lint(Java, "yyyy-mm-DD");
    assert_eq!(f.iter().map(|f| (f.start, f.end)).collect::<Vec<_>>(), [(5, 7), (8, 10)]);
    // The week-year example follows the locale.
    let gb = lint_in(Java, "YYYY-MM-dd", Locale::EnGb);
    assert!(gb[0].message.contains("prints 2026"), "{gb:?}");
}

#[test]
fn tokens_cases() {
    let t = tokens(Dialect::Java, "yyyy-MM-dd'T'HH").unwrap();
    let texts: Vec<&str> = t.iter().map(|t| t.text.as_str()).collect();
    assert_eq!(texts, ["yyyy", "-", "MM", "-", "dd", "'T'", "HH"]);
    assert!(tokens(Dialect::Java, "yyyy-MM-dd'T").is_err());
    assert!(tokens(Dialect::Java, "q{").is_err());
    assert!(tokens(Dialect::Glibc, "%Y %q").is_ok());
    // Ruby raises on a cut-off `%` or flag, and prints a cut-off modifier.
    assert!(tokens(Dialect::Ruby, "100%").is_err());
    assert!(tokens(Dialect::Ruby, "%-").is_err());
    for p in ["%E", "%3O", "%::"] {
        let t = tokens(Dialect::Ruby, p).unwrap();
        assert!(matches!(&t[0].kind, datefmt::TokenKind::Quirk { text, .. } if text == p), "{p}: {t:?}");
    }
    // A modifier before '%': glibc prints only that '%', Ruby copies the
    // modifier through and starts the next conversion at the '%'.
    let t = tokens(Dialect::Glibc, "%^O%_v").unwrap();
    assert_eq!(t.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["%^O%", "_v"]);
    assert!(matches!(&t[0].kind, datefmt::TokenKind::Quirk { text, .. } if text == "%"));
    let t = tokens(Dialect::Ruby, "%^O%_v").unwrap();
    assert_eq!(t.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["%^O", "%_v"]);
    // Ruby: `%:` before '%' ends there, so `%:%1` ends in a cut-off `%1`.
    assert!(tokens(Dialect::Ruby, "%:%1").is_err() && tokens(Dialect::Ruby, "%:%").is_err());
    assert!(tokens(Dialect::Glibc, "%:%1").is_ok());
    let at = Instant::new(599788800, 0); // 1989-01-03T00:00:00Z
    assert_eq!(render(Dialect::Glibc, "%_t%^O%_v", at, &Zone::utc(), Locale::En).unwrap(), "\t%_v");
    assert_eq!(render(Dialect::Ruby, "%_t%^O%_v", at, &Zone::utc(), Locale::En).unwrap(), "\t%^O 3-JAN-1989");
    // Ruby %6N is a field, and renders the same as the token says.
    let t = tokens(Dialect::Ruby, "%6N|%3N|%12N").unwrap();
    assert!(t.iter().filter(|t| t.text != "|").all(|t| matches!(t.kind, datefmt::TokenKind::Field(datefmt::Spec::Fraction { .. }))), "{t:?}");
}

fn contexts(file: &str) -> Vec<(Instant, Zone)> {
    let text = std::fs::read_to_string(format!("{DATA}/{file}")).unwrap();
    text.lines()
        .filter(|l| !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (Instant::new(f[1].parse().unwrap(), f[2].parse().unwrap()), Zone::builtin(f[3]).unwrap())
        })
        .collect()
}

/// Every practical pattern (the sweep set) to every other dialect of both
/// families in every locale: a translation reported verified must print the
/// same text as its source at all 1,580 corpus instants.
#[test]
fn translations_hold_at_corpus_instants() {
    let mut at = contexts("contexts.tsv");
    at.extend(contexts("sweep-contexts.tsv"));
    let mut patterns: Vec<(Dialect, String)> = Vec::new();
    for (file, ds) in [
        ("patterns-sweep-ldml.txt", &[Dialect::Java, Dialect::JavaSdf, Dialect::Icu, Dialect::DateFns][..]),
        ("patterns-sweep-strftime.txt", &[Dialect::Glibc, Dialect::Python, Dialect::Ruby, Dialect::Php][..]),
        ("patterns-sweep-moment.txt", &[Dialect::Moment, Dialect::Dayjs][..]),
        ("patterns-sweep-go.txt", &[Dialect::Go][..]),
        ("patterns-sweep-php-date.txt", &[Dialect::PhpDate][..]),
        ("patterns-sweep-postgres.txt", &[Dialect::Postgres][..]),
        ("patterns-sweep-mysql.txt", &[Dialect::Mysql][..]),
        ("patterns-sweep-dotnet.txt", &[Dialect::Dotnet][..]),
    ] {
        let text = std::fs::read_to_string(format!("{DATA}/{file}")).unwrap();
        for p in text.lines().filter(|l| !l.is_empty()) {
            for d in ds {
                patterns.push((*d, p.to_string()));
            }
        }
    }
    let (mut pairs, mut verified, mut partial) = (0, 0, 0);
    for (from, p) in &patterns {
        for to in Dialect::ALL.into_iter().filter(|d| d != from) {
            for locale in Locale::ALL {
                let Ok(t) = translate(*from, to, p, locale) else { continue };
                pairs += 1;
                if !t.untranslatable.is_empty() {
                    partial += 1;
                    assert!(!t.verified);
                    continue;
                }
                if !t.verified {
                    continue;
                }
                verified += 1;
                for (i, z) in &at {
                    // .NET keeps whole minutes of local mean time; translate
                    // compares the patterns on .NET's wall clock there.
                    if (*from == Dialect::Dotnet || to == Dialect::Dotnet) && Moment::new(*i, z).offset % 60 != 0 {
                        continue;
                    }
                    let a = render(*from, p, *i, z, locale);
                    let b = render(to, &t.pattern, *i, z, locale);
                    assert_eq!(a, b, "{from} {p:?} -> {to} {:?} ({locale}) at {} in {}", t.pattern, i.to_rfc3339(), z.id());
                }
            }
        }
    }
    println!("translate: {pairs} pairs, {verified} verified and rechecked at {} instants, {partial} with untranslatable tokens", at.len());
    assert!(verified > 200, "only {verified} verified translations");
}
