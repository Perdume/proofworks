//! Fixture tests. `tests/data/expect.tsv` records what pypdf 6.17 and poppler
//! read in each fixture (research/pdfmerge/make_fixtures.py); the engine must
//! read the same pages, sizes and turns, and refuse the same files.
//!
//! With `PDFMERGE_DUMP=<dir>` every merged and split output is written there
//! with `manifest.tsv` (output file, then its cards as `fixture:page@turn`),
//! for research/pdfmerge/check_readers.py to open with pypdf and poppler and
//! compare against `pdfunite` and `pdfseparate`.

use pdfmerge::{
    Pick, RangeError, SplitBy, merge, parse_ranges, select, split, split_parts, zip_parts,
};
use pdfpages::{self as engine, Doc};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(data().join(name)).unwrap()
}

struct Want {
    file: String,
    pages: Vec<(u16, [f64; 4], [f64; 4])>,
    refused: Option<String>,
}

fn expect() -> Vec<Want> {
    let text = std::fs::read_to_string(data().join("expect.tsv")).unwrap();
    let mut out: Vec<Want> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if out.last().is_none_or(|w| w.file != f[0]) {
            out.push(Want {
                file: f[0].into(),
                pages: vec![],
                refused: None,
            });
        }
        let w = out.last_mut().unwrap();
        if f[1] == "-" {
            w.refused = Some(f[2].into());
            continue;
        }
        let rect = |s: &str| -> [f64; 4] {
            let v: Vec<f64> = s.split(' ').map(|x| x.parse().unwrap()).collect();
            [v[0], v[1], v[2], v[3]]
        };
        w.pages
            .push((f[2].parse().unwrap(), rect(f[3]), rect(f[4])));
    }
    out
}

fn close(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| ((x * 1000.0).round() - (y * 1000.0).round()).abs() <= 1.0)
}

#[test]
fn fixtures_read_as_pypdf_and_poppler_read_them() {
    let (mut files, mut pages, mut refused) = (0, 0, Vec::new());
    for w in expect() {
        let r = Doc::open(&read(&w.file));
        match (&w.refused, r) {
            (None, Ok(d)) => {
                assert_eq!(d.page_count(), w.pages.len(), "{}: page count", w.file);
                for (i, (rot, media, crop)) in w.pages.iter().enumerate() {
                    let p = d.page_info(i);
                    assert_eq!(p.rotate, *rot, "{} page {}: rotation", w.file, i + 1);
                    assert!(
                        close(&p.media_box, media),
                        "{} page {}: media box {:?} vs {:?}",
                        w.file,
                        i + 1,
                        p.media_box,
                        media
                    );
                    assert!(
                        close(&p.crop_box, crop),
                        "{} page {}: crop box {:?} vs {:?}",
                        w.file,
                        i + 1,
                        p.crop_box,
                        crop
                    );
                }
                assert_eq!(
                    d.recovered(),
                    w.file == "bad-offsets.pdf",
                    "{}: recovered flag",
                    w.file
                );
                files += 1;
                pages += w.pages.len();
            }
            (Some(why), Err(e)) => {
                let ok = match why.as_str() {
                    "encrypted" => e == engine::Error::Encrypted,
                    _ => matches!(e, engine::Error::NotPdf | engine::Error::Damaged(_)),
                };
                assert!(ok, "{}: oracles say {why}, engine says {e}", w.file);
                refused.push(format!("{} {}", w.file, e.code()));
            }
            (None, Err(e)) => panic!("{}: oracles read it, engine refused: {e}", w.file),
            (Some(why), Ok(_)) => panic!("{}: oracles refuse it ({why}), engine read it", w.file),
        }
    }
    println!(
        "fixtures: {files} files ({pages} pages) read as pypdf/poppler read them (count, media box, crop box, turn); refused like them: {}",
        refused.join(", ")
    );
}

const READABLE: [&str; 6] = [
    "lo-portrait.pdf",
    "lo-landscape.pdf",
    "pypdf-mixed.pdf",
    "xref-stream.pdf",
    "incremental.pdf",
    "bad-offsets.pdf",
];

fn sources() -> Vec<Vec<u8>> {
    READABLE.iter().map(|f| read(f)).collect()
}

