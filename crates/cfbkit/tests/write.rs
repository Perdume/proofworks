//! The writer: layouts the gate names (small streams only, large only, mixed,
//! nested storages, DIFAT), the red-black directory, determinism, refusals.

mod common;
use cfbkit::{Builder, Cfb, Error, Meta, compare_names, write};
use common::*;
use std::cmp::Ordering;

fn roundtrip(streams: &[(String, Vec<u8>)], storages: &[&str]) -> Vec<u8> {
    let mut b = Builder::new();
    for s in storages {
        b.storage(s);
    }
    for (p, d) in streams {
        b.stream(p, d);
    }
    let file = b.finish().expect("writes");
    let cfb = Cfb::open(&file).expect("reads back");
    assert_eq!(listing(&cfb), listing_of(streams, storages), "stream map survives");
    tree_is_red_black(&file);
    // Reading and writing again gives the same bytes (canonical form).
    assert_eq!(cfbkit::rewrite(&file).unwrap(), file, "rewrite is the identity on cfbkit output");
    file
}

/// Checks every storage's sibling tree with a reader independent of the crate:
/// in-order names strictly ascending by the format's comparison, root black, no
/// red node with a red child, the same number of black nodes on every path.
fn tree_is_red_black(b: &[u8]) {
    let m = Map::of(b);
    let n = m.dir_secs.len() * m.ssz / 128;
    let name = |id: usize| {
        let o = m.dir_entry(id);
        let k = (u16at(b, o + 64) as usize / 2).saturating_sub(1);
        String::from_utf16(&(0..k).map(|i| u16at(b, o + 2 * i)).collect::<Vec<_>>()).unwrap()
    };
    let f = |id: usize, off: usize| u32at(b, m.dir_entry(id) + off);
    let black = |id: usize| b[m.dir_entry(id) + 67] == 1;
    fn check(id: u32, f: &dyn Fn(usize, usize) -> u32, black: &dyn Fn(usize) -> bool, out: &mut Vec<usize>) -> usize {
        if id == u32::MAX {
            return 1;
        }
        let id = id as usize;
        let (l, r) = (f(id, 68), f(id, 72));
        if !black(id) {
            for c in [l, r] {
                assert!(c == u32::MAX || black(c as usize), "red node {id} has a red child");
            }
        }
        let hl = check(l, f, black, out);
        out.push(id);
        let hr = check(r, f, black, out);
        assert_eq!(hl, hr, "black height differs under {id}");
        hl + black(id) as usize
    }
    for id in 0..n {
        let t = b[m.dir_entry(id) + 66];
        if t == 1 || t == 5 {
            let root = f(id, 76);
            if root == u32::MAX {
                continue;
            }
            assert!(black(root as usize), "tree root {root} is red");
            let mut order = Vec::new();
            check(root, &f, &black, &mut order);
            for w in order.windows(2) {
                assert_eq!(compare_names(&name(w[0]), &name(w[1])), Ordering::Less, "siblings out of order");
            }
        }
    }
}

fn s(p: &str, d: Vec<u8>) -> (String, Vec<u8>) {
    (p.to_string(), d)
}

