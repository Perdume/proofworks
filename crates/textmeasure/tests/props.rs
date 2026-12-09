//! Properties that hold for every string: counts agree with the standard
//! library, clusters tile the text, `fit` returns the longest fitting prefix,
//! `scan` exemptions, names.

use textmeasure::{
    Kind, Options, Unit, compat, fit, grapheme_boundaries, grapheme_count, graphemes, hidden_tag_text, kind_of, length,
    measure, name, scan, width,
};

fn corpus() -> Vec<String> {
    let path = format!("{}/tests/data/corpus.txt", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|l| l.split(' ').map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap()).collect())
        .collect()
}

const O: Options = Options { ambiguous_wide: false };

#[test]
fn counts_match_std() {
    for s in corpus() {
        let m = measure(&s, &O);
        assert_eq!(m.utf8, s.len());
        assert_eq!(m.utf16, s.encode_utf16().count());
        assert_eq!(m.code_points, s.chars().count());
        assert_eq!(m.graphemes, graphemes(&s).count());
        assert_eq!(m.width, width(&s, &O));
        for u in Unit::ALL {
            assert_eq!(m.get(u), length(&s, u, &O), "{u:?} {s:?}");
        }
    }
}

#[test]
fn clusters_tile_the_text() {
    for s in corpus() {
        let parts: Vec<&str> = graphemes(&s).collect();
        assert_eq!(parts.concat(), s);
        assert!(parts.iter().all(|p| !p.is_empty()));
        let b = grapheme_boundaries(&s);
        assert_eq!(b.len(), parts.len() + 1);
        let mut at = 0;
        for (i, p) in parts.iter().enumerate() {
            assert_eq!(b[i], at);
            at += p.len();
        }
        assert_eq!(*b.last().unwrap(), s.len());
        assert_eq!(grapheme_count(&s), parts.len());
    }
    assert_eq!(grapheme_boundaries(""), [0]);
    assert_eq!(graphemes("").count(), 0);
}

#[test]
fn width_never_negative_and_compat_marks_controls() {
    for s in corpus() {
        let has_control = s.chars().any(|c| (1..0x20).contains(&(c as u32)) || (0x7F..0xA0).contains(&(c as u32)));
        match width(&s, &O) {
            None => assert!(has_control),
            Some(_) => assert!(!has_control),
        }
        if has_control {
            assert!(compat::wcswidth(&s, &O) == -1 || s.contains('\u{200D}'), "{s:?}");
        }
    }
}

/// Brute force: the length of every grapheme-boundary prefix.
fn prefix_lengths(s: &str, unit: Unit) -> Vec<(usize, Option<usize>)> {
    grapheme_boundaries(s).into_iter().map(|b| (b, length(&s[..b], unit, &O))).collect()
}

#[test]
fn fit_is_the_longest_prefix_before_the_first_overflow() {
    let strings = corpus();
    for (k, s) in strings.iter().enumerate().step_by(3) {
        for unit in Unit::ALL {
            let pre = prefix_lengths(s, unit);
            for limit in [0, 1, 2, 3, 5, 8, 13, k % 40] {
                let f = fit(s, unit, limit, &O);
                // Expected: walk boundaries until the first that is over the limit
                // or unmeasurable.
                let mut want = (0, 0);
                let mut complete = true;
                for &(b, len) in &pre[1..] {
                    match len {
                        Some(n) if n <= limit => want = (b, n),
                        _ => {
                            complete = false;
                            break;
                        }
                    }
                }
                assert_eq!((f.end, f.length, f.complete), (want.0, want.1, complete), "{unit:?} {limit} {s:?}");
            }
        }
    }
}

#[test]
fn fit_examples() {
    let s = "가나다👍🏽라";
    let f = fit(s, Unit::Utf8, 10, &O);
    assert_eq!(&s[..f.end], "가나다");
    let f = fit(s, Unit::Graphemes, 4, &O);
    assert_eq!(&s[..f.end], "가나다👍🏽");
    let f = fit(s, Unit::Width, 7, &O);
    assert_eq!((&s[..f.end], f.length), ("가나다", 6));
    let f = fit("abc\tdef", Unit::Width, 10, &O);
    assert_eq!((f.end, f.stopped_at_control, f.complete), (3, true, false));
    let f = fit("abc", Unit::Utf16, 3, &O);
    assert!(f.complete);
    // Hangul jamo and conjuncts stay whole.
    let s = "\u{1100}\u{1161}\u{11A8}x";
    assert_eq!(fit(s, Unit::CodePoints, 2, &O).end, 0);
    assert_eq!(fit(s, Unit::CodePoints, 3, &O).end, 9);
}

#[test]
fn ambiguous_wide_only_changes_ambiguous() {
    let wide = Options { ambiguous_wide: true };
    assert_eq!(width("①②③", &O), Some(3));
    assert_eq!(width("①②③", &wide), Some(6));
    assert_eq!(width("abc가", &wide), Some(5));
}

