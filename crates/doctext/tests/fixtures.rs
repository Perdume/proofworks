//! Every fixture in tests/data read in the readings its JSON files pin, against
//! what a reader of the file sees (written by research/doctext: hand.py by hand,
//! oracle.py from the LibreOffice-converted source model, hwpx_oracle.py from
//! the python-hwpx source model).

mod common;

use common::{Json, data_dir, fixtures, load_dir, parse};
use doctext::{Kind, Options, Parts, Revisions, detect, extract_with, json::to_json};

#[test]
fn fixtures_match_the_source() {
    let mut n = 0;
    let mut per_kind = std::collections::BTreeMap::new();
    for dir in fixtures() {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let files = load_dir(&dir);
        let parts: Parts = files.iter().map(|(k, v)| (k.as_str(), v.as_slice())).collect();
        let kind = detect(&parts).unwrap_or_else(|| panic!("{name}: kind not detected"));
        let ext = name.rsplit('.').next().unwrap();
        assert_eq!(Some(kind), Kind::from_name(ext), "{name}: detected {kind:?}");
        for (view, rev) in [("accept", Revisions::Accept), ("reject", Revisions::Reject), ("show", Revisions::Show)] {
            let path = data_dir().join(format!("{name}.{view}.json"));
            let Ok(want) = std::fs::read_to_string(&path) else { continue };
            let opts = Options { revisions: rev, ..Options::default() };
            let doc = extract_with(&parts, kind, &opts).unwrap_or_else(|e| panic!("{name}: {e}"));
            let got = parse(&to_json(&doc));
            let want = parse(&want);
            if got != want {
                let (Json::Obj(g), Json::Obj(w)) = (&got, &want) else { unreachable!() };
                let (Some(Json::Arr(gb)), Some(Json::Arr(wb))) = (g.get("blocks"), w.get("blocks")) else {
                    unreachable!()
                };
                for (i, (x, y)) in gb.iter().zip(wb.iter()).enumerate() {
                    assert_eq!(x, y, "{name} {view}: block {i}");
                }
                assert_eq!(got, want, "{name} {view}");
            }
            n += 1;
            *per_kind.entry(kind.name()).or_insert(0) += 1;
        }
    }
    assert!(n >= 36, "only {n} fixture readings");
    println!("fixtures: {n} readings of {} files equal the source ({per_kind:?})", fixtures().len());
}
