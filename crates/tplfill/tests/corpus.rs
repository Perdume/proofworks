// The gate: every template of the split corpus filled for 300 people, one file
// each and one combined file, read back with an independent reader.
mod common;

use common::*;
use std::collections::BTreeSet;
use std::time::Instant;
use tplfill::{Kind, PlaceholderKind, Record, Template, default_format};

fn n_people() -> usize {
    std::env::var("TPLFILL_PEOPLE").ok().and_then(|v| v.parse().ok()).unwrap_or(300)
}

/// The keys each template must offer, whatever program saved it.
fn expected_keys(name: &str) -> &'static [&'static str] {
    let stem = name.split('.').next().unwrap();
    let stem = stem.strip_prefix("lo-").map(|s| format!("word-{s}")).unwrap_or(stem.to_string());
    match stem.as_str() {
        "word-split" | "hangul-split" => &["이름", "학년", "반", "번호", "보호자", "연락처", "금액", "생일", "주소"],
        "word-links" | "word-merge" | "word-controls" => {
            &["이름", "연락처", "보호자", "학년", "반", "주소", "금액", "생일"]
        }
        "word-boxes" => &["이름", "보호자", "학년", "연락처", "주소", "반", "금액"],
        "word-picture" => &["이름", "학년", "반", "보호자", "연락처", "사진", "도장"],
        "word-sections" => &["이름", "생일", "학년", "금액"],
        "hangul-click" | "hangul-boxes" | "hangul-sections" => {
            &["이름", "학년", "반", "보호자", "연락처", "금액", "주소", "생일"]
        }
        "hangul-picture" => &["이름", "학년", "반", "보호자", "연락처", "금액", "주소", "생일", "사진"],
        _ => panic!("unknown template {name}"),
    }
}

/// Placeholder kinds a template must show (kind, key).
fn expected_kinds(name: &str) -> Vec<(PlaceholderKind, &'static str)> {
    use PlaceholderKind::*;
    let stem = name.split('.').next().unwrap();
    let stem = stem.strip_prefix("lo-").map(|s| format!("word-{s}")).unwrap_or(stem.to_string());
    match stem.as_str() {
        "word-merge" => {
            ["이름", "보호자", "금액", "생일", "학년", "반", "주소", "연락처"].map(|k| (MergeField, k)).to_vec()
        }
        "word-controls" => vec![
            (ContentControl, "이름"),
            (ContentControl, "연락처"),
            (ContentControl, "주소"),
            (ContentControl, "보호자"),
        ],
        "word-picture" => vec![(Picture, "사진"), (Picture, "도장")],
        "hangul-picture" => vec![(Picture, "사진")],
        "hangul-click" => vec![
            (ClickHere, "이름"),
            (ClickHere, "보호자"),
            (ClickHere, "연락처"),
            (ClickHere, "학년"),
            (ClickHere, "반"),
        ],
        _ => vec![],
    }
}

fn value_texts(tpl: &Template, rec: &Record) -> Vec<String> {
    let mut out = Vec::new();
    for p in tpl.placeholders() {
        if p.kind == PlaceholderKind::Picture {
            continue;
        }
        let v = &rec[&p.key];
        out.push(norm(&default_format(&p.key, &p.spec, v)));
    }
    out
}

fn count(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).filter(|w| *w == needle).count()
}

fn template_count(parts: &tplfill::Parts, part: &str, needle: &[u8]) -> usize {
    get(parts, part).map(|d| count(d, needle)).unwrap_or(0)
}

#[test]
fn placeholders_found_in_every_template() {
    for name in TEMPLATES {
        let tpl = open(name);
        let keys: BTreeSet<String> = tpl.keys().into_iter().collect();
        let want: BTreeSet<String> = expected_keys(name).iter().map(|s| s.to_string()).collect();
        assert_eq!(keys, want, "{name}");
        let ph = tpl.placeholders();
        for (k, key) in expected_kinds(name) {
            assert!(ph.iter().any(|p| p.kind == k && p.key == key), "{name}: no {} {key}: {ph:?}", k.name());
        }
        for p in &ph {
            assert!(!p.locations.is_empty(), "{name}: {} without a location", p.key);
            for l in &p.locations {
                assert!(!l.context.contains('\n'), "{name}: context with a line break");
            }
        }
        // pictures come with the images, not the roster columns
        let rep = tpl.report(&people(3));
        let pics: Vec<&str> =
            ph.iter().filter(|p| p.kind == PlaceholderKind::Picture).map(|p| p.key.as_str()).collect();
        assert!(rep.missing.iter().all(|m| pics.contains(&m.as_str())), "{name}: {rep:?}");
    }
    println!("cases: {} templates, every expected key and kind found", TEMPLATES.len());
}