#[test]
fn layouts() {
    let mut r = Rng(1);
    // Small streams only: everything in the mini stream, mini FAT over several sectors.
    let small: Vec<_> = (0..300).map(|i| s(&format!("s{i}"), r.bytes(1 + (i * 37) % 4095))).collect();
    let f = roundtrip(&small, &[]);
    let cfb = Cfb::open(&f).unwrap();
    assert!(cfb.entries().iter().skip(1).all(|e| e.in_mini_stream()));
    // Large streams only.
    let big = vec![s("Workbook", r.bytes(18_572)), s("A", r.bytes(4096)), s("B", r.bytes(100_000))];
    let f = roundtrip(&big, &[]);
    assert_eq!(u32at(&f, 60), 0xFFFF_FFFE, "no mini FAT");
    assert_eq!(Cfb::open(&f).unwrap().entries()[0].size(), 0, "empty mini stream");
    // The cutoff: 4095 goes to the mini stream, 4096 does not; empty streams have no chain.
    let edge =
        vec![s("a", r.bytes(4095)), s("b", r.bytes(4096)), s("c", r.bytes(4097)), s("e", vec![]), s("x", vec![7])];
    let f = roundtrip(&edge, &[]);
    let cfb = Cfb::open(&f).unwrap();
    let mini: Vec<bool> = cfb.entries().iter().skip(1).map(|e| e.in_mini_stream()).collect();
    assert_eq!(mini, [true, false, false, false, true]);
    // Mixed and nested, with an empty storage and names the format sorts by length first.
    let nested = vec![
        s("\u{5}SummaryInformation", r.bytes(200)),
        s("Workbook", r.bytes(9000)),
        s("\u{6}DataSpaces/Version", r.bytes(76)),
        s("\u{6}DataSpaces/DataSpaceMap", r.bytes(112)),
        s("\u{6}DataSpaces/DataSpaceInfo/StrongEncryptionDataSpace", r.bytes(64)),
        s("\u{6}DataSpaces/TransformInfo/StrongEncryptionTransform/\u{6}Primary", r.bytes(200)),
        s("a/b/c/d/e/f/g/h", r.bytes(5000)),
        s("한글/본문", "가나다".as_bytes().to_vec()),
    ];
    roundtrip(&nested, &["Empty", "a/b/Empty"]);
    // Many siblings: a deep red-black tree.
    let many: Vec<_> = (0..1000).map(|i| s(&format!("Item{}", (i * 7919) % 1000), vec![i as u8])).collect();
    roundtrip(&many, &[]);
    println!(
        "layouts: small only (300 streams), large only, cutoff 4095/4096, nested 8 deep, 1000 siblings: map, tree and rewrite ok"
    );
}

#[test]
fn difat() {
    // 109 FAT sectors cover 109 * 128 * 512 bytes (6.8 MiB); a bigger file needs DIFAT sectors.
    let mut r = Rng(2);
    let streams = vec![
        s("EncryptedPackage", r.bytes(7_500_000)),
        s("EncryptionInfo", r.bytes(1000)),
        s("Big2", r.bytes(9_000_000)),
    ];
    let f = roundtrip(&streams, &[]);
    let (nfat, ndif) = (u32at(&f, 44), u32at(&f, 72));
    assert!(nfat > 109 && ndif >= 2, "nfat {nfat}, ndif {ndif}");
    // The line: 109 FAT sectors map 13,952 sectors, one directory sector and the
    // FAT itself included, so 13,842 data sectors fit and 13,843 need a DIFAT sector.
    for (n, want) in [(13_842, (109, 0)), (13_843, (110, 1))] {
        let st = vec![s("S", r.bytes(n * 512))];
        let f = roundtrip(&st, &[]);
        assert_eq!((u32at(&f, 44), u32at(&f, 72)), want, "{n} data sectors");
    }
    println!("difat: {} MB file with {nfat} FAT sectors and {ndif} DIFAT sectors reads back", f.len() / 1_000_000);
}

#[test]
fn deterministic() {
    let mut r = Rng(3);
    let streams: Vec<_> = (0..40).map(|i| s(&format!("D{}/S{i}", i % 4), r.bytes((i * 997) % 9000))).collect();
    let a = write(&streams).unwrap();
    let mut shuffled = streams.clone();
    shuffled.reverse();
    shuffled.swap(3, 17);
    assert_eq!(write(&shuffled).unwrap(), a, "order of the input does not matter");
    assert_eq!(write(&streams).unwrap(), a, "same input, same bytes");
    // Pinned output: any change to the layout shows up here and must be checked
    // against LibreOffice again (make verify-full reads these very bytes).
    type Pin = (&'static str, Vec<(String, Vec<u8>)>, &'static str);
    let pins: [Pin; 3] = [
        ("empty", vec![], "443bdd7d94614d6181d9cacfedaaed619ca5d2f63eb76282721f82250a975b3e"),
        (
            "one",
            vec![s("Workbook", b"BIFF".to_vec())],
            "ff7dfba9ee6be89dcfee2e78fe3ebeb0799ffc89a2a587aaddb3247444de9a5a",
        ),
        ("mixed", streams.clone(), "2440336faf13bdd3914b4153655e1f6258bc09f1de1a1404dc56e6d413c41489"),
    ];
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/cfbkit-written");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, st, pin) in &pins {
        let f = write(st).unwrap();
        std::fs::write(dir.join(format!("{name}.cfb")), &f).unwrap();
        std::fs::write(
            dir.join(format!("{name}.tsv")),
            listing_of(st, &[]).iter().map(|l| format!("{l}\n")).collect::<String>(),
        )
        .unwrap();
        assert_eq!(&sha256(&f), pin, "{name}: the writer's output changed");
    }
    println!(
        "deterministic: order-independent, pinned SHA-256 of {} outputs (LibreOffice-checked by make verify-full)",
        pins.len()
    );
}

