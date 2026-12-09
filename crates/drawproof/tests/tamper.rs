//! Tampering and fuzzing: every meaningful change to a record is refused by the check that
//! guards it, transport damage is repaired, and no input makes the parser panic.
mod common;
use common::*;
use drawproof::*;

fn failing(v: &Verdict) -> Vec<&'static str> {
    v.checks.iter().filter(|c| !c.ok).map(|c| c.id).collect()
}

/// The checks in `must` fail; besides them only `result` may (a one-entry roster has the same
/// result under any seed).
fn assert_fails(v: &Verdict, must: &[&str], case: usize) {
    let f = failing(v);
    assert!(must.iter().all(|m| f.contains(m)), "case {case}: {f:?}, expected {must:?}");
    assert!(f.iter().all(|c| must.contains(c) || *c == "result"), "case {case}: {f:?}, expected {must:?}");
}

fn replace_line(rec: &str, pred: impl Fn(&str) -> bool, f: impl Fn(&str) -> String) -> String {
    let mut done = false;
    let mut out = String::new();
    for l in rec.lines() {
        if !done && pred(l) {
            out.push_str(&f(l));
            done = true;
        } else {
            out.push_str(l);
        }
        out.push('\n');
    }
    assert!(done);
    out
}

fn bump_hex(c: char) -> char {
    if c == 'f' {
        '0'
    } else if c == '9' {
        'a'
    } else {
        char::from_u32(c as u32 + 1).unwrap()
    }
}

#[test]
fn targeted_tampering_is_caught() {
    let mut r = SplitMix(11);
    let mut n = 0;
    for i in 0..400 {
        let d = run_case(&draw_case(&mut r, i));
        let rec = d.record();
        assert!(verify(&rec).ok);
        let roster_at = rec.lines().position(|l| l == "== roster ==").unwrap() + 1;
        // One roster line changed (a name replaced): the roster no longer has the announced hash.
        let t = {
            let mut lines: Vec<String> = rec.lines().map(String::from).collect();
            lines[roster_at] = format!("{}x", lines[roster_at]);
            lines.join("\n") + "\n"
        };
        let f = failing(&verify(&t));
        assert!(
            f.contains(&"roster-hash") && f.iter().all(|c| ["roster-hash", "result"].contains(c)),
            "case {i}: {f:?}"
        );
        // One character of the seed.
        let t = replace_line(
            &rec,
            |l| l.starts_with("seed: "),
            |l| {
                let mut c: Vec<char> = l.chars().collect();
                let k = 6 + i % 64;
                c[k] = bump_hex(c[k]);
                c.into_iter().collect()
            },
        );
        assert_eq!(failing(&verify(&t)), ["seed"], "case {i}");
        // One character of the secret: the commitment fails (and so does the seed).
        let t = replace_line(
            &rec,
            |l| l.starts_with("secret: "),
            |l| {
                let mut c: Vec<char> = l.chars().collect();
                let k = c.len() - 1;
                c[k] = if c[k] == 'A' { 'B' } else { 'A' };
                c.into_iter().collect()
            },
        );
        assert_fails(&verify(&t), &["commitment", "seed"], i);
        // A different public value.
        if d.beacon_value.is_some() {
            let t = replace_line(&rec, |l| l.starts_with("beacon-value: "), |l| format!("{l}1"));
            assert!(failing(&verify(&t)).contains(&"seed"), "case {i}");
        }
        // The announcement edited after the fact (title).
        let t = replace_line(&rec, |l| l.starts_with("title: "), |l| format!("{l}!"));
        assert_fails(&verify(&t), &["announcement-hash", "seed"], i);
        // Two result lines swapped, when they differ.
        let res_at = rec.lines().position(|l| l == "== result ==").unwrap() + 1;
        let lines: Vec<&str> = rec.lines().collect();
        if let Some(k) = (res_at..lines.len().saturating_sub(1))
            .find(|&k| lines[k] != lines[k + 1] && lines[k].contains(". #") && lines[k + 1].contains(". #"))
        {
            let mut l2: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
            // Swap the names, keep the rank numbers: the order of winners changes.
            let a = l2[k].split_once(". ").unwrap().1.to_string();
            let b = l2[k + 1].split_once(". ").unwrap().1.to_string();
            if a != b {
                l2[k] = format!("{}. {}", l2[k].split_once(". ").unwrap().0, b);
                l2[k + 1] = format!("{}. {}", l2[k + 1].split_once(". ").unwrap().0, a);
                let t = l2.join("\n") + "\n";
                assert_eq!(failing(&verify(&t)), ["result"], "case {i}");
                n += 1;
            }
        }
        // Published fingerprint: right prefix passes, a wrong one fails, a short one is refused.
        let h = hex(&d.announcement.sha256());
        assert!(verify_published(&rec, &h[..16]).ok);
        assert!(verify_published(&rec, &h.to_uppercase()).ok);
        let mut wrong: Vec<char> = h.chars().collect();
        wrong[3] = bump_hex(wrong[3]);
        assert_eq!(failing(&verify_published(&rec, &wrong.iter().collect::<String>())), ["published"]);
        assert_eq!(failing(&verify_published(&rec, &h[..8])), ["published"]);
    }
    println!(
        "tamper: 400 records, each refused after a changed name, seed digit, secret, public value, title; {n} result swaps refused"
    );
}

