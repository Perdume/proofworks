//! The fixes corsguard prints are checked against its own (Chromium-checked)
//! model on every corpus case:
//!
//! - requirements: a server that answers exactly what `requirements()` asks
//!   for makes the request readable;
//! - repair: applying the fixes of a blocked verdict to the failing response,
//!   again and again, ends in a readable response (or in one of the few
//!   failures no response header can fix, which are counted).
//!
//! `CORSGUARD_REQUIRED_OUT` / `CORSGUARD_REPAIRED_OUT` name files to write the
//! readable end states to, as corpus lines: `make verify-full` runs them
//! through Chromium to show the fixes work in the browser, not only here.

mod common;

use std::collections::BTreeMap;
use std::io::Write;

use corsguard::{Exchange, Fix, Hop, Outcome, Permission, Session, evaluate, requirements};

fn set(ex: &mut Exchange, f: &Fix) {
    if f.header == "(status)" {
        ex.status = f.value.parse().unwrap();
        return;
    }
    if f.header == "Vary" {
        return;
    }
    ex.headers.retain(|(n, _)| !n.eq_ignore_ascii_case(&f.header));
    // An empty value means "remove the header".
    if !f.value.is_empty() {
        ex.headers.push((f.header.clone(), f.value.clone()));
    }
}

fn out(var: &str) -> Option<std::fs::File> {
    std::env::var(var).ok().map(|p| std::fs::File::create(&p).unwrap_or_else(|e| panic!("{p}: {e}")))
}

fn apply(s: &mut corsguard::Scenario, fixes: &[Fix]) {
    for f in fixes {
        if f.on == "page" {
            // "(secure context)" cannot be applied to the scenario's page.
            if f.header == "(permission)" {
                s.local_network = Permission::Granted;
            }
            continue;
        }
        while s.hops.len() <= f.hop {
            s.hops.push(Hop { preflight: None, response: None });
        }
        let hop = &mut s.hops[f.hop];
        let slot = if f.on == "preflight" { &mut hop.preflight } else { &mut hop.response };
        // As gen.py's ex(): the oracle's servers frame bodies by Content-Length.
        let ex = slot.get_or_insert_with(|| {
            if f.on == "preflight" { Exchange::new(204, &[("Content-Length", "0")]) } else { Exchange::new(200, &[("Content-Length", "2")]) }
        });
        set(ex, f);
    }
}

#[test]
fn requirements_make_the_request_readable() {
    let (_, cases) = common::load();
    let (mut checked, mut same_origin, mut invalid, mut insecure) = (0, 0, 0, 0);
    let mut file = out("CORSGUARD_REQUIRED_OUT");
    let mut bad = Vec::new();
    for c in &cases {
        let (mut s, _) = common::case_scenario(c);
        s.hops.clear();
        let (fixes, v) = match requirements(&s) {
            Ok(x) => x,
            Err(_) => {
                invalid += 1;
                continue;
            }
        };
        if !v.cross_origin {
            same_origin += 1;
            continue;
        }
        let mut server = s.clone();
        server.hops = vec![Hop { preflight: None, response: Some(Exchange::new(200, &[("Content-Length", "2")])) }];
        apply(&mut server, &fixes);
        let got = Session::default().fetch(&server);
        if let (Some(f), Outcome::Readable { .. }) = (&mut file, &got.outcome) {
            writeln!(f, "{}", common::case_with(c, &server).dump()).unwrap();
        }
        if let Outcome::Blocked(b) = &got.outcome {
            if b.error == corsguard::CorsError::InsecureLocalNetwork {
                insecure += 1;
                continue;
            }
        }
        checked += 1;
        if !matches!(got.outcome, Outcome::Readable { .. }) {
            bad.push(format!("{}: {:?}", c.id, got.outcome));
        }
    }
    println!("requirements: {checked} cross-origin requests readable with exactly the required headers ({same_origin} same-origin, {invalid} invalid, {insecure} from an insecure public page to a more private address space, which no header fixes)");
    assert!(bad.is_empty(), "{} cases not readable:\n{}", bad.len(), bad[..bad.len().min(10)].join("\n"));
}

#[test]
fn fixes_repair_blocked_responses() {
    let (_, cases) = common::load();
    let mut blocked = 0;
    let mut repaired = 0;
    let mut unfixable: BTreeMap<String, usize> = BTreeMap::new();
    let mut bad = Vec::new();
    let mut file = out("CORSGUARD_REPAIRED_OUT");
    for c in &cases {
        let (mut s, _) = common::case_scenario(c);
        let mut v = evaluate(&s);
        if !matches!(v.outcome, Outcome::Blocked(_)) {
            continue;
        }
        blocked += 1;
        let mut rounds = 0;
        loop {
            let Outcome::Blocked(b) = &v.outcome else { break };
            if b.fixes.is_empty() || b.fixes.iter().all(|f| f.header == "(secure context)") {
                *unfixable.entry(b.error.name().to_string()).or_default() += 1;
                break;
            }
            rounds += 1;
            if rounds > 8 {
                bad.push(format!("{}: still blocked after 8 rounds: {:?}", c.id, b.error));
                break;
            }
            let fixes = b.fixes.clone();
            if std::env::var("FIXDEBUG").as_deref() == Ok(c.id.as_str()) {
                eprintln!("round {rounds}: hop {} {} {:?} {:?}\n  fixes {:?}", b.hop, b.stage, b.error, b.message, fixes);
            }
            apply(&mut s, &fixes);
            let next = evaluate(&s);
            if let (Outcome::Blocked(nb), Outcome::Blocked(ob)) = (&next.outcome, &v.outcome) {
                if (nb.hop, nb.stage, nb.error) == (ob.hop, ob.stage, ob.error) {
                    bad.push(format!("{}: the fix did not move the failure: {:?} {:?}", c.id, ob.error, fixes));
                    break;
                }
            }
            v = next;
        }
        match &v.outcome {
            Outcome::Readable { .. } => {
                repaired += 1;
                if let Some(f) = &mut file {
                    writeln!(f, "{}", common::case_with(c, &s).dump()).unwrap();
                }
            }
            Outcome::Blocked(_) => {}
            // A fixed redirect can lead on to a hop the case never answered,
            // or past the redirect limit: the CORS failure itself is gone.
            Outcome::Incomplete { .. } | Outcome::NetworkError(_) => repaired += 1,
            o => bad.push(format!("{}: {o:?}", c.id)),
        }
    }
    let rest: Vec<String> = unfixable.iter().map(|(k, n)| format!("{k} {n}")).collect();
    println!("repair: {repaired} of {blocked} blocked cases repaired by applying the printed fixes; no header fix: {}", rest.join(", "));
    assert!(bad.is_empty(), "{} cases:\n{}", bad.len(), bad[..bad.len().min(12)].join("\n"));
}
