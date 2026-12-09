//! Cleaned copies: structurally sound, nothing the chosen actions cover is left,
//! and what was visible is unchanged. Masked copies: no planted marker survives
//! where it can be rewritten.
mod support;

use ooxmlscan::clean::{self, Options};
use ooxmlscan::{Handle, Place, Report, scan};
use support::{fixture_names, fixtures_dir, load_dir};

fn visible(r: &Report) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = r
        .texts
        .iter()
        .filter(|t| matches!(t.place, Place::VisibleCells | Place::OutsidePrintArea))
        .map(|t| (r.location(t), t.text.clone()))
        .collect();
    v.sort();
    v
}

#[test]
fn clean_removes_everything_it_covers() {
    let mut failures = Vec::new();
    let mut n = 0;
    let mut removed = 0;
    for name in fixture_names() {
        let pkg = load_dir(&fixtures_dir().join(&name));
        let before = scan(&pkg);
        let opts = Options::all();
        let out = clean::clean(&pkg, &before, &opts);
        n += 1;
        for p in clean::check_package(&out.package) {
            failures.push(format!("{name}: broken copy: {p}"));
        }
        let after = scan(&out.package);
        for f in after.findings.iter().filter(|f| opts.covers(f.action)) {
            let kept = f.sheet.as_ref().is_some_and(|s| out.kept_sheets.contains(s));
            if !kept {
                failures.push(format!("{name}: left after clean: [{}] {}", f.place.id(), f.summary));
            }
        }
        removed += before.findings.iter().filter(|f| opts.covers(f.action)).count();
        if visible(&before) != visible(&after) {
            failures.push(format!("{name}: visible cells changed:\n  {:?}\n  {:?}", visible(&before), visible(&after)));
        }
        // Cleaning a clean copy changes nothing.
        let again = clean::clean(&out.package, &after, &opts);
        if again.package != out.package
            && !after.findings.iter().any(|f| f.sheet.as_ref().is_some_and(|s| out.kept_sheets.contains(s)))
        {
            failures.push(format!("{name}: second clean changed the copy: {:?}", again.done));
        }
    }
    println!("clean: {n} fixtures, {removed} findings removed, 0 left, copies sound");
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn mask_rewrites_every_maskable_marker() {
    let mut failures = Vec::new();
    let mut masked = 0;
    for name in fixture_names() {
        let pkg = load_dir(&fixtures_dir().join(&name));
        let before = scan(&pkg);
        let changes: Vec<(usize, String)> = before
            .texts
            .iter()
            .enumerate()
            .filter(|(_, t)| t.text.contains("ZQ"))
            .map(|(i, t)| (i, t.text.replace("ZQ", "[가림]")))
            .collect();
        if changes.is_empty() {
            continue;
        }
        let (out, skipped) = clean::mask(&pkg, &before, &changes);
        for p in clean::check_package(&out.package) {
            failures.push(format!("{name}: broken masked copy: {p}"));
        }
        let after = scan(&out.package);
        for t in after.texts.iter().filter(|t| t.text.contains("ZQ")) {
            let unmaskable = before.texts.iter().any(|b| b.text == t.text && b.handle == Handle::None);
            if !unmaskable {
                failures.push(format!("{name}: marker survived masking in {}: {}", t.place.id(), t.text));
            }
        }
        for s in &skipped {
            if before.texts[s.text].handle != Handle::None {
                failures.push(format!("{name}: skipped a maskable item: {:?}", s));
            }
        }
        masked += changes.len() - skipped.len();
        // Masked text reads back exactly.
        for (i, new) in &changes {
            let t = &before.texts[*i];
            if t.handle == Handle::None {
                continue;
            }
            if !after.texts.iter().any(|a| &a.text == new) && t.place != Place::UnusedStrings {
                failures.push(format!("{name}: masked text not found: {new}"));
            }
        }
    }
    println!("mask: {masked} items rewritten across the fixtures");
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn masked_numbers_stay_hidden_numbers() {
    // A number hidden by `;;;` masked with a number must stay a number, or the
    // format no longer hides it (`;;;` has no text section). The first digit is
    // kept: a zero hidden by a format is not hidden information, so the scanner
    // reports zeros as visible.
    let mut checked = 0;
    for name in fixture_names() {
        let pkg = load_dir(&fixtures_dir().join(&name));
        let before = scan(&pkg);
        let changes: Vec<(usize, String)> = before
            .texts
            .iter()
            .enumerate()
            .filter(|(_, t)| t.place == Place::InvisibleFormat && clean::is_plain_number(&t.text))
            .map(|(i, t)| {
                (i, t.text.char_indices().map(|(j, c)| if j > 0 && c.is_ascii_digit() { '0' } else { c }).collect())
            })
            .collect();
        if changes.is_empty() {
            continue;
        }
        let (out, _) = clean::mask(&pkg, &before, &changes);
        let after = scan(&out.package);
        for (i, new) in &changes {
            let at = before.location(&before.texts[*i]);
            let t = after.texts.iter().find(|t| after.location(t) == at).expect("masked cell still there");
            assert_eq!((&t.text, t.place), (new, Place::InvisibleFormat), "{name} {at}");
            checked += 1;
        }
    }
    assert!(checked > 0);
    for (s, ok) in [
        ("0", true),
        ("-12", true),
        ("3.5", true),
        (".5", true),
        ("1E+21", true),
        ("1e-3", true),
        ("", false),
        ("-", false),
        ("1.", true),
        ("1E", false),
        ("12a", false),
        ("9001011******", false),
        ("[이름]", false),
    ] {
        assert_eq!(clean::is_plain_number(s), ok, "{s}");
    }
    println!("mask: {checked} hidden number cells masked with numbers stay hidden");
}
