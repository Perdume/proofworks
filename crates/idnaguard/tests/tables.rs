//! Exhaustive equivalence of the compiled tables with the official data files:
//! every one of the 1,114,112 code points.
use idnaguard::idna2008::{self, Category};
use idnaguard::uts46::{self, Status};

fn ranges(text: &str) -> impl Iterator<Item = (u32, u32, Vec<&str>)> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split(';').map(|x| x.trim()).collect();
            let (a, b) = match f[0].split_once("..") {
                Some((a, b)) => (
                    u32::from_str_radix(a, 16).unwrap(),
                    u32::from_str_radix(b, 16).unwrap(),
                ),
                None => {
                    let v = u32::from_str_radix(f[0], 16).unwrap();
                    (v, v)
                }
            };
            (a, b, f[1..].to_vec())
        })
}

fn hexstr(s: &str) -> String {
    s.split_whitespace()
        .map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap())
        .collect()
}

#[test]
fn uts46_mapping_table_is_exactly_idna_mapping_table_txt() {
    let text = include_str!("data/IdnaMappingTable.txt");
    let mut covered = 0u32;
    let mut next = 0u32;
    for (a, b, f) in ranges(text) {
        assert_eq!(a, next, "gap before {a:X}");
        next = b + 1;
        let mapping = f.get(1).map(|m| hexstr(m)).unwrap_or_default();
        for cp in a..=b {
            let Some(c) = char::from_u32(cp) else {
                continue;
            };
            let got = uts46::status(c);
            let ok = match (f[0], got) {
                ("valid", Status::Valid) => true,
                ("ignored", Status::Ignored) => true,
                ("disallowed", Status::Disallowed) => true,
                ("mapped", Status::Mapped(s)) => s == mapping,
                ("mapped", Status::MappedChar(m)) => mapping.chars().eq([m]),
                ("deviation", Status::Deviation(s)) => s == mapping,
                _ => false,
            };
            assert!(
                ok,
                "U+{cp:04X}: file says {} {:?}, table gives {got:?}",
                f[0], mapping
            );
            covered += 1;
        }
    }
    assert_eq!(next, 0x110000);
    assert_eq!(covered, 0x110000 - 0x800, "every scalar value checked");
}

#[test]
fn idna2008_category_is_exactly_idna2008_txt() {
    let text = include_str!("data/Idna2008.txt");
    // @missing: 0000..10FFFF; UNASSIGNED
    let mut expect = vec![Category::Unassigned; 0x110000];
    for (a, b, f) in ranges(text) {
        let k = match f[0] {
            "PVALID" => Category::Pvalid,
            "CONTEXTJ" => Category::ContextJ,
            "CONTEXTO" => Category::ContextO,
            "DISALLOWED" => Category::Disallowed,
            "UNASSIGNED" => Category::Unassigned,
            x => panic!("unknown category {x}"),
        };
        for cp in a..=b {
            expect[cp as usize] = k;
        }
    }
    let mut n = 0;
    for cp in 0..0x110000u32 {
        if let Some(c) = char::from_u32(cp) {
            assert_eq!(idna2008::category(c), expect[cp as usize], "U+{cp:04X}");
            n += 1;
        }
    }
    assert_eq!(n, 0x110000 - 0x800);
}

#[test]
fn ascii_fast_paths_agree_with_tables() {
    use idnaguard::props::bidi_class;
    // bidi fast path for ASCII vs. the generated table (reached for U+0080+ only otherwise)
    let expect = |c: char| match c {
        '\0'..='\u{8}' | '\u{E}'..='\u{1B}' | '\u{7F}' => "BN",
        '\t' | '\u{B}' | '\u{1F}' => "S",
        '\n' | '\r' | '\u{1C}'..='\u{1E}' => "B",
        '\u{C}' | ' ' => "WS",
        '#' | '$' | '%' => "ET",
        '+' | '-' => "ES",
        ',' | '.' | '/' | ':' => "CS",
        '0'..='9' => "EN",
        'a'..='z' | 'A'..='Z' => "L",
        _ => "ON",
    };
    for cp in 0..0x80u32 {
        let c = char::from_u32(cp).unwrap();
        assert_eq!(format!("{:?}", bidi_class(c)), expect(c), "U+{cp:04X}");
    }
}

#[test]
fn bidi_prefilter_is_exact() {
    use idnaguard::props::{BidiClass, bidi_class};
    use idnaguard::rules::is_bidi_char;
    for cp in 0..0x110000u32 {
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        let want = matches!(bidi_class(c), BidiClass::R | BidiClass::AL | BidiClass::AN);
        assert_eq!(is_bidi_char(c), want, "U+{cp:04X}");
    }
}

#[test]
fn punycode_slice_and_iterator_encoders_agree() {
    let mut x: u64 = 0x2545F4914F6CDD1D;
    for _ in 0..50_000 {
        let n = (x % 20) as usize;
        let s: Vec<char> = (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                char::from_u32((x % 0x3000) as u32).unwrap_or('a')
            })
            .collect();
        let mut a = String::new();
        let mut b = String::new();
        idnaguard::punycode::encode_slice(&s, &mut a).unwrap();
        idnaguard::punycode::encode_into(s.iter().copied(), &mut b).unwrap();
        assert_eq!(a, b);
    }
}
