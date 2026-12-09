//! No package makes scan, clean or mask panic: real fixtures with one part
//! mutated, parts deleted, parts swapped, and garbage.
mod support;

use ooxmlscan::clean::{self, Options};
use ooxmlscan::{Package, scan};
use std::time::Instant;
use support::{Rng, fixture_names, fixtures_dir, load_dir};

fn exercise(pkg: &Package) {
    let r = scan(pkg);
    let out = clean::clean(pkg, &r, &Options::all());
    let _ = scan(&out.package);
    let changes: Vec<(usize, String)> =
        r.texts.iter().enumerate().take(50).map(|(i, _)| (i, "[가림]".to_string())).collect();
    let (m, _) = clean::mask(pkg, &r, &changes);
    let _ = scan(&m.package);
    let _ = ooxmlscan::json::report(&r, true);
}

#[test]
fn mutated_packages_never_panic() {
    let t = Instant::now();
    let pkgs: Vec<Package> = fixture_names().iter().map(|n| load_dir(&fixtures_dir().join(n))).collect();
    let mut r = Rng::new(0xC0FFEE);
    let tokens: &[&[u8]] = &[
        b"<",
        b">",
        b"/>",
        b"&",
        b"\"",
        b" hidden=\"1\"",
        b" state=\"veryHidden\"",
        b" r=\"XFD1048576\"",
        b" r=\"A0\"",
        b" s=\"99999\"",
        b" t=\"s\"",
        b"<v>4294967295</v>",
        b"<v>-1</v>",
        b" ref=\"A1:XFD1048576\"",
        b" min=\"0\" max=\"99999999999\"",
        b" width=\"0\"",
        b" r:id=\"rId999\"",
        b" localSheetId=\"77\"",
        b"_x00",
        b"\xff",
        "한".as_bytes(),
        b" formatCode=\"[\"",
        b";;;",
        b" theme=\"999\" tint=\"-5\"",
    ];
    let mut n = 0;
    for _ in 0..2_500 {
        let mut pkg = r.pick(&pkgs).clone();
        let names: Vec<String> = pkg.names().map(String::from).collect();
        match r.below(5) {
            0 => {
                let victim = r.pick(&names).clone();
                pkg.remove(&victim);
            }
            1 => {
                let a = r.pick(&names).clone();
                let b = r.pick(&names).clone();
                let ab = pkg.get(&a).unwrap().to_vec();
                let bb = pkg.get(&b).unwrap().to_vec();
                pkg.insert(&a, bb);
                pkg.insert(&b, ab);
            }
            _ => {
                let victim = r.pick(&names).clone();
                let mut b = pkg.get(&victim).unwrap().to_vec();
                for _ in 0..1 + r.below(3) {
                    let at = if b.is_empty() { 0 } else { r.below(b.len()) };
                    if r.below(2) == 0 || b.is_empty() {
                        let tok = r.pick(tokens);
                        b.splice(at..at, tok.iter().copied());
                    } else {
                        let end = (at + 1 + r.below(24)).min(b.len());
                        b.drain(at..end);
                    }
                }
                pkg.insert(&victim, b);
            }
        }
        exercise(&pkg);
        n += 1;
    }
    // Garbage.
    for i in 0..200 {
        let mut pkg = Package::new();
        for k in 0..r.below(6) {
            let len = r.below(200);
            let bytes: Vec<u8> = (0..len).map(|_| r.next() as u8).collect();
            let name = [
                "[Content_Types].xml",
                "_rels/.rels",
                "xl/workbook.xml",
                "xl/_rels/workbook.xml.rels",
                "xl/worksheets/sheet1.xml",
                "docProps/core.xml",
            ][k % 6];
            pkg.insert(name, bytes);
        }
        let _ = i;
        exercise(&pkg);
        n += 1;
    }
    println!(
        "robustness: {n} damaged packages scanned, cleaned and masked, no panic ({:.1} s)",
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn huge_ranges_stay_cheap() {
    // A merge over the whole sheet and a print area of one cell over many cells.
    let mut pkg = load_dir(&fixtures_dir().join("control-plain"));
    let mut rows = String::new();
    for i in 1..=20_000 {
        rows.push_str(&format!(
            "<row r=\"{i}\"><c r=\"A{i}\" t=\"inlineStr\"><is><t>v{i}</t></is></c><c r=\"B{i}\"><v>{i}</v></c></row>"
        ));
    }
    let sheet = format!(
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>{rows}</sheetData><mergeCells>{}</mergeCells></worksheet>",
        "<mergeCell ref=\"A1:XFD1048576\"/>".repeat(200)
    );
    pkg.insert("xl/worksheets/sheet1.xml", sheet.into_bytes());
    let t = Instant::now();
    let r = scan(&pkg);
    let secs = t.elapsed().as_secs_f64();
    println!(
        "huge ranges: 40,000 cells under 200 whole-sheet merges scanned in {secs:.2} s ({} text items)",
        r.texts.len()
    );
    assert!(secs < 10.0);
}