#[test]
fn transport_damage_is_repaired() {
    let mut r = SplitMix(12);
    for i in 0..300 {
        let d = run_case(&draw_case(&mut r, i));
        let rec = d.record();
        let crlf = rec.replace('\n', "\r\n");
        let padded = format!("\u{FEFF}\n\n{}\n  \n", rec.replace('\n', "  \n"));
        // NFD Hangul, as macOS and some messengers produce.
        let nfd: String = rec
            .chars()
            .flat_map(|c| {
                let cp = c as u32;
                if (0xAC00..0xD7A4).contains(&cp) {
                    let s = cp - 0xAC00;
                    let mut v = vec![
                        char::from_u32(0x1100 + s / 588).unwrap(),
                        char::from_u32(0x1161 + (s % 588) / 28).unwrap(),
                    ];
                    if s % 28 != 0 {
                        v.push(char::from_u32(0x11A7 + s % 28).unwrap());
                    }
                    v
                } else {
                    vec![c]
                }
            })
            .collect();
        for (what, t) in [("crlf", &crlf), ("padded", &padded), ("nfd", &nfd)] {
            let v = verify(t);
            assert!(v.ok, "case {i} {what}: {:?}", v.checks);
            assert_eq!(v.draw.as_ref().unwrap().record(), rec, "case {i} {what}");
            if t != &rec {
                assert!(v.warnings.iter().any(|w| w.code == "repaired"), "case {i} {what}");
            }
        }
    }
    println!("tamper: CR LF, byte order mark, trailing spaces, blank lines and NFD Hangul repaired (300 records)");
}

#[test]
fn fuzz_no_panic_and_no_false_accept() {
    let mut r = SplitMix(13);
    let mut base = Vec::new();
    for i in 0..60 {
        base.push(run_case(&draw_case(&mut r, i)).record());
    }
    let mut accepted_noise = 0;
    let mut runs = 0;
    for round in 0..20_000u64 {
        let rec = &base[(round % base.len() as u64) as usize];
        let mut b = rec.as_bytes().to_vec();
        for _ in 0..1 + r.below(3) {
            let at = r.below(b.len() as u64 + 1) as usize;
            match r.below(4) {
                0 if at < b.len() => b[at] ^= 1 << r.below(8),
                1 if at < b.len() => {
                    b.remove(at);
                }
                2 => b.insert(at, [b' ', b'\n', b'\r', b'0', b'a', b':', 0xEA, 0x80][r.below(8) as usize]),
                _ if at < b.len() => b[at] = r.next() as u8,
                _ => {}
            }
        }
        let t = String::from_utf8_lossy(&b);
        let v = verify(&t);
        runs += 1;
        if v.ok {
            // Accepted only if the change was transport noise: the same draw comes out.
            assert_eq!(&v.draw.as_ref().unwrap().record(), rec, "round {round} accepted a real change:\n{t}");
            accepted_noise += 1;
        }
        let _ = Announcement::parse(&t);
        let _ = Roster::parse(&t);
    }
    // Pure garbage.
    for _ in 0..5_000 {
        let n = r.below(300) as usize;
        let b: Vec<u8> = (0..n).map(|_| r.next() as u8).collect();
        let t = String::from_utf8_lossy(&b);
        assert!(!verify(&t).ok);
        let _ = Announcement::parse(&t);
        let _ = Roster::parse(&t);
        let _ = canonical_beacon(BeaconFormat::Numbers, &t);
        let _ = canonical_beacon(BeaconFormat::Text, &t);
        let _ = commitment(&t);
        runs += 1;
    }
    println!(
        "fuzz: {runs} mutated or random records, no panic; {accepted_noise} accepted, all of them transport noise of the same draw"
    );
}

