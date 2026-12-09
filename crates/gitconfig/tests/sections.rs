//! Parser-based section rename/remove (`edit::*_section_parsed`).
//!
//! 1. On files without scanner hazards they produce exactly what git's own
//!    `--rename-section` / `--remove-section` produce (`edit::rename_section`
//!    and `edit::remove_section` are checked against git by the recorded
//!    corpus, so this ties the parsed versions to git too).
//! 2. On every file git accepts they do what the command means: remove
//!    exactly the variables of that section / move exactly them to the new
//!    name, and leave a file git still accepts. git's own scanner is
//!    measured against the same property.

mod common;

use common::*;
use gitconfig::edit::{self, EditError};
use gitconfig::lint::{Hazard, lint};
use gitconfig::{Dialect, parse_with};

const SCANNER_HAZARDS: &[Hazard] = &[
    Hazard::SectionScanner,
    Hazard::NulByte,
    Hazard::HeaderCase,
    Hazard::ByteOrderMark,
];

const NEW_NAMES: &[&str] = &[
    "renamed",
    "New",
    "r.sub",
    "r.Su b\"q\\",
    "-ok",
    "r.",
    "x.y.z",
];

fn doc_for(i: u64) -> Vec<u8> {
    let mut r = Rng::new(0x5ec7, i);
    match r.below(4) {
        0 => r.pick(&curated()).clone(),
        1 => {
            let src = grammar_doc(&mut r);
            mutate(&mut r, &src)
        }
        _ => grammar_doc(&mut r),
    }
}

/// Section bases the parser sees in a file, plus one that is absent.
fn bases(doc: &[u8]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    if let Ok(cfg) = parse_with(doc, Dialect::Git245) {
        for e in cfg.entries() {
            if let Some(l) = e.key().iter().rposition(|&c| c == b'.') {
                let b = e.key()[..l].to_vec();
                if !b.is_empty() && !out.contains(&b) {
                    out.push(b);
                }
            }
        }
    }
    out.push(b"absent".to_vec());
    out
}

fn base_of(key: &[u8]) -> &[u8] {
    &key[..key.iter().rposition(|&c| c == b'.').unwrap_or(0)]
}

/// What the parser reads, as (key, value).
type Listing = Vec<(Vec<u8>, Option<Vec<u8>>)>;

fn listing(doc: &[u8]) -> Option<Listing> {
    parse_with(doc, Dialect::Git245).ok().map(|c| {
        c.entries()
            .iter()
            .map(|e| (e.key().to_vec(), e.value().map(<[u8]>::to_vec)))
            .collect()
    })
}

fn canonical_base(name: &str) -> Vec<u8> {
    let n = name.as_bytes();
    let dot = n.iter().position(|&c| c == b'.').unwrap_or(n.len());
    let mut out: Vec<u8> = n[..dot].iter().map(u8::to_ascii_lowercase).collect();
    out.extend_from_slice(&n[dot..]);
    out
}

fn expected_after_remove(before: &Listing, base: &[u8]) -> Listing {
    before
        .iter()
        .filter(|(k, _)| base_of(k) != base)
        .cloned()
        .collect()
}

fn expected_after_rename(before: &Listing, base: &[u8], new: &str) -> Listing {
    let nb = canonical_base(new);
    before
        .iter()
        .map(|(k, v)| {
            if base_of(k) == base {
                let mut nk = nb.clone();
                nk.extend_from_slice(&k[base.len()..]);
                (nk, v.clone())
            } else {
                (k.clone(), v.clone())
            }
        })
        .collect()
}

#[test]
fn parsed_section_ops_equal_git_on_clean_files() {
    let (mut files, mut checks) = (0, 0);
    for i in 0..20_000 {
        let doc = doc_for(i);
        let Ok(findings) = lint(&doc) else { continue };
        if findings.iter().any(|f| SCANNER_HAZARDS.contains(&f.hazard)) {
            continue;
        }
        files += 1;
        for b in bases(&doc) {
            // git compares names case-sensitively; give it the parser's spelling.
            if b.contains(&b'\n') || b.contains(&0) {
                continue;
            }
            let git = edit::remove_section(Some(&doc), &b);
            let ours = edit::remove_section_parsed(Some(&doc), &b);
            assert_eq!(git, ours, "remove {} from {}", esc(&b), esc(&doc));
            for new in NEW_NAMES {
                let git = edit::rename_section(Some(&doc), &b, new);
                let ours = edit::rename_section_parsed(Some(&doc), &b, new);
                assert_eq!(git, ours, "rename {} -> {new:?} in {}", esc(&b), esc(&doc));
            }
            checks += 1 + NEW_NAMES.len();
        }
    }
    assert!(files > 5_000, "too few clean files: {files}");
    println!(
        "section ops: parsed == git on {files} hazard-free files ({checks} rename/remove calls)"
    );
}