fn plan(text: &str) -> Vec<Pick> {
    // fixture-index:page@turn, 0-based fixture index, 1-based page
    text.split(',')
        .map(|it| {
            let (fp, r) = it.split_once('@').unwrap_or((it, "0"));
            let (f, p) = fp.split_once(':').unwrap();
            Pick {
                file: f.parse().unwrap(),
                page: p.parse::<usize>().unwrap() - 1,
                rotate: r.parse().unwrap(),
            }
        })
        .collect()
}

fn cards(picks: &[Pick]) -> String {
    picks
        .iter()
        .map(|p| format!("{}:{}@{}", READABLE[p.file], p.page + 1, p.rotate))
        .collect::<Vec<_>>()
        .join(",")
}

struct Dump(Option<PathBuf>, String);
impl Dump {
    fn new() -> Self {
        let d = std::env::var_os("PDFMERGE_DUMP").map(PathBuf::from);
        if let Some(d) = &d {
            std::fs::create_dir_all(d).unwrap();
        }
        Dump(d, String::new())
    }
    fn put(&mut self, name: &str, data: &[u8], picks: Option<&[Pick]>) {
        if let Some(d) = &self.0 {
            std::fs::write(d.join(name), data).unwrap();
            if let Some(p) = picks {
                let _ = writeln!(self.1, "{name}\t{}", cards(p));
            }
        }
    }
}
impl Drop for Dump {
    fn drop(&mut self) {
        if let Some(d) = &self.0 {
            std::fs::write(d.join("manifest.tsv"), &self.1).unwrap();
        }
    }
}

fn check_output(pdf: &[u8], files: &[Vec<u8>], picks: &[Pick], what: &str) {
    let out = Doc::open(pdf).unwrap_or_else(|e| panic!("{what}: output does not reopen: {e}"));
    assert!(!out.recovered(), "{what}: output needed recovery");
    assert_eq!(out.page_count(), picks.len(), "{what}: page count");
    for (i, p) in picks.iter().enumerate() {
        let src = Doc::open(&files[p.file]).unwrap().page_info(p.page);
        let got = out.page_info(i);
        assert_eq!(
            i64::from(got.rotate),
            (i64::from(src.rotate) + i64::from(p.rotate)).rem_euclid(360),
            "{what} page {}: turn",
            i + 1
        );
        assert!(
            close(&got.media_box, &src.media_box),
            "{what} page {}: media box",
            i + 1
        );
        assert!(
            close(&got.crop_box, &src.crop_box),
            "{what} page {}: crop box",
            i + 1
        );
    }
}