#[test]
fn input_errors() {
    let roster = Roster::parse("a\nb\nc\n").unwrap();
    let c = commitment("secret-1234567890").unwrap();
    let plan = |kind| Plan {
        title: "t".into(),
        notes: vec![],
        kind,
        beacon_format: BeaconFormat::None,
        beacon: String::new(),
    };
    for (kind, code) in [
        (Kind::Pick(0), "range"),
        (Kind::Pick(4), "range"),
        (Kind::Groups(1), "range"),
        (Kind::Groups(4), "range"),
        (Kind::Tiers(vec![]), "empty"),
        (Kind::Tiers(vec![Tier { size: 2, label: "1등".into() }, Tier { size: 2, label: "2등".into() }]), "range"),
        (Kind::Tiers(vec![Tier { size: 0, label: "1등".into() }]), "range"),
        (Kind::Tiers(vec![Tier { size: 1, label: "  ".into() }]), "empty"),
        (Kind::Assign, "slots"),
    ] {
        assert_eq!(Announcement::new(&plan(kind.clone()), &roster, None, c).unwrap_err().code(), code, "{kind:?}");
    }
    assert_eq!(Roster::parse(" \n\t\n").unwrap_err().code(), "empty");
    assert_eq!(Roster::parse("a\u{0}b").unwrap_err().code(), "control");
    assert_eq!(Roster::parse(&"가".repeat(400)).unwrap_err().code(), "too-long");
    assert_eq!(commitment("한글비밀").unwrap_err().code(), "secret-char");
    assert_eq!(commitment("a b").unwrap_err().code(), "secret-char");
    assert_eq!(commitment("").unwrap_err().code(), "empty");
    assert_eq!(canonical_beacon(BeaconFormat::Numbers, "없음").unwrap_err().code(), "beacon-no-numbers");
    let a = Announcement::new(&plan(Kind::Order), &roster, None, c).unwrap();
    assert_eq!(Draw::new(&a, &roster, None, "secret-1234567890x", None).unwrap_err().code(), "commitment-mismatch");
    assert_eq!(
        Draw::new(&a, &roster, None, "secret-1234567890", Some("1 2 3")).unwrap_err().code(),
        "unexpected-beacon-value"
    );
    let other = Roster::parse("a\nb\nd\n").unwrap();
    assert_eq!(Draw::new(&a, &other, None, "secret-1234567890", None).unwrap_err().code(), "list-mismatch");
    let mut p = plan(Kind::Order);
    p.beacon_format = BeaconFormat::Numbers;
    assert_eq!(Announcement::new(&p, &roster, None, c).unwrap_err().code(), "beacon-description");
    p.beacon = "로또".into();
    let a = Announcement::new(&p, &roster, None, c).unwrap();
    assert_eq!(Draw::new(&a, &roster, None, "secret-1234567890", None).unwrap_err().code(), "missing-beacon-value");
    // Round trip of the announcement text.
    assert_eq!(Announcement::parse(&a.text()).unwrap(), a);
    assert_eq!(
        Announcement::parse(&a.text().replace("roster-count: 3", "roster-count: 03")).unwrap_err().code(),
        "syntax"
    );
}