fn gate_one(name: &str, n: usize) -> (f64, usize) {
    let tpl = open(name);
    let kind = tpl.kind();
    let tparts = parts_of(name);
    let pics: Vec<String> =
        tpl.placeholders().into_iter().filter(|p| p.kind == PlaceholderKind::Picture).map(|p| p.key).collect();
    let mut secs = 0f64;
    let mut checked = 0usize;
    for i in 0..n {
        let rec = person(i);
        let imgs = pictures(i);
        let t0 = Instant::now();
        let f = tpl.fill(&rec, &imgs);
        secs += t0.elapsed().as_secs_f64();
        let what = format!("{name} person {i}");
        assert!(f.missing.is_empty(), "{what}: missing {:?}", f.missing);
        assert!(f.bad_images.is_empty(), "{what}: bad images {:?}", f.bad_images);
        check_xml(&f.parts, &what);
        match kind {
            Kind::Docx => check_opc(&f.parts, &what),
            Kind::Hwpx => check_hwpx(&f.parts, &what),
        }
        let t = text(&f.parts, kind);
        assert!(!t.contains("{{"), "{what}: {{{{ left in {t}");
        assert!(!t.contains('«'), "{what}: merge field placeholder left in {t}");
        for v in value_texts(&tpl, &rec) {
            assert!(t.contains(&v), "{what}: {v:?} missing from {t}");
            checked += 1;
        }
        for p in tpl.preview(&rec) {
            let p = norm(&p);
            assert!(t.contains(&p), "{what}: paragraph {p:?} missing from {t}");
        }
        for k in &pics {
            assert!(f.parts.iter().any(|(_, d)| *d == imgs[k]), "{what}: picture {k} not in the package");
        }
        match kind {
            Kind::Hwpx => {
                assert!(get(&f.parts, "Preview/PrvImage.png").is_none(), "{what}: stale preview picture kept");
                if let Some(pv) = get(&f.parts, "Preview/PrvText.txt") {
                    let pv = String::from_utf8(pv.to_vec()).expect("PrvText UTF-8");
                    assert!(!pv.contains("{{"), "{what}: preview text not rewritten: {pv}");
                    assert!(norm(&pv).contains(&norm(&rec["이름"])), "{what}: preview text without the name: {pv}");
                }
            }
            Kind::Docx => {
                if get(&tparts, "docProps/thumbnail.jpeg").is_some() {
                    assert!(get(&f.parts, "docProps/thumbnail.jpeg").is_none(), "{what}: stale thumbnail kept");
                }
                if let Some(s) = get(&f.parts, "word/settings.xml") {
                    assert!(!s.windows(10).any(|w| w == b"mailMerge>"), "{what}: mail merge data source kept");
                }
            }
        }
    }
    (secs, checked)
}

#[test]
fn three_hundred_people_each_template() {
    let n = n_people();
    let mut total = 0;
    for name in TEMPLATES {
        let (secs, checked) = gate_one(name, n);
        total += checked;
        println!("corpus: {name}: {n} people filled in {:.1} ms, {checked} values found", secs * 1e3);
    }
    println!(
        "corpus: {} templates x {n} people, {total} values read back, no {{{{ left, XML well-formed",
        TEMPLATES.len()
    );
}