#[test]
fn merges_and_splits() {
    let files = sources();
    let refs: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    let mut dump = Dump::new();
    let all = pdfmerge::all_pages(&refs).unwrap();
    let plans: Vec<(&str, Vec<Pick>)> = vec![
        ("merge-all.pdf", all.clone()),
        (
            "merge-picks.pdf",
            plan("0:3,2:1@90,0:1,3:2@-90,4:2,2:3@180,0:3,1:2,1:1,5:2@270,3:1@90,2:4@-180"),
        ),
        ("merge-reversed.pdf", all.iter().rev().copied().collect()),
        ("merge-one.pdf", plan("2:5@90")),
    ];
    let mut n = 0;
    for (name, picks) in &plans {
        let a = merge(&refs, picks).unwrap();
        let b = merge(&refs, picks).unwrap();
        assert_eq!(a, b, "{name}: not deterministic");
        check_output(&a, &files, picks, name);
        // the output is itself a good input: merge it again whole
        let again = merge(
            &[&a],
            &(0..picks.len())
                .map(|page| Pick {
                    file: 0,
                    page,
                    rotate: 0,
                })
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let d = Doc::open(&again).unwrap();
        assert_eq!(d.page_count(), picks.len());
        dump.put(name, &a, Some(picks));
        n += 1;
    }
    // splits: every page of the merge-all card list, three ways, plus single-file splits for pdfseparate
    let mut parts_total = 0;
    for (tag, how) in [
        ("every3", SplitBy::Every(3)),
        (
            "ranges",
            SplitBy::Ranges("1-3, 18-16, 5, 7~9, 4, 10-".into()),
        ),
        ("single", SplitBy::Single),
    ] {
        let parts = split(&refs, &all, &how, "모두").unwrap();
        let want = split_parts(all.len(), &how).unwrap();
        assert_eq!(parts.len(), want.len());
        for (k, part) in parts.iter().enumerate() {
            let picks: Vec<Pick> = part.positions.iter().map(|&p| all[p - 1]).collect();
            check_output(&part.pdf, &files, &picks, &part.name);
            dump.put(
                &format!("split-{tag}-{:02}.pdf", k + 1),
                &part.pdf,
                Some(&picks),
            );
        }
        let zip = zip_parts(&parts, Some(1_765_000_000));
        let arc = zipkit::read::Archive::open(&zip[..]).unwrap();
        assert_eq!(arc.entries.len(), parts.len());
        for (e, p) in arc.entries.iter().zip(&parts) {
            assert_eq!(e.name, p.name.as_bytes());
            assert_eq!(arc.extract(&zip[..], e, usize::MAX).unwrap(), p.pdf);
        }
        parts_total += parts.len();
    }
    for (i, f) in READABLE.iter().enumerate() {
        let picks = pdfmerge::all_pages(&[&files[i]]).unwrap();
        let parts = split(&[&files[i]], &picks, &SplitBy::Single, f).unwrap();
        for (k, part) in parts.iter().enumerate() {
            let p: Vec<Pick> = vec![Pick {
                file: i,
                page: k,
                rotate: 0,
            }];
            dump.put(
                &format!("separate-{}-{}.pdf", f.trim_end_matches(".pdf"), k + 1),
                &part.pdf,
                Some(&p),
            );
        }
        parts_total += parts.len();
    }
    // names a person sees in the ZIP
    let parts = split(
        &[&files[2]],
        &pdfmerge::all_pages(&[&files[2]]).unwrap(),
        &SplitBy::Ranges("1-2, 3, 5-4, 3".into()),
        "계약서.pdf",
    )
    .unwrap();
    let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "계약서 (1-2쪽).pdf",
            "계약서 (3쪽).pdf",
            "계약서 (5-4쪽).pdf",
            "계약서 (3쪽) (2).pdf"
        ]
    );
    println!(
        "merges: {n} card lists (18 pages from 6 files, picks with turns, reversed, one page) reopen with the right pages, turns and boxes, byte-identical twice; splits: {parts_total} parts, ZIP members = parts"
    );
}

#[test]
fn page_lists() {
    let g = |s: &str, n: usize| parse_ranges(s, n);
    assert_eq!(
        g("1-3, 5, 8-", 9).unwrap(),
        vec![vec![0, 1, 2], vec![4], vec![7, 8]]
    );
    assert_eq!(g("5-3", 9).unwrap(), vec![vec![4, 3, 2]]);
    assert_eq!(g("-2", 9).unwrap(), vec![vec![0, 1]]);
    assert_eq!(g("1~3，５", 9).unwrap(), vec![vec![0, 1, 2], vec![4]]);
    assert_eq!(g("2쪽, 4-5쪽", 9).unwrap(), vec![vec![1], vec![3, 4]]);
    assert_eq!(g("1 3 5", 9).unwrap(), vec![vec![0], vec![2], vec![4]]);
    assert_eq!(g("3–4", 9).unwrap(), vec![vec![2, 3]]);
    assert_eq!(g(" , 2 ,, ", 9).unwrap(), vec![vec![1]]);
    assert_eq!(g("10", 9), Err(RangeError::Past(10, 9)));
    assert_eq!(g("10-", 9), Err(RangeError::Past(10, 9)));
    assert_eq!(g("0-2", 9), Err(RangeError::Zero));
    assert_eq!(g("1-2-3", 9), Err(RangeError::Syntax("1-2-3".into())));
    assert_eq!(g("a", 9), Err(RangeError::Syntax("a".into())));
    assert_eq!(g("99999999999999999999999", 9).unwrap_err().code(), "past");
    assert_eq!(select("", 3).unwrap(), vec![0, 1, 2]);
    assert_eq!(select(" ", 3).unwrap(), vec![0, 1, 2]);
    assert_eq!(select("3, 1", 3).unwrap(), vec![2, 0]);
    assert_eq!(
        split_parts(7, &SplitBy::Every(3)).unwrap(),
        vec![vec![0, 1, 2], vec![3, 4, 5], vec![6]]
    );
    assert_eq!(
        split_parts(2, &SplitBy::Single).unwrap(),
        vec![vec![0], vec![1]]
    );
    assert!(split_parts(2, &SplitBy::Ranges("".into())).is_err());
    assert!(split_parts(2, &SplitBy::Every(0)).is_err());
    assert_eq!(
        pdfmerge::clean_base("C:\\문서\\계약서: 최종?.PDF"),
        "계약서_ 최종_"
    );
    assert_eq!(pdfmerge::clean_base(".pdf"), ".pdf");
    assert_eq!(pdfmerge::clean_base("..."), "문서");
    println!(
        "page lists: 23 cases (dashes, ~, full-width digits, 쪽, backwards, open ends, errors)"
    );
}

