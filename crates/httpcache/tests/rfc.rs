//! RFC 9111 (and RFC 5861, RFC 8246, RFC 9110) clause by clause: one or more
//! hand-written scenarios per rule, evaluated under the RFC reading.

use httpcache::{CacheKind, EPOCH, Outcome, Profile, Response, Scenario, Source, Verdict, evaluate, http_date};

use CacheKind::{Private, Shared};

fn sc(cache: CacheKind, status: u16, res: &[(&str, &str)]) -> Scenario {
    let mut s = Scenario::new(cache);
    s.request.url = Some("https://example.com/r".into());
    s.response = Response { status, headers: res.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() };
    s
}

fn ok(cache: CacheKind, res: &[(&str, &str)]) -> Scenario {
    sc(cache, 200, res)
}

fn at(mut s: Scenario, secs: i64) -> Scenario {
    s.next_after(secs);
    s
}

fn with_next(mut s: Scenario, secs: i64, headers: &[(&str, &str)]) -> Scenario {
    s.next_after(secs);
    s.next.as_mut().unwrap().headers = headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    s
}

fn ev(s: &Scenario) -> Verdict {
    evaluate(s, Profile::RFC9111)
}

fn outcome(s: &Scenario) -> Outcome {
    ev(s).reuse.expect("a later request and a storable response").outcome
}

fn date(off: i64) -> String {
    http_date(EPOCH + off)
}

struct Checks(usize);

impl Checks {
    fn check(&mut self, clause: &str, what: &str, ok: bool) {
        assert!(ok, "{clause}: {what}");
        self.0 += 1;
    }
}