#[test]
fn combined_three_hundred() {
    let n = n_people();
    let recs = people(n);
    let imgs: Vec<_> = (0..n).map(pictures).collect();
    let mut total_ms = 0f64;
    for name in TEMPLATES {
        let tpl = open(name);
        let kind = tpl.kind();
        let tparts = parts_of(name);
        let t0 = Instant::now();
        let c = tpl.combine(&recs, &imgs);
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        total_ms += ms;
        let what = format!("{name} combined");
        check_xml(&c, &what);
        let t = text(&c, kind);
        assert!(!t.contains("{{"), "{what}: {{{{ left");
        assert!(!t.contains('«'), "{what}: merge field placeholder left");
        for r in &recs {
            for v in value_texts(&tpl, r) {
                assert!(t.contains(&v), "{what}: {v:?} missing");
            }
        }
        let pics: Vec<String> =
            tpl.placeholders().into_iter().filter(|p| p.kind == PlaceholderKind::Picture).map(|p| p.key).collect();
        for (i, im) in imgs.iter().enumerate() {
            for k in &pics {
                assert!(c.iter().any(|(_, d)| *d == im[k]), "{what}: person {i} picture {k} missing");
            }
        }
        match kind {
            Kind::Docx => {
                check_opc(&c, &what);
                let doc = get(&c, "word/document.xml").unwrap();
                let sect = template_count(&tparts, "word/document.xml", b"<w:sectPr");
                let got = count(doc, b"<w:sectPr");
                assert_eq!(got, sect * n, "{what}: one set of sections per person");
                // each person after the first restarts page numbers
                let tpg = template_count(&tparts, "word/document.xml", b"<w:pgNumType");
                let pg = count(doc, b"<w:pgNumType");
                assert!(pg >= tpg * n.min(1) + (n - 1), "{what}: {pg} page number settings for {n} people");
                unique_attr(doc, b"docPr", b"id", &what);
                unique_attr(doc, b"w:bookmarkStart", b"w:id", &what);
                unique_attr(doc, b"w:bookmarkStart", b"w:name", &what);
                println!("combine: {name}: {n} people, {} sections, {:.1} ms", got, ms);
            }
            Kind::Hwpx => {
                check_hwpx(&c, &what);
                let is_sec = |pn: &str| pn.starts_with("Contents/section") && pn.ends_with(".xml");
                let tsecs = tparts.iter().filter(|(pn, _)| is_sec(pn)).count();
                let secs = c.iter().filter(|(pn, _)| is_sec(pn)).count();
                let mut breaks = 0;
                for (pn, d) in &c {
                    if is_sec(pn) {
                        breaks += count(d, b"pageBreak=\"1\"");
                    }
                }
                if tsecs == 1 {
                    // one section: each person after the first starts with a page break
                    // and a new page number
                    assert_eq!(secs, 1, "{what}");
                    assert!(breaks >= n - 1, "{what}: {breaks} page breaks for {n} people");
                    let d = get(&c, "Contents/section0.xml").unwrap();
                    let nn = count(d, b"<hp:newNum num=\"1\" numType=\"PAGE\"");
                    let tn = template_count(&tparts, "Contents/section0.xml", b"<hp:newNum num=\"1\" numType=\"PAGE\"");
                    assert_eq!(nn, tn * n + (n - 1), "{what}: page number restarts");
                } else {
                    // several sections: every section of every person is its own section (a new page)
                    assert_eq!(secs, tsecs * n, "{what}: sections");
                }
                println!("combine: {name}: {n} people, {secs} sections, {breaks} page breaks, {:.1} ms", ms);
            }
        }
    }
    println!(
        "combine: {} templates x {n} people in one file each ({total_ms:.0} ms in all): every value read back, a new section or page and page number 1 per person, ids unique",
        TEMPLATES.len()
    );
}

/// Every value of `attr` on elements named `el` (any prefix when `el` has none) is distinct.
fn unique_attr(src: &[u8], el: &[u8], attr: &[u8], what: &str) {
    let toks = tplfill::xml::tokenize(src).unwrap();
    let mut seen = BTreeSet::new();
    for t in &toks {
        if !t.is_open() {
            continue;
        }
        let nm = t.name(src);
        let hit = if el.contains(&b':') { nm == el } else { tplfill::xml::local_name(nm) == el };
        if !hit {
            continue;
        }
        if let Some(v) = tplfill::xml::attr_str(src, t, attr) {
            assert!(
                seen.insert(v.clone()),
                "{what}: {} {} = {v} twice",
                String::from_utf8_lossy(el),
                String::from_utf8_lossy(attr)
            );
        }
    }
}

/// What a per-run find-and-replace (python-docx style: each `<w:t>` / `<hp:t>`
/// text on its own) fills, against tplfill, on the same templates.
#[test]
fn naive_per_run_replace() {
    let mut ours_total = 0;
    let mut naive_total = 0;
    let mut naive_docs = 0;
    for name in TEMPLATES {
        let tpl = open(name);
        let ours: usize = tpl.placeholders().iter().map(|p| p.locations.len()).sum();
        let parts = parts_of(name);
        let mut naive = 0;
        for (n, d) in &parts {
            if !is_xml(n) {
                continue;
            }
            let toks = tplfill::xml::tokenize(d).unwrap();
            let mut in_t = false;
            for t in &toks {
                match t.kind {
                    tplfill::xml::Kind::Start => in_t = tplfill::xml::local_name(t.name(d)) == b"t",
                    tplfill::xml::Kind::End | tplfill::xml::Kind::Empty => in_t = false,
                    tplfill::xml::Kind::Text if in_t => {
                        let s = tplfill::xml::decode(t.bytes(d));
                        let mut rest = s.as_str();
                        while let Some(a) = rest.find("{{") {
                            match rest[a..].find("}}") {
                                Some(b) => {
                                    naive += 1;
                                    rest = &rest[a + b + 2..];
                                }
                                None => break,
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if naive == ours {
            naive_docs += 1;
        }
        ours_total += ours;
        naive_total += naive;
        println!("naive: {name}: per-run replace fills {naive} of {ours} placeholders, tplfill {ours}");
    }
    println!(
        "naive: per-run replace fills {naive_total} of {ours_total} placeholders ({:.0}%) and {naive_docs} of {} templates completely; tplfill fills all",
        naive_total as f64 * 100.0 / ours_total as f64,
        TEMPLATES.len()
    );
    assert!(naive_total < ours_total);
}