#[test]
fn parsed_section_ops_do_what_they_say_git_does_not_always() {
    let (mut calls, mut removes, mut git_wrong, mut git_files) =
        (0usize, 0usize, 0usize, std::collections::BTreeSet::new());
    let mut files = 0usize;
    for i in 0..20_000 {
        let doc = doc_for(i);
        let Some(before) = listing(&doc) else {
            continue;
        };
        if doc.contains(&0) {
            continue; // keys are C strings there; the property needs real keys
        }
        files += 1;
        for b in bases(&doc) {
            if b.contains(&b'\n') {
                continue;
            }
            let present = before.iter().any(|(k, _)| base_of(k) == b.as_slice());
            // remove
            match edit::remove_section_parsed(Some(&doc), &b) {
                Ok(out) => {
                    let after =
                        listing(&out).unwrap_or_else(|| panic!("remove broke {}", esc(&doc)));
                    assert_eq!(
                        after,
                        expected_after_remove(&before, &b),
                        "remove {} from {}",
                        esc(&b),
                        esc(&doc)
                    );
                }
                Err(EditError::NoSuchSection) => {
                    assert!(!present || bases_without_entries(&doc, &b))
                }
                Err(e) => panic!("remove: {e:?}"),
            }
            match edit::remove_section(Some(&doc), &b) {
                Ok(out) if listing(&out) != Some(expected_after_remove(&before, &b)) => {
                    git_wrong += 1;
                    git_files.insert(i);
                }
                Err(EditError::NoSuchSection) if present => {
                    git_wrong += 1;
                    git_files.insert(i);
                }
                _ => {}
            }
            // rename
            for new in NEW_NAMES {
                match edit::rename_section_parsed(Some(&doc), &b, new) {
                    Ok(out) => {
                        let after =
                            listing(&out).unwrap_or_else(|| panic!("rename broke {}", esc(&doc)));
                        assert_eq!(
                            after,
                            expected_after_rename(&before, &b, new),
                            "rename {} -> {new:?} in {}",
                            esc(&b),
                            esc(&doc)
                        );
                    }
                    Err(EditError::NoSuchSection) => {
                        assert!(!present || bases_without_entries(&doc, &b))
                    }
                    Err(e) => panic!("rename: {e:?}"),
                }
            }
            calls += 1 + NEW_NAMES.len();
            removes += 1;
        }
    }
    println!(
        "section ops: parsed versions touch exactly the named section in {calls} calls on {files} files; git's scanner removed the wrong variables, broke the file or missed the section in {git_wrong} of {removes} remove calls ({} files)",
        git_files.len()
    );
    assert!(git_wrong > 0, "the corpus should contain scanner hazards");
}

/// A base can be present in `bases` only through entries, so a parsed op
/// can only miss it if the header text is not what the entry key says
/// (a NUL in the subsection). Never expected here.
fn bases_without_entries(_doc: &[u8], _b: &[u8]) -> bool {
    false
}

#[test]
fn findings_1a_alias_is_removed_cleanly() {
    let text = b"[core]\n\tbare = false\n[alias]\n\tsw = \"!f() { \\\n\t\t[ -z \\\"$1\\\" ] && echo usage && return 1; \\\n\t\tgit switch \\\"$1\\\"; \\\n\t}; f\"\n\tst = status\n[user]\n\tname = Ada\n";
    // git leaves junk that it then refuses to read.
    let git = edit::remove_section(Some(text), "alias").unwrap();
    assert!(parse_with(&git, Dialect::Git244).is_err());
    // The parsed version removes the section and nothing else.
    let ours = edit::remove_section_parsed(Some(text), "alias").unwrap();
    assert_eq!(ours, b"[core]\n\tbare = false\n[user]\n\tname = Ada\n");
    // Rename keeps the alias intact.
    let renamed = edit::rename_section_parsed(Some(text), "alias", "old-alias").unwrap();
    let cfg = parse_with(&renamed, Dialect::Git244).unwrap();
    assert!(
        cfg.get("old-alias.sw")
            .unwrap()
            .value()
            .unwrap()
            .starts_with(b"!f() {")
    );
}
