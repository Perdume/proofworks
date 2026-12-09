//! Every planted hiding place in the fixture set is found, in exactly that place,
//! and nothing else is reported (research/ooxmlscan/gen_fixtures.py plants them).
mod support;

use ooxmlscan::{Place, scan};
use std::collections::{BTreeMap, BTreeSet};
use support::{fixtures_dir, load_dir, manifest};

#[test]
fn planted_places_found_exactly() {
    let mut expected: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for (name, place, marker) in manifest() {
        let e = expected.entry(name).or_default();
        if place != "-" {
            e.push((place, marker));
        }
    }
    let mut failures = Vec::new();
    let (mut planted, mut found, mut files) = (0, 0, 0);
    for (name, want) in &expected {
        files += 1;
        let pkg = load_dir(&fixtures_dir().join(name));
        let r = scan(&pkg);
        let got: BTreeSet<&str> = r.findings.iter().map(|f| f.place.id()).collect();
        let want_places: BTreeSet<&str> = want.iter().map(|(p, _)| p.as_str()).collect();
        for p in got.difference(&want_places) {
            let f: Vec<&str> = r.findings.iter().filter(|f| f.place.id() == *p).map(|f| f.summary.as_str()).collect();
            failures.push(format!("{name}: unexpected {p}: {f:?}"));
        }
        for (place, marker) in want {
            planted += 1;
            let p = Place::from_id(place).unwrap_or_else(|| panic!("unknown place {place}"));
            let ok = if marker == "-" {
                r.findings.iter().any(|f| f.place == p)
            } else {
                r.texts.iter().any(|t| t.place == p && t.text.contains(marker.as_str()))
                    || r.findings.iter().any(|f| {
                        f.place == p
                            && (f.summary.contains(marker.as_str())
                                || f.examples.iter().any(|e| e.contains(marker.as_str())))
                    })
            };
            if ok {
                found += 1;
            } else {
                let texts: Vec<String> = r
                    .texts
                    .iter()
                    .filter(|t| t.text.contains(marker.as_str()))
                    .map(|t| format!("{}:{}", t.place.id(), t.text))
                    .collect();
                failures.push(format!(
                    "{name}: missed {place} {marker} (marker seen as {texts:?}; findings {:?})",
                    r.findings.iter().map(|f| f.place.id()).collect::<Vec<_>>()
                ));
            }
        }
    }
    println!(
        "fixtures: {files} files, {planted} planted places, {found} found ({:.1}%), {} unexpected or missed",
        100.0 * found as f64 / planted.max(1) as f64,
        failures.len()
    );
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn visible_cells_are_text_items_too() {
    let r = scan(&load_dir(&fixtures_dir().join("control-plain")));
    let vis: Vec<&str> = r.texts.iter().filter(|t| t.place == Place::VisibleCells).map(|t| t.text.as_str()).collect();
    assert!(vis.contains(&"체육대회"), "{vis:?}");
    assert!(r.findings.is_empty(), "{:?}", r.findings);
}
