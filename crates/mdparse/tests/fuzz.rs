//! No input panics, and every output keeps its invariants. Deterministic (fixed seeds):
//! random strings over the Markdown syntax alphabet, and mutations of every specification
//! example, each parsed with random option sets and rendered every way.
mod common;
use common::*;
use mdparse::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn bit(&mut self) -> bool {
        self.next() & 1 == 1
    }
}

const PIECES: &[&str] = &[
    "*",
    "**",
    "_",
    "__",
    "~",
    "~~",
    "`",
    "```",
    "~~~",
    "[",
    "]",
    "(",
    ")",
    "![",
    "<",
    ">",
    "!",
    "&",
    "&amp;",
    "&#",
    "&#x",
    ";",
    "\\",
    "\n",
    "\n\n",
    "\r",
    "\r\n",
    "\t",
    " ",
    "  ",
    "    ",
    "\u{0B}",
    "\u{0C}",
    "\0",
    "#",
    "##",
    "-",
    "---",
    "+",
    "=",
    "==",
    "1.",
    "1)",
    "99999999999.",
    "|",
    "|-|",
    ":-:",
    "$",
    "$$",
    "\\(",
    "\\)",
    "\\[",
    "\\]",
    "^",
    "[^",
    "]:",
    "\"",
    "'",
    "a",
    "b",
    "www.",
    "http://",
    "https://a.b",
    "ftp://",
    "@",
    "mailto:",
    "xmpp:",
    ".com",
    "<div>",
    "</div>",
    "<!--",
    "-->",
    "<?",
    "?>",
    "<![CDATA[",
    "]]>",
    "<!X",
    "<a href='x'>",
    "<script>",
    "</script>",
    "<br>",
    "<pre>",
    "[ ]",
    "[x]",
    "- [ ] ",
    "> ",
    ">",
    "강조",
    "**굵게**는",
    "www.a.kr",
    "https://a.kr/",
    ")에서",
    "~",
    "1~3학년",
    "\"인용\"",
    "。",
    "（",
    "😀",
    "\u{FE0F}",
    "\u{E0100}",
    "葛",
    "€",
    "\u{301}",
    "é",
    "ẞ",
    "\u{FFFD}",
    "javascript:",
    "data:image/png,",
];

fn random_options(r: &mut Rng) -> Options {
    let raw = match r.below(3) {
        0 => RawHtml::Pass,
        1 => RawHtml::Omit,
        _ => RawHtml::Escape,
    };
    Options {
        tables: r.bit(),
        strikethrough: r.bit(),
        strikethrough_double_tilde: r.bit(),
        autolinks: r.bit(),
        cjk_autolinks: r.bit(),
        tasklists: r.bit(),
        footnotes: r.bit(),
        math: r.bit(),
        cjk_friendly: r.bit(),
        tagfilter: r.bit(),
        gfm_strong: r.bit(),
        raw_html: raw,
    }
}

fn check(md: &str, o: &Options) {
    let doc = parse(md, o);
    // Ids are in document order and the tree is consistent.
    let mut n = 0;
    for ev in doc.walk() {
        if let Event::Enter(id) = ev {
            assert_eq!(id.index(), n);
            n += 1;
            if let Some(p) = doc.parent(id) {
                assert!(p < id);
                if doc.kind(id).is_block() {
                    assert!(doc.kind(p).is_block(), "block {:?} inside {:?} in {md:?}", doc.kind(id), doc.kind(p));
                }
            }
            match doc.kind(id) {
                NodeKind::Paragraph | NodeKind::Heading(_) | NodeKind::TableCell(_) => {
                    for c in doc.children(id) {
                        assert!(!doc.kind(c).is_block(), "block in inline container in {md:?}");
                    }
                    let _ = runs(&doc, id);
                }
                NodeKind::Text(t) => assert!(!t.is_empty(), "empty text node in {md:?}"),
                NodeKind::FootnoteReference(r) => assert!(r.number > 0 && r.index > 0),
                _ => {}
            }
        }
    }
    assert_eq!(n, doc.len());
    let html = to_html(&doc, o);
    assert_eq!(html.is_empty(), doc.first_child(doc.root()).is_none() || html.is_empty());
    if o.raw_html != RawHtml::Pass {
        assert!(!html.contains("<script"), "script tag in safe output for {md:?}");
        assert!(!html.contains("href=\"javascript"), "javascript url in safe output for {md:?}");
    }
    let j = to_json(&doc);
    assert!(j.ends_with("}\n"));
}

#[test]
fn random_inputs_do_not_panic() {
    let mut r = Rng(0x6d64_7061_7273_6501);
    let mut bytes = 0usize;
    let cases = 400_000;
    for _ in 0..cases {
        let len = 1 + r.below(40);
        let mut s = String::new();
        for _ in 0..len {
            s.push_str(PIECES[r.below(PIECES.len())]);
        }
        bytes += s.len();
        let o = match r.below(4) {
            0 => Options::commonmark(),
            1 => Options::gfm(),
            2 => Options::ai(),
            _ => random_options(&mut r),
        };
        check(&s, &o);
    }
    println!("fuzz: {cases} random inputs ({:.1} MB) parsed and rendered without panic", bytes as f64 / 1e6);
}

#[test]
fn mutated_spec_examples_do_not_panic() {
    let mut r = Rng(0x6d64_7061_7273_6502);
    let mut corpus: Vec<String> = commonmark_examples().into_iter().map(|e| e.markdown).collect();
    for f in ["gfm-spec.txt", "gfm-extensions.txt", "gfm-regression.txt"] {
        corpus.extend(spec_txt(&read(f)).into_iter().map(|e| e.markdown));
    }
    let mut n = 0;
    for _ in 0..40 {
        for base in &corpus {
            let mut b: Vec<char> = base.chars().collect();
            for _ in 0..1 + r.below(4) {
                if b.is_empty() {
                    b.push('a');
                }
                let i = r.below(b.len());
                match r.below(4) {
                    0 => {
                        b.remove(i);
                    }
                    1 => b.splice(i..i, PIECES[r.below(PIECES.len())].chars()).for_each(drop),
                    2 => {
                        let j = (i + 1 + r.below(8)).min(b.len());
                        let dup: Vec<char> = b[i..j].to_vec();
                        b.splice(j..j, dup).for_each(drop);
                    }
                    _ => {
                        let j = r.below(b.len());
                        b.swap(i, j);
                    }
                }
            }
            let s: String = b.into_iter().collect();
            check(&s, &random_options(&mut r));
            n += 1;
        }
    }
    println!("fuzz: {n} mutated specification examples without panic");
}

#[test]
fn every_prefix_of_examples() {
    // Truncation at every character boundary of every CommonMark example.
    let o = Options { footnotes: true, math: true, cjk_friendly: true, ..Options::gfm() };
    let mut n = 0;
    for e in commonmark_examples() {
        for (i, _) in e.markdown.char_indices() {
            check(&e.markdown[..i], &o);
            n += 1;
        }
    }
    println!("fuzz: {n} prefixes of CommonMark examples without panic");
}
