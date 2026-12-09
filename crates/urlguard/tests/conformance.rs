//! WHATWG conformance: the WPT URL suite and the UTS #46 suite, 100%.
mod common;
use common::{esc, rows, unesc};
use urlguard::Url;

#[test]
fn wpt_urltestdata() {
    let mut fails = Vec::new();
    let rows = rows("wpt-urltestdata.tsv");
    for r in &rows {
        let input = unesc(&r[0]).unwrap();
        let base = unesc(&r[1]);
        let got = match &base {
            Some(b) => Url::parse_with_base(&input, b),
            None => Url::parse(&input),
        };
        match (r[2].as_str(), got) {
            ("FAIL", Ok(u)) => fails.push(format!("{:?} base {:?}: expected failure, got {}", esc(&input), base, u.href())),
            ("FAIL", Err(_)) => {}
            (_, Err(e)) => fails.push(format!("{:?} base {:?}: expected {}, got error {e}", esc(&input), base, r[3])),
            (_, Ok(u)) => {
                let got = [
                    Some(u.href()),
                    Some(u.protocol()),
                    Some(u.username().to_owned()),
                    Some(u.password().to_owned()),
                    Some(u.host_str()),
                    Some(u.hostname()),
                    Some(u.port_str()),
                    Some(u.pathname()),
                    Some(u.search()),
                    Some(u.hash()),
                    Some(u.origin()),
                ];
                let names = ["href", "protocol", "username", "password", "host", "hostname", "port", "pathname", "search", "hash", "origin"];
                for (i, g) in got.iter().enumerate() {
                    let want = unesc(&r[3 + i]);
                    if want.is_none() {
                        continue; // field absent in WPT (origin for some)
                    }
                    if *g != want {
                        fails.push(format!("{:?} base {:?}: {} = {:?}, want {:?}", esc(&input), base, names[i], g.as_deref().map(esc), want.as_deref().map(esc)));
                    }
                }
            }
        }
    }
    for f in fails.iter().take(40) {
        println!("  {f}");
    }
    println!("wpt urltestdata: {}/{} entries match", rows.len() - count_inputs(&fails), rows.len());
    assert!(fails.is_empty(), "{} mismatches", fails.len());
}

fn count_inputs(fails: &[String]) -> usize {
    let mut v: Vec<&str> = fails.iter().map(|f| f.split(':').next().unwrap()).collect();
    v.dedup();
    v.len()
}

#[test]
fn wpt_idna() {
    let rows = rows("wpt-idna.tsv");
    let mut fails = Vec::new();
    for r in &rows {
        let input = unesc(&r[0]).unwrap();
        let want = unesc(&r[1]);
        let got = Url::parse(&format!("https://{input}/x")).ok();
        let ok = match (&want, &got) {
            (None, None) => true,
            (Some(w), Some(u)) => u.host_str() == *w && u.hostname() == *w && u.pathname() == "/x" && u.href() == format!("https://{w}/x"),
            _ => false,
        };
        if !ok {
            fails.push(format!("{:?}: want {:?}, got {:?}", esc(&input), want, got.map(|u| u.href())));
        }
    }
    for f in fails.iter().take(40) {
        println!("  {f}");
    }
    println!("wpt idna (IdnaTestV2.json + toascii.json via URL): {}/{} match", rows.len() - fails.len(), rows.len());
    assert!(fails.is_empty(), "{} mismatches", fails.len());
}

#[test]
fn uts46_conformance() {
    let rows = rows("uts46-conformance.tsv");
    let mut fails = Vec::new();
    for r in &rows {
        let input = unesc(&r[0]).unwrap();
        let want = unesc(&r[1]);
        let got = urlguard::idna::to_ascii(&input).ok();
        if got != want {
            fails.push(format!("{:?}: want {:?}, got {:?}", esc(&input), want, got));
        }
    }
    for f in fails.iter().take(40) {
        println!("  {f}");
    }
    println!("uts46 conformance (IdnaTestV2.txt, toAsciiN): {}/{} match", rows.len() - fails.len(), rows.len());
    assert!(fails.is_empty(), "{} mismatches", fails.len());
}