#[test]
fn width_corrections() {
    // ZWJ after a letter or ideograph: wcwidth 0.8.3 drops the next character.
    assert_eq!(width("a\u{200D}b", &O), Some(2));
    assert_eq!(compat::wcswidth("a\u{200D}b", &O), 1);
    assert_eq!(width("一\u{200D}一", &O), Some(4));
    assert_eq!(compat::wcswidth("一\u{200D}一", &O), 2);
    // Emoji ZWJ sequences still make one two-cell cluster.
    assert_eq!(width("👩\u{200D}💻", &O), Some(2));
    assert_eq!(width("🏳\u{FE0F}\u{200D}🌈", &O), Some(2));
    // Repeated VS15 narrows once.
    assert_eq!(width("⌚\u{FE0E}\u{FE0E}\u{FE0E}", &O), Some(1));
    assert_eq!(compat::wcswidth("⌚\u{FE0E}\u{FE0E}\u{FE0E}", &O), -1);
    assert_eq!(compat::wcswidth("⌚\u{FE0E}\u{FE0E}\u{FE0E}\u{FE0E}", &O), -2);
    // A regional indicator after a ZWJ is not swallowed.
    assert_eq!(width("🇰\u{200D}🇷🇰", &O), Some(4));
    assert_eq!(compat::wcswidth("🇰\u{200D}🇷🇰", &O), 2);
}

#[test]
fn scan_exempts_emoji_parts_only() {
    for s in ["👨‍👩‍👧", "🏳️‍🌈", "❤️", "#️⃣", "⌚︎", "🏴󠁧󠁢󠁥󠁮󠁧󠁿", "🏴󠁧󠁢󠁳󠁣󠁴󠁿", "👍🏽", "🇰🇷", "a b", "탭\t줄\n바꿈\r\n"]
    {
        assert!(scan(s).is_empty(), "{s:?}: {:?}", scan(s));
    }
    let k = |s: &str| scan(s).iter().map(|f| (f.ch, f.kind)).collect::<Vec<_>>();
    assert_eq!(k("a\u{200D}b"), [('\u{200D}', Kind::Invisible)]);
    assert_eq!(k("👨\u{200D}"), [('\u{200D}', Kind::Invisible)]);
    assert_eq!(k("a\u{FE0F}"), [('\u{FE0F}', Kind::VariationSelector)]);
    assert_eq!(k("\u{202E}x\u{2066}"), [('\u{202E}', Kind::Bidi), ('\u{2066}', Kind::Bidi)]);
    assert_eq!(k("\u{3164}"), [('\u{3164}', Kind::Invisible)]);
    assert_eq!(
        k("\u{00AD}\u{FEFF}\u{2060}"),
        [('\u{AD}', Kind::Invisible), ('\u{FEFF}', Kind::Invisible), ('\u{2060}', Kind::Invisible)]
    );
    assert_eq!(k("\u{1B}[0m"), [('\u{1B}', Kind::Control)]);
    assert_eq!(
        k("\u{A0}\u{3000}\u{2028}"),
        [('\u{A0}', Kind::Space), ('\u{3000}', Kind::Space), ('\u{2028}', Kind::Space)]
    );
    assert_eq!(
        k("\u{E000}\u{FDD0}\u{50000}"),
        [('\u{E000}', Kind::PrivateUse), ('\u{FDD0}', Kind::Noncharacter), ('\u{50000}', Kind::Unassigned)]
    );
    // A black flag followed by a long tag run hides text; it is not a flag.
    let smuggled =
        "🏴\u{E0069}\u{E0067}\u{E006E}\u{E006F}\u{E0072}\u{E0065}\u{E0020}\u{E0061}\u{E006C}\u{E006C}\u{E007F}";
    assert_eq!(hidden_tag_text(smuggled).as_deref(), Some("ignore all"));
    assert!(hidden_tag_text("🏴󠁧󠁢󠁥󠁮󠁧󠁿").is_none());
}

#[test]
fn scan_offsets() {
    let s = "가👍\u{200B}x";
    let f = scan(s);
    assert_eq!(f.len(), 1);
    assert_eq!((f[0].byte, f[0].index, f[0].utf16), (7, 2, 3));
    assert_eq!(&s[f[0].byte..f[0].byte + 3], "\u{200B}");
}

#[test]
fn names() {
    assert_eq!(name('\u{202E}').as_deref(), Some("RIGHT-TO-LEFT OVERRIDE"));
    assert_eq!(name('\u{0}').as_deref(), Some("NUL"));
    assert_eq!(name('\u{1B}').as_deref(), Some("ESC"));
    assert_eq!(name('\u{85}').as_deref(), Some("NEL"));
    assert_eq!(name('\u{3164}').as_deref(), Some("HANGUL FILLER"));
    assert_eq!(name('\u{E0100}').as_deref(), Some("VARIATION SELECTOR-17"));
    assert_eq!(name('\u{E01EF}').as_deref(), Some("VARIATION SELECTOR-256"));
    assert_eq!(name('\u{E0020}').as_deref(), Some("TAG SPACE"));
    assert_eq!(name('\u{E007F}').as_deref(), Some("CANCEL TAG"));
    assert_eq!(name('A').as_deref(), Some("LATIN CAPITAL LETTER A"));
    assert_eq!(name('가'), None);
    // Every character scan can report by itself has a name, except unassigned,
    // private use and noncharacters (which have none in Unicode).
    for cp in 0..0x110000u32 {
        let Some(c) = char::from_u32(cp) else { continue };
        if let Some(k) = kind_of(c) {
            let assigned = !matches!(k, Kind::Unassigned | Kind::PrivateUse | Kind::Noncharacter);
            // Default_Ignorable_Code_Point reserves unassigned ranges too.
            let di_unassigned = (0xE0000..=0xE0FFF).contains(&cp) || cp == 0x2065 || (0xFFF0..=0xFFF8).contains(&cp);
            if assigned && !di_unassigned {
                assert!(name(c).is_some(), "U+{cp:04X} ({k:?}) has no name");
            }
        }
    }
}

#[test]
fn unicode_version() {
    assert_eq!(textmeasure::UNICODE_VERSION, (17, 0, 0));
}