#[test]
fn metadata() {
    let clsid = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
    let mut b = Builder::new();
    b.stream("S/T", b"x");
    b.meta("", Meta { clsid, ..Meta::default() });
    b.meta("S", Meta { clsid, state_bits: 7, created: 1, modified: 2 });
    let f = b.finish().unwrap();
    let cfb = Cfb::open(&f).unwrap();
    assert_eq!(cfb.entries()[0].clsid(), clsid);
    let st = &cfb.entries()[cfb.find("S").unwrap()];
    assert_eq!((st.clsid(), st.state_bits(), st.created(), st.modified()), (clsid, 7, 1, 2));
    assert_eq!(cfbkit::rewrite(&f).unwrap(), f, "rewrite keeps metadata");
}

#[test]
fn refusals() {
    let w = |paths: &[&str]| write(&paths.iter().map(|p| (*p, &b"x"[..])).collect::<Vec<_>>());
    assert!(matches!(w(&[""]), Err(Error::BadName(_))));
    assert!(matches!(w(&["a//b"]), Err(Error::BadName(_))));
    assert!(matches!(w(&["/a"]), Err(Error::BadName(_))));
    assert!(matches!(w(&["a!"]), Err(Error::BadName(_))));
    assert!(matches!(w(&["a:b"]), Err(Error::BadName(_))));
    assert!(matches!(w(&["a\\b"]), Err(Error::BadName(_))));
    assert!(matches!(w(&["a\0"]), Err(Error::BadName(_))));
    assert!(matches!(w(&[&"x".repeat(32)]), Err(Error::BadName(_))));
    assert!(w(&[&"x".repeat(31)]).is_ok());
    assert!(w(&[&"가".repeat(31)]).is_ok(), "31 UTF-16 units of Hangul");
    assert!(matches!(w(&["a", "a"]), Err(Error::Conflict(_))));
    assert!(matches!(w(&["a", "A"]), Err(Error::Conflict(_))));
    assert!(matches!(w(&["a", "a/b"]), Err(Error::Conflict(_))));
    assert!(matches!(w(&["a/b", "a"]), Err(Error::Conflict(_))));
    let mut b = Builder::new();
    b.stream("a", b"x").meta("a", Meta::default());
    assert!(matches!(b.finish(), Err(Error::Conflict(_))));
    let mut b = Builder::new();
    b.meta("nope", Meta::default());
    assert!(matches!(b.finish(), Err(Error::Conflict(_))));
    println!(
        "refusals: empty, '//', '!', ':', '\\', NUL, 32 units, duplicates, case twins, stream/storage clash, metadata on a stream"
    );
}

#[test]
fn compare() {
    assert_eq!(compare_names("B", "AA"), Ordering::Less, "shorter first");
    assert_eq!(compare_names("abc", "ABC"), Ordering::Equal);
    assert_eq!(compare_names("abd", "ABC"), Ordering::Greater);
    assert_eq!(compare_names("é", "É"), Ordering::Equal, "simple case mapping beyond ASCII");
    assert_eq!(compare_names("ß", "ẞ"), Ordering::Less, "ß has no one-to-one upper case: it stays U+00DF");
}
