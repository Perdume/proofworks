//! The desync analysis and the hazard scan on the whole corpus, and on plain
//! addresses.
#[path = "common/corpus.rs"]
mod corpus;

use emailguard::desync::{Verdict, analyze};
use emailguard::hazards::{HazardKind, scan};
use emailguard::models::{Model, Reading};

/// RFC 2142 role names, which email-validator lowercases.
const ROLES: [&str; 16] = [
    "abuse",
    "hostmaster",
    "info",
    "marketing",
    "noc",
    "postmaster",
    "sales",
    "security",
    "support",
    "usenet",
    "uucp",
    "webmaster",
    "www",
    "news",
    "ftp",
    "mailer-daemon",
];

/// Every string that two models read as different mailboxes, or whose parsed
/// address reads differently when parsed again, carries at least one hazard;
/// the only exception is email-validator lowercasing an RFC 2142 role name.
#[test]
fn every_split_has_a_hazard() {
    let inputs = corpus::standard();
    let mut counts = [0usize; 4];
    let mut unstable = 0usize;
    let mut role = 0usize;
    for s in &inputs {
        let a = analyze(s);
        let v = a.verdict();
        counts[v as usize] += 1;
        unstable += usize::from(!a.unstable().is_empty());
        if scan(s).is_empty() {
            assert!(a.unstable().is_empty(), "{s:?}: unstable {:?} without a hazard", a.unstable());
            assert_ne!(v, Verdict::DomainSplit, "{s:?}: domain split without a hazard");
            if v == Verdict::LocalSplit {
                let mb = a.mailboxes();
                assert_eq!(mb.len(), 2, "{s:?}");
                let odd =
                    mb.iter().find(|(_, ms)| ms == &[Model::EmailValidator]).expect("only email-validator differs");
                assert!(ROLES.contains(&odd.0.0), "{s:?}: {mb:?}");
                role += 1;
            }
        }
    }
    println!(
        "desync[corpus]: {} strings: {} rejected by all, {} agree, {} local splits, {} domain splits, {} unstable; every split has a hazard except {} RFC 2142 role names lowercased by email-validator",
        inputs.len(),
        counts[0],
        counts[1],
        counts[2],
        counts[3],
        unstable,
        role
    );
}

/// Addresses with a plain dot-atom local part and a host name are read the
/// same way by every model that accepts them, have no hazard, and every parser
/// returns them unchanged.
#[test]
fn plain_addresses_agree() {
    let mut r = corpus::Rng::new(0x9e37_79b9);
    const L: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_+-";
    const TLD: [&str; 6] = ["com", "org", "net", "io", "de", "co"];
    let mut accepted = [0usize; 12];
    let n = 40_000;
    for _ in 0..n {
        let mut local = String::new();
        for i in 0..1 + r.below(3) {
            if i > 0 {
                local.push('.');
            }
            for _ in 0..1 + r.below(8) {
                local.push(*r.pick(L) as char);
            }
        }
        if ROLES.contains(&local.to_ascii_lowercase().as_str()) {
            continue;
        }
        let mut domain = String::new();
        for _ in 0..1 + r.below(3) {
            let len = 1 + r.below(10);
            let mut label: Vec<u8> = (0..len).map(|_| *r.pick(b"abcdefghijklmnopqrstuvwxyz0123456789-")).collect();
            label[0] = b'a' + r.below(26) as u8;
            label[len - 1] = b'a' + r.below(26) as u8;
            domain.push_str(std::str::from_utf8(&label).unwrap());
            domain.push('.');
        }
        domain.push_str(r.pick(&TLD));
        let s = format!("{local}@{domain}");
        assert!(scan(&s).is_empty(), "{s:?}: {:?}", scan(&s));
        let a = analyze(&s);
        assert_eq!(a.verdict(), Verdict::Agree, "{s:?}");
        for v in &a.views {
            if let Reading::Accept(x) = &v.reading {
                accepted[Model::ALL.iter().position(|&m| m == v.model).unwrap()] += 1;
                assert_eq!(x, &s, "{s:?}: {:?} returned {x:?}", v.model);
                assert_eq!(
                    v.stable,
                    if v.model.kind() == emailguard::models::Kind::Parser { Some(true) } else { None }
                );
            }
        }
    }
    let ids: Vec<String> = Model::ALL.iter().zip(accepted).map(|(m, k)| format!("{} {k}", m.id())).collect();
    println!(
        "desync[plain]: {n} plain addresses read identically by every accepting model (accepted: {})",
        ids.join(", ")
    );
}

/// Published cases (CVE-2023-27043; PortSwigger, "Splitting the email atom").
#[test]
fn published_reproducers() {
    // CVE-2023-27043: Python before the fix read the first address
    let s = "alice@example.org)<bob@example.org>";
    assert_eq!(Model::PythonLegacy.read(s), Reading::Accept("alice@example.org".into()));
    assert_eq!(Model::Python.read(s), Reading::Reject);
    let s = "a@malicious.org@important.com";
    assert_eq!(Model::Python.read(s), Reading::Reject);
    // PortSwigger: a comment hides the domain from the legacy Python parser
    let s = "collab%psres.net(@example.com";
    assert_eq!(Model::PythonLegacy.read(s), Reading::Accept("collab%psres.net".into()));
    let h: Vec<HazardKind> = scan(s).iter().map(|h| h.kind).collect();
    assert!(h.contains(&HazardKind::PercentHack) && h.contains(&HazardKind::Comment), "{h:?}");
    // encoded words are flagged
    for s in ["=?x?q?collab=40psres.net=3e=00?=foo@example.com", "=?utf8?q?=61=62=63?=<collab@psres.net>"] {
        assert!(scan(s).iter().any(|h| h.kind == HazardKind::EncodedWord), "{s:?}");
    }
    // a quoted "@" is one mailbox to everyone that accepts it
    let a = analyze("\"user@good.com\"@evil.com");
    assert_eq!(a.verdict(), Verdict::Agree);
    assert_eq!(a.domains().len(), 1);
    assert_eq!(a.domains()[0].0, Some("evil.com"));
}