#[test]
fn options_json() {
    use pdfmerge::json::options;
    let o = options(r#"{"picks":[[0,2,90],[1,0,-90]],"split":"ranges","ranges":"1-3, 4-","base":"계약서 \"최종\"","names":["a.pdf","b\u00e9.pdf"],"mtime":1765000000}"#).unwrap();
    assert_eq!(
        o.picks.unwrap(),
        vec![
            Pick {
                file: 0,
                page: 2,
                rotate: 90
            },
            Pick {
                file: 1,
                page: 0,
                rotate: -90
            }
        ]
    );
    assert_eq!(o.split, Some(SplitBy::Ranges("1-3, 4-".into())));
    assert_eq!(o.base.as_deref(), Some("계약서 \"최종\""));
    assert_eq!(o.names, vec!["a.pdf", "bé.pdf"]);
    assert_eq!(o.mtime, Some(1_765_000_000));
    assert_eq!(
        options(r#"{"split":"every","n":2}"#).unwrap().split,
        Some(SplitBy::Every(2))
    );
    assert!(options(r#"{"split":"every","n":0}"#).is_err());
    assert!(options(r#"{"picks":[[0,-1,0]]}"#).is_err());
    assert!(options(r#"{"picks":[[0,1]]}"#).is_err());
    assert!(options("{").is_err());
    assert_eq!(options("").unwrap(), Default::default());
}

#[test]
fn errors_name_the_file() {
    let files = [
        read("lo-portrait.pdf"),
        read("encrypted.pdf"),
        read("truncated.pdf"),
        read("not-a-pdf.pdf"),
    ];
    let refs: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
    for (k, code) in [(1, "encrypted"), (2, "damaged"), (3, "not-pdf")] {
        let e = merge(
            &refs,
            &[
                Pick {
                    file: 0,
                    page: 0,
                    rotate: 0,
                },
                Pick {
                    file: k,
                    page: 0,
                    rotate: 0,
                },
            ],
        )
        .unwrap_err();
        assert_eq!(e.code(), code);
        assert!(matches!(e, pdfmerge::Error::Pdf { file, .. } if file == k));
    }
    // a file no card uses is not even opened
    assert!(
        merge(
            &refs,
            &[Pick {
                file: 0,
                page: 1,
                rotate: 0
            }]
        )
        .is_ok()
    );
    assert!(
        merge(
            &refs,
            &[Pick {
                file: 0,
                page: 3,
                rotate: 0
            }]
        )
        .is_err()
    );
    assert!(
        merge(
            &refs,
            &[Pick {
                file: 0,
                page: 0,
                rotate: 45
            }]
        )
        .is_err()
    );
    assert!(merge(&refs, &[]).is_err());
}

// ------------------------------------------------------------------ robustness

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn mutate(r: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut b = src.to_vec();
    for _ in 0..1 + r.below(4) {
        if b.is_empty() {
            break;
        }
        let at = r.below(b.len());
        match r.below(7) {
            0 => b[at] ^= 1 << r.below(8),
            1 => b.truncate(at),
            2 => {
                // change a digit: offsets, lengths, object numbers
                if let Some(i) = (at..b.len()).find(|&i| b[i].is_ascii_digit()) {
                    b[i] = b'0' + r.below(10) as u8;
                }
            }
            3 => {
                let n = r.below(64).min(b.len() - at);
                b.drain(at..at + n);
            }
            4 => {
                let tok: &[u8] = [
                    &b"<<"[..],
                    b">>",
                    b"[",
                    b"]",
                    b"(",
                    b")",
                    b" R ",
                    b"obj",
                    b"endobj",
                    b"stream\n",
                    b"endstream",
                    b"xref",
                    b"trailer",
                    b"/Kids",
                    b"/Parent",
                    b" 0 ",
                    b"999999999",
                ][r.below(17)];
                b.splice(at..at, tok.iter().copied());
            }
            5 => {
                // splice a piece of the file into another place
                let from = r.below(b.len());
                let n = r.below(256).min(b.len() - from);
                let piece = b[from..from + n].to_vec();
                b.splice(at..at, piece);
            }
            _ => {
                let n = r.below(32).min(b.len() - at);
                for x in &mut b[at..at + n] {
                    *x = r.next() as u8;
                }
            }
        }
    }
    b
}

#[test]
fn hostile_inputs_never_panic() {
    let srcs: Vec<Vec<u8>> = READABLE.iter().map(|f| read(f)).collect();
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let n = std::env::var("PDFMERGE_FUZZ")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(30_000usize);
    let mut opened = 0;
    let t = std::time::Instant::now();
    for i in 0..n {
        let src = &srcs[i % srcs.len()];
        let m = mutate(&mut r, src);
        let res = std::panic::catch_unwind(|| {
            let Ok(d) = Doc::open(&m) else { return false };
            let picks: Vec<(usize, usize, i32)> =
                (0..d.page_count().min(50)).map(|p| (0, p, 90)).collect();
            let out = engine::assemble(std::slice::from_ref(&d), &picks)
                .expect("assemble an opened file");
            let back = Doc::open(&out).expect("our own output reopens");
            assert_eq!(back.page_count(), picks.len());
            true
        });
        match res {
            Ok(o) => opened += o as usize,
            Err(_) => {
                std::fs::write("/tmp/pdfmerge-crash.pdf", &m).unwrap();
                panic!("mutant {i} panicked (written to /tmp/pdfmerge-crash.pdf)");
            }
        }
    }
    // hand-made traps
    let cyc = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[2 0 R 3 0 R]/Count 2>>endobj\n3 0 obj<</Type/Pages/Kids[2 0 R]/Parent 2 0 R>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF";
    assert!(
        Doc::open(cyc).is_err(),
        "a page tree that is only a cycle has no pages"
    );
    let deep = [
        &b"%PDF-1.4\n1 0 obj\n"[..],
        &vec![b'['; 100_000],
        b"\nendobj\ntrailer<</Root 1 0 R>>",
    ]
    .concat();
    assert!(Doc::open(&deep).is_err());
    let selfref = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/Resources 4 0 R/MediaBox 5 0 R>>endobj\n4 0 obj<</X 4 0 R/Y 3 0 R>>endobj\n5 0 obj 5 0 R endobj\ntrailer<</Root 1 0 R>>\n%%EOF";
    let d = Doc::open(selfref).unwrap();
    assert_eq!(d.page_info(0).media_box, [0.0, 0.0, 612.0, 792.0]);
    let out = engine::assemble(&[d], &[(0, 0, 0), (0, 0, 90)]).unwrap();
    assert_eq!(Doc::open(&out).unwrap().page_count(), 2);
    // a compressed object stream that inflates past the limit
    let zeros = vec![0u8; 70 << 20];
    let mut z = vec![0x78, 0x9c];
    z.extend(zipkit::deflate::deflate(&zeros, 6));
    let mut bomb =
        b"%PDF-1.5\n1 0 obj<</Type/ObjStm/N 1/First 4/Filter/FlateDecode/Length ".to_vec();
    bomb.extend(format!("{}>>stream\n", z.len()).as_bytes());
    bomb.extend(&z);
    bomb.extend(b"\nendstream endobj\n2 0 obj<</Type/XRef/Size 3/W[1 1 1]/Root 3 0 R/Length 0>>stream\n\nendstream endobj\nstartxref\n0\n%%EOF");
    assert!(Doc::open(&bomb).is_err());
    println!(
        "pdfmerge robustness: {n} mutated fixtures in {:.1} s, {opened} still opened and every one wrote a file that reopens; cycles, 100,000-deep nesting, self-references and a 70 MB object-stream bomb refused or bounded; 0 panics",
        t.elapsed().as_secs_f64()
    );
}