#[test]
fn rfc_9111_clauses() {
    let mut c = Checks(0);
    let d0 = date(0);

    // §3 storing
    for k in [Shared, Private] {
        c.check("§5.2.2.5", "no-store is never stored", !ev(&ok(k, &[("Cache-Control", "no-store, max-age=60")])).storable);
    }
    c.check("§5.2.2.7", "private stays out of shared caches", !ev(&ok(Shared, &[("Cache-Control", "private, max-age=60")])).storable);
    c.check("§3", "private is a cacheable mark for a private cache", ev(&ok(Private, &[("Cache-Control", "private")])).storable);
    let mut auth = ok(Shared, &[("Cache-Control", "max-age=60")]);
    auth.request.headers.push(("Authorization".into(), "Bearer t".into()));
    c.check("§3.5", "Authorization keeps max-age responses out of shared caches", !ev(&auth).storable);
    for allow in ["public", "s-maxage=60", "must-revalidate"] {
        let mut a = auth.clone();
        a.response.headers[0].1 = format!("max-age=60, {allow}");
        c.check("§3.5", "public, s-maxage or must-revalidate lets a shared cache store an authorized response", ev(&a).storable);
    }
    auth.cache = Private;
    c.check("§3.5", "a private cache stores an authorized response", ev(&auth).storable);
    c.check("§3", "206 needs range support", !ev(&sc(Private, 206, &[("Cache-Control", "max-age=60")])).storable);
    c.check("§3", "304 is not stored", !ev(&sc(Private, 304, &[("Cache-Control", "max-age=60")])).storable);
    c.check("§3", "1xx is not final", !ev(&sc(Private, 103, &[("Cache-Control", "max-age=60")])).storable);
    c.check("§3", "explicit freshness makes any final status storable", ev(&sc(Shared, 500, &[("Cache-Control", "max-age=60")])).storable);
    c.check("§3", "500 without freshness is not storable", !ev(&sc(Shared, 500, &[])).storable);
    let h404 = ev(&sc(Shared, 404, &[("Date", &d0)]));
    c.check("§3, §4.2.2", "404 is heuristically cacheable: storable, lifetime 0 without Last-Modified", h404.storable && h404.lifetime == 0.0);
    c.check("§3", "302 without freshness is not storable", !ev(&sc(Shared, 302, &[("Location", "/x")])).storable);
    let mut post = ok(Shared, &[("Cache-Control", "max-age=60"), ("Content-Location", "https://example.com/r")]);
    post.request.method = "POST".into();
    c.check("RFC 9110 §9.3.3", "POST with freshness and its own Content-Location is storable", ev(&post).storable);
    post.response.headers.pop();
    c.check("RFC 9110 §9.3.3", "POST without Content-Location is not", !ev(&post).storable);
    let mut put = ok(Shared, &[("Cache-Control", "max-age=60")]);
    put.request.method = "PUT".into();
    c.check("§3", "PUT responses are not stored", !ev(&put).storable);
    c.check("§5.2.2.3", "must-understand with an understood status overrides no-store", ev(&ok(Shared, &[("Cache-Control", "must-understand, no-store, max-age=60")])).storable);
    c.check(
        "§5.2.2.3",
        "must-understand with a status the cache does not understand is not stored",
        !ev(&sc(Shared, 299, &[("Cache-Control", "must-understand, no-store, max-age=60")])).storable,
    );
    let mut rq = ok(Shared, &[("Cache-Control", "max-age=60")]);
    rq.request.headers.push(("Cache-Control".into(), "no-store".into()));
    c.check("§5.2.1.5", "request no-store", !ev(&rq).storable);

    // §4.2.1 freshness lifetime
    let both = [("Date", d0.as_str()), ("Cache-Control", "max-age=60, s-maxage=600")];
    let v = ev(&ok(Shared, &both));
    c.check("§4.2.1", "s-maxage wins in a shared cache", v.lifetime == 600.0 && v.source == Source::SMaxAge);
    let v = ev(&ok(Private, &both));
    c.check("§4.2.1", "a private cache ignores s-maxage", v.lifetime == 60.0 && v.source == Source::MaxAge);
    let e600 = date(600);
    let v = ev(&ok(Private, &[("Date", &d0), ("Cache-Control", "max-age=60"), ("Expires", &e600)]));
    c.check("§4.2.1", "max-age wins over Expires", v.lifetime == 60.0);
    let v = ev(&ok(Private, &[("Date", &d0), ("Expires", &e600)]));
    c.check("§4.2.1", "Expires minus Date", v.lifetime == 600.0 && v.source == Source::Expires);
    let v = ev(&ok(Private, &[("Cache-Control", "max-age=600, max-age=0")]));
    c.check("§4.2.1", "the first max-age is used", v.lifetime == 600.0);
    let v = ev(&ok(Private, &[("Cache-Control", "max-age=abc")]));
    c.check("§4.2.1", "an invalid max-age makes the response stale", v.storable && !v.fresh);
    let v = ev(&ok(Private, &[("Cache-Control", "max-age=99999999999")]));
    c.check("§1.2.2", "delta-seconds is capped at 2^31", v.lifetime == 2147483648.0);
    for bad in ["0", "tomorrow", ""] {
        let v = ev(&ok(Private, &[("Date", &d0), ("Expires", bad)]));
        c.check("§5.3", "an invalid Expires is in the past", v.storable && !v.fresh);
    }
    let rfc850 = "Thursday, 01-Jan-26 00:10:00 GMT";
    let v = ev(&ok(Private, &[("Date", &d0), ("Expires", rfc850)]));
    c.check("RFC 9110 §5.6.7", "the RFC 850 form is accepted", v.lifetime == 600.0);
    let v = ev(&ok(Private, &[("Date", &d0), ("Expires", "Thu Jan  1 00:10:00 2026")]));
    c.check("RFC 9110 §5.6.7", "the asctime form is accepted", v.lifetime == 600.0);
    let v = ev(&ok(Private, &[("Date", &d0), ("Expires", "Thu, 01 Jan 2026 00:10:00 +0000")]));
    c.check("RFC 9110 §5.6.7, §5.3", "+0000 is not GMT: invalid, so expired", !v.fresh);

    // §4.2.2 heuristic freshness
    let lm = date(-100_000);
    let v = ev(&ok(Private, &[("Date", &d0), ("Last-Modified", &lm)]));
    c.check("§4.2.2", "10% of Date minus Last-Modified", v.lifetime == 10_000.0 && v.source == Source::Heuristic);
    let v = ev(&sc(Private, 302, &[("Date", &d0), ("Last-Modified", &lm), ("Cache-Control", "public")]));
    c.check("§4.2.2", "public allows a heuristic for any status", v.storable && v.lifetime == 10_000.0);
    let v = ev(&sc(Shared, 302, &[("Date", &d0), ("Last-Modified", &lm), ("Expires", "0")]));
    c.check("§4.2.2", "no heuristic with an explicit (even invalid) expiration time", v.storable && v.lifetime == 0.0);

    // §4.2.3 age
    let mut s = ok(Private, &[("Date", &date(-30)), ("Age", "10"), ("Cache-Control", "max-age=600")]);
    s.request_time = EPOCH - 2;
    s.now = EPOCH + 100;
    let a = ev(&s).age;
    c.check("§4.2.3", "apparent_age = response_time - date_value", a.apparent_age == 30.0);
    c.check("§4.2.3", "corrected_age_value = age_value + response_delay", a.corrected_age_value == 12.0);
    c.check("§4.2.3", "corrected_initial_age = max(apparent, corrected)", a.corrected_initial_age == 30.0);
    c.check("§4.2.3", "current_age = corrected_initial_age + resident_time", a.resident_time == 100.0 && a.current_age == 130.0);
    let a = ev(&ok(Private, &[("Date", &date(3600)), ("Cache-Control", "max-age=60")])).age;
    c.check("§4.2.3", "a Date in the future does not make the age negative", a.apparent_age == 0.0 && a.current_age == 0.0);
    let a = ev(&ok(Private, &[("Age", "abc"), ("Cache-Control", "max-age=60")])).age;
    c.check("§5.1", "an invalid Age is ignored", a.age_value == 0.0);

    // §4.2.4 and §5.2.2 response directives on reuse
    let tag = ("ETag", "\"v\"");
    c.check("§4.2", "fresh: reused", outcome(&at(ok(Private, &[("Cache-Control", "max-age=60")]), 30)) == Outcome::Fresh);
    c.check("§4.2", "stale: revalidated", outcome(&at(ok(Private, &[("Cache-Control", "max-age=60"), tag]), 90)) == Outcome::Validate);
    c.check("§5.2.2.4", "no-cache: revalidated even while fresh", outcome(&at(ok(Private, &[("Cache-Control", "no-cache, max-age=60"), tag]), 1)) == Outcome::Validate);
    c.check("§5.2.2.2", "must-revalidate only matters once stale", outcome(&at(ok(Private, &[("Cache-Control", "max-age=60, must-revalidate")]), 30)) == Outcome::Fresh);
    let mr = with_next(ok(Private, &[("Cache-Control", "max-age=60, must-revalidate"), tag]), 90, &[("Cache-Control", "max-stale=600")]);
    c.check("§4.2.4", "must-revalidate forbids max-stale", outcome(&mr) == Outcome::Validate);
    let pr = with_next(ok(Shared, &[("Cache-Control", "max-age=60, proxy-revalidate"), tag]), 90, &[("Cache-Control", "max-stale=600")]);
    c.check("§5.2.2.8", "proxy-revalidate forbids stale in shared caches", outcome(&pr) == Outcome::Validate);
    let mut pv = pr.clone();
    pv.cache = Private;
    c.check("§5.2.2.8", "and not in private caches", outcome(&pv) == Outcome::Stale);
    let v = ev(&at(ok(Private, &[("Cache-Control", "no-cache=\"Set-Cookie\", max-age=60"), ("Set-Cookie", "a=1")]), 30));
    c.check("§5.2.2.4", "qualified no-cache: reused without the listed fields", v.reuse.unwrap().outcome == Outcome::Fresh && v.withheld == ["set-cookie"]);
    let v = ev(&ok(Shared, &[("Cache-Control", "private=\"X-User\", max-age=60"), ("X-User", "a")]));
    c.check("§5.2.2.7", "qualified private: a shared cache stores the rest", v.storable && v.withheld == ["x-user"]);
    let v = ev(&ok(Private, &[("Date", &d0), ("Cache-Control", "immutable"), ("Last-Modified", &lm)]));
    c.check("RFC 8246 §2", "immutable does not change the lifetime", v.lifetime == 10_000.0);

    // RFC 5861 stale-while-revalidate
    let swr = [("Cache-Control", "max-age=60, stale-while-revalidate=60"), tag];
    c.check("RFC 5861 §3", "within the window: served stale, revalidated in the background", outcome(&at(ok(Private, &swr), 90)) == Outcome::StaleWhileRevalidate);
    c.check("RFC 5861 §3", "past the window: revalidated first", outcome(&at(ok(Private, &swr), 121)) == Outcome::Validate);
    let v = ev(&at(ok(Private, &swr), 30));
    c.check("RFC 5861 §3", "the window counts towards how long the cache can answer", v.ttl_ms == 90_000.0);

    // §4.1 Vary
    let vary = ok(Private, &[("Cache-Control", "max-age=60"), ("Vary", "Accept-Encoding")]);
    let mut vs = vary.clone();
    vs.request.headers.push(("Accept-Encoding".into(), "gzip,br".into()));
    c.check("§4.1", "same value after white space normalisation", outcome(&with_next(vs.clone(), 1, &[("Accept-Encoding", "gzip, br")])) == Outcome::Fresh);
    c.check("§4.1", "another value is not selected", outcome(&with_next(vs.clone(), 1, &[("Accept-Encoding", "identity")])) == Outcome::Forward);
    c.check("§4.1", "a field absent in both matches", outcome(&at(vary, 1)) == Outcome::Fresh);
    c.check("§4.1", "Vary: * never matches", outcome(&at(ok(Private, &[("Cache-Control", "max-age=60"), ("Vary", "*")]), 1)) == Outcome::Forward);

    // §5.2.1 request directives (advisory, but this reading follows them)
    let fresh = ok(Private, &[("Cache-Control", "max-age=600"), tag]);
    c.check("§5.2.1.1", "request max-age below the age: revalidate", outcome(&with_next(fresh.clone(), 100, &[("Cache-Control", "max-age=50")])) == Outcome::Validate);
    c.check("§5.2.1.3", "request min-fresh above what is left: revalidate", outcome(&with_next(fresh.clone(), 100, &[("Cache-Control", "min-fresh=600")])) == Outcome::Validate);
    c.check("§5.2.1.4", "request no-cache: revalidate", outcome(&with_next(fresh.clone(), 1, &[("Cache-Control", "no-cache")])) == Outcome::Validate);
    c.check("§5.4", "request Pragma: no-cache without Cache-Control", outcome(&with_next(fresh.clone(), 1, &[("Pragma", "no-cache")])) == Outcome::Validate);
    c.check("§5.4", "Pragma is ignored when Cache-Control is present", outcome(&with_next(fresh.clone(), 1, &[("Pragma", "no-cache"), ("Cache-Control", "max-age=600")])) == Outcome::Fresh);
    let stale = ok(Private, &[("Cache-Control", "max-age=60"), tag]);
    c.check("§5.2.1.2", "max-stale=N accepts up to N seconds stale", outcome(&with_next(stale.clone(), 90, &[("Cache-Control", "max-stale=30")])) == Outcome::Stale);
    c.check("§5.2.1.2", "and no more", outcome(&with_next(stale.clone(), 91, &[("Cache-Control", "max-stale=30")])) == Outcome::Validate);
    c.check("§5.2.1.2", "max-stale without a value accepts any staleness", outcome(&with_next(stale.clone(), 99_999, &[("Cache-Control", "max-stale")])) == Outcome::Stale);
    c.check("§5.2.1.7", "only-if-cached and stale: 504", outcome(&with_next(stale.clone(), 90, &[("Cache-Control", "only-if-cached")])) == Outcome::GatewayTimeout);

    // §4 methods
    let mut head = at(ok(Private, &[("Cache-Control", "max-age=60")]), 1);
    head.next.as_mut().unwrap().method = "HEAD".into();
    c.check("RFC 9110 §9.3.2", "a stored GET answers HEAD", outcome(&head) == Outcome::Fresh);
    let mut del = at(ok(Private, &[("Cache-Control", "max-age=60")]), 1);
    del.next.as_mut().unwrap().method = "DELETE".into();
    c.check("§4, §4.4", "a method that is not safe is written through", outcome(&del) == Outcome::WriteThrough);

    // §4.3.1 validators
    let lm100 = date(-100);
    let r = ev(&at(ok(Private, &[("Cache-Control", "no-cache"), ("ETag", "W/\"w\""), ("Last-Modified", &lm100)]), 1)).reuse.unwrap();
    c.check("§4.3.1", "weak ETag and Last-Modified are both sent", r.if_none_match.as_deref() == Some("W/\"w\"") && r.if_modified_since.as_deref() == Some(lm100.as_str()));

    // §4.3.3, §4.3.4, §3.2 handling the validation response
    let mut s = at(ok(Private, &[("Date", &d0), ("Cache-Control", "max-age=60"), ("ETag", "\"v\"")]), 90);
    s.validation = Some(Response { status: 304, headers: vec![("ETag".into(), "\"v\"".into()), ("Cache-Control".into(), "max-age=600".into()), ("X-New".into(), "1".into())] });
    let r = *ev(&s).revalidated.unwrap();
    let u = r.verdict.unwrap();
    let up = r.updated.unwrap();
    c.check("§4.3.4", "a 304 with the stored ETag selects it", r.selected && !r.modified);
    c.check("§3.2", "the 304's fields replace and add to the stored ones", u.lifetime == 600.0 && up.response.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("x-new")));
    c.check("RFC 9110 §6.6.1", "freshened at receipt: fresh again", u.fresh && u.age.current_age == 0.0);
    s.validation.as_mut().unwrap().headers[0].1 = "\"other\"".into();
    let r = *ev(&s).revalidated.unwrap();
    c.check("§4.3.4", "a 304 with another strong ETag selects nothing", !r.selected);
    s.validation = Some(Response { status: 200, headers: vec![("Cache-Control".into(), "max-age=5".into())] });
    let r = *ev(&s).revalidated.unwrap();
    c.check("§4.3.3", "a full response replaces the stored one", r.modified && r.verdict.unwrap().lifetime == 5.0);

    println!("rfc: {} clause checks against RFC 9111, RFC 9110, RFC 5861 and RFC 8246", c.0);
}
