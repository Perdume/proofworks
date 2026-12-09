//! What answers from language models need: emphasis next to Korean (and Chinese, Japanese)
//! text, math kept verbatim, footnotes, `<br>` in tables, and the document model.
mod common;
use common::*;
use mdparse::*;

fn html(md: &str, o: &Options) -> String {
    markdown_to_html(md, o)
}

/// Every case of tests/data/cjk-oracle.json (28 picked sentences, 4,000 generated strings)
/// rendered by markdown-it 15.0.3 with and without markdown-it-cjk-friendly 3.0.0
/// (research/mdparse/oracle/cjk_oracle.mjs) must come out the same here, with
/// `cjk_friendly` on and off.
#[test]
fn cjk_emphasis_matches_markdown_it() {
    let j = json(&read("cjk-oracle.json"));
    let oracle = j.get("oracle").unwrap().str().to_string();
    let cases = j.get("cases").unwrap().arr();
    let strict_o = Options::commonmark();
    let cjk_o = Options { cjk_friendly: true, ..Options::commonmark() };
    let (mut s_ok, mut c_ok, mut differ) = (0, 0, 0);
    for c in cases {
        let md = c.get("md").unwrap().str();
        let s = c.get("strict").unwrap().str();
        let k = c.get("cjk").unwrap().str();
        if s != k {
            differ += 1;
        }
        let got_s = html(md, &strict_o);
        let got_k = html(md, &cjk_o);
        if got_s == s {
            s_ok += 1;
        } else if show_failures() {
            eprintln!("strict {md:?}\n  want {s:?}\n  got  {got_s:?}");
        }
        if got_k == k {
            c_ok += 1;
        } else if show_failures() {
            eprintln!("cjk {md:?}\n  want {k:?}\n  got  {got_k:?}");
        }
    }
    println!(
        "ai: CJK emphasis vs {oracle}: strict {s_ok}/{n}, cjk-friendly {c_ok}/{n} ({differ} cases where the two differ)",
        n = cases.len()
    );
    assert_eq!((s_ok, c_ok), (cases.len(), cases.len()));
    assert!(differ >= 80, "the generated cases should exercise the amendment");
}

#[test]
fn korean_bold_in_ai_preset() {
    let ai = Options::ai();
    let cm = Options::commonmark();
    // Plain case works everywhere; punctuation before the closing `**` needs the amendment.
    assert_eq!(html("**굵게**는", &cm), "<p><strong>굵게</strong>는</p>\n");
    assert_eq!(html("**\"인용\"**을", &cm), "<p>**&quot;인용&quot;**을</p>\n");
    assert_eq!(html("**\"인용\"**을", &ai), "<p><strong>&quot;인용&quot;</strong>을</p>\n");
    assert_eq!(html("**강조(괄호)**가", &ai), "<p><strong>강조(괄호)</strong>가</p>\n");
    assert_eq!(html("**참고:**아래", &ai), "<p><strong>참고:</strong>아래</p>\n");
    assert_eq!(html("결과는 **50%**였다.", &ai), "<p>결과는 <strong>50%</strong>였다.</p>\n");
    // Not CJK on either side: the amendment changes nothing.
    assert_eq!(html("a**\"b\"**c", &ai), "<p>a**&quot;b&quot;**c</p>\n");
}

#[test]
fn math_is_kept_verbatim() {
    let ai = Options::ai();
    assert_eq!(html("$a_1 * b_2 * c$", &ai), "<p><span class=\"math inline\">\\(a_1 * b_2 * c\\)</span></p>\n");
    // Prices are not math: a digit after the closing `$`, or a space inside the delimiters.
    assert_eq!(html("costs $5 and $10", &ai), "<p>costs $5 and $10</p>\n");
    assert_eq!(html("$ x $", &ai), "<p>$ x $</p>\n");
    assert_eq!(html("\\$x$", &ai), "<p>$x$</p>\n");
    assert_eq!(html("$$\\sum_{i=1}^n i$$", &ai), "<p><span class=\"math display\">\\[\\sum_{i=1}^n i\\]</span></p>\n");
    assert_eq!(
        html("\\(x^2\\) and \\[y\\]", &ai),
        "<p><span class=\"math inline\">\\(x^2\\)</span> and <span class=\"math display\">\\[y\\]</span></p>\n"
    );
    // Without the option `$` is text and `\(` an escaped parenthesis.
    assert_eq!(html("$a*b*c$ \\(x\\)", &Options::gfm()), "<p>$a<em>b</em>c$ (x)</p>\n");
    // Code spans win over math, math wins over emphasis and links.
    assert_eq!(
        html("`$x$` $[a](b)$", &ai),
        "<p><code>$x$</code> <span class=\"math inline\">\\([a](b)\\)</span></p>\n"
    );
    let doc = parse("$$\nE = mc^2\n$$", &ai);
    let m = doc.walk().find_map(|e| match e {
        Event::Enter(id) => match doc.kind(id) {
            NodeKind::Math(m) => Some(m.clone()),
            _ => None,
        },
        _ => None,
    });
    let m = m.expect("math node");
    assert!(m.display);
    assert_eq!(m.tex, "\nE = mc^2\n");
    assert_eq!(m.delimiter, MathDelimiter::DoubleDollar);
}

#[test]
fn footnotes() {
    let ai = Options::ai();
    let md = "First[^a], second[^b], first again[^a].\n\n[^b]: Bee.\n[^a]: Ay *one*.\n[^unused]: Never.\n";
    let doc = parse(md, &ai);
    let defs: Vec<_> = doc
        .children(doc.root())
        .filter_map(|c| match doc.kind(c) {
            NodeKind::FootnoteDefinition(f) => Some((f.label.clone(), f.number, f.references)),
            _ => None,
        })
        .collect();
    assert_eq!(defs, vec![("a".to_string(), 1, 2), ("b".to_string(), 2, 1)]);
    let refs: Vec<_> = doc
        .walk()
        .filter_map(|e| match e {
            Event::Enter(id) => match doc.kind(id) {
                NodeKind::FootnoteReference(r) => Some((r.label.clone(), r.number, r.index)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(refs, vec![("a".into(), 1, 1), ("b".into(), 2, 1), ("a".into(), 1, 2)]);
    let h = html(md, &ai);
    assert!(h.contains("<a href=\"#fn-a\" id=\"fnref-a-2\" data-footnote-ref>1</a>"), "{h}");
    assert!(!h.contains("Never"));
    // A reference without a definition stays text; so does everything with footnotes off.
    assert_eq!(html("x[^nope]", &ai), "<p>x[^nope]</p>\n");
    // (With footnotes off, `[^1]: y` is a link reference definition.)
    assert_eq!(html("x[^1]\n\n[^1]: y", &Options::gfm()), "<p>x<a href=\"y\">^1</a></p>\n");
    // Labels are matched case-insensitively, and keep entities and markup verbatim.
    let h = html("x[^Note&amp;1]\n\n[^note&amp;1]: y", &ai);
    assert!(h.contains("data-footnote-ref>1</a>"), "{h}");
}

#[test]
fn ai_preset_html_safety() {
    let ai = Options::ai();
    assert_eq!(html("a<br>b <span>c</span>", &ai), "<p>a<br />b &lt;span&gt;c&lt;/span&gt;</p>\n");
    assert_eq!(html("<script>alert(1)</script>", &ai), "<p>&lt;script&gt;alert(1)&lt;/script&gt;</p>\n");
    assert_eq!(html("[x](javascript:alert(1))", &ai), "<p><a href=\"\">x</a></p>\n");
    assert_eq!(
        html("![x](data:image/png;base64,AAAA)", &ai),
        "<p><img src=\"data:image/png;base64,AAAA\" alt=\"x\" /></p>\n"
    );
    let omit = Options { raw_html: RawHtml::Omit, ..Options::gfm() };
    assert_eq!(
        html("a <b>c</b>\n\n<div>\nd\n</div>", &omit),
        "<p>a <!-- raw HTML omitted -->c<!-- raw HTML omitted --></p>\n<!-- raw HTML omitted -->\n"
    );
    // GFM tag filter in pass-through mode.
    assert_eq!(html("<title>x</title> <b>y</b>", &Options::gfm()), "&lt;title>x&lt;/title> <b>y</b>\n");
    assert_eq!(html("a <iframe src=x> b", &Options::gfm()), "<p>a &lt;iframe src=x> b</p>\n");
}

#[test]
fn tables_with_br_and_runs() {
    let ai = Options::ai();
    let md = "| 항목 | 설명 |\n|:--|--:|\n| **굵게** | 첫 줄<br>둘째 줄 |\n| `code` | $x^2$ |\n";
    let doc = parse(md, &ai);
    let table = doc.first_child(doc.root()).unwrap();
    let NodeKind::Table(t) = doc.kind(table) else { panic!() };
    assert_eq!(t.alignments, vec![Align::Left, Align::Right]);
    let rows: Vec<_> = doc.children(table).collect();
    assert_eq!(rows.len(), 3);
    let cells: Vec<_> = doc.children(rows[1]).collect();
    let r0 = runs(&doc, cells[0]);
    assert_eq!((r0[0].text.as_str(), r0[0].strong), ("굵게", true));
    let r1 = runs(&doc, cells[1]);
    let kinds: Vec<_> = r1.iter().map(|r| (r.kind, r.text.as_str())).collect();
    assert_eq!(kinds, vec![(RunKind::Text, "첫 줄"), (RunKind::HardBreak, "\n"), (RunKind::Text, "둘째 줄")]);
    let r2 = runs(&doc, doc.children(rows[2]).nth(1).unwrap());
    assert_eq!((r2[0].kind, r2[0].text.as_str()), (RunKind::Math, "$x^2$"));
}

#[test]
fn document_model() {
    let md = "# 제목\n\n본문 *기울임* **굵게** `코드` [링크](https://example.com \"t\") ![그림 *설명*](a.png)\n\n> 인용\n\n1. 하나\n2. 둘\n   - 중첩\n\n```rust\nfn main() {}\n```\n\n---\n";
    let doc = parse(md, &Options::ai());
    let kinds: Vec<&str> = doc.children(doc.root()).map(|c| doc.kind(c).name()).collect();
    assert_eq!(kinds, ["heading", "paragraph", "block_quote", "list", "code_block", "thematic_break"]);
    let h = doc.first_child(doc.root()).unwrap();
    assert_eq!(doc.kind(h), &NodeKind::Heading(Heading { level: 1, setext: false }));
    assert_eq!(doc.plain_text(h), "제목");
    let p = doc.next_sibling(h).unwrap();
    let r = runs(&doc, p);
    let link = r.iter().find(|r| r.link.is_some()).unwrap();
    assert_eq!(link.text, "링크");
    match doc.kind(link.link.unwrap()) {
        NodeKind::Link(l) => assert_eq!((l.url.as_str(), l.title.as_str()), ("https://example.com", "t")),
        k => panic!("{k:?}"),
    }
    let img = r.iter().find(|r| r.kind == RunKind::Image).unwrap();
    assert_eq!(img.text, "그림 설명");
    let list = doc.children(doc.root()).nth(3).unwrap();
    let NodeKind::List(l) = doc.kind(list) else { panic!() };
    assert!(l.ordered() && l.tight && l.start() == 1);
    let code = doc.children(doc.root()).nth(4).unwrap();
    let NodeKind::CodeBlock(c) = doc.kind(code) else { panic!() };
    assert_eq!((c.language(), c.literal.as_str(), c.fenced), ("rust", "fn main() {}\n", true));
    // Ids are in document order.
    let ids: Vec<usize> =
        doc.walk().filter_map(|e| if let Event::Enter(i) = e { Some(i.index()) } else { None }).collect();
    assert_eq!(ids, (0..doc.len()).collect::<Vec<_>>());
    // JSON is one line and balanced.
    let j = to_json(&doc);
    assert!(j.starts_with("{\"type\":\"document\",\"children\":[{\"type\":\"heading\",\"level\":1"));
    assert_eq!(j.matches('{').count() - j.matches("\"{").count(), j.matches('}').count() - j.matches("}\"").count());
}

#[test]
fn korean_ranges_keep_single_tildes() {
    let ai = Options::ai();
    let gfm = Options::gfm();
    let md = "14:00~16:00 수업, 1~3학년";
    assert_eq!(html(md, &gfm), "<p>14:00<del>16:00 수업, 1</del>3학년</p>\n");
    assert_eq!(html(md, &ai), "<p>14:00~16:00 수업, 1~3학년</p>\n");
    assert_eq!(html("~~취소~~와 ~한 개~", &ai), "<p><del>취소</del>와 ~한 개~</p>\n");
    // As in cmark-gfm, opener and closer must have the same length.
    assert_eq!(html("~~a~ b~~~", &ai), "<p>~~a~ b~~~</p>\n");
    let only = Options { strikethrough_double_tilde: true, ..Options::gfm() };
    assert_eq!(html("~a~ ~~b~~", &only), "<p>~a~ <del>b</del></p>\n");
}

#[test]
fn bare_links_stop_before_korean_particles() {
    let ai = Options::ai();
    let gfm = Options::gfm();
    let a = |u: &str, t: &str| format!("<a href=\"{u}\">{t}</a>");
    // GFM itself links up to the next space.
    assert_eq!(
        html("(www.weather.go.kr)에서 확인", &gfm),
        format!("<p>({} 확인</p>\n", a("http://www.weather.go.kr)%EC%97%90%EC%84%9C", "www.weather.go.kr)에서"))
    );
    let cases = [
        ("(www.weather.go.kr)에서 확인", format!("({})에서 확인", a("http://www.weather.go.kr", "www.weather.go.kr"))),
        ("www.example.com에서", format!("{}에서", a("http://www.example.com", "www.example.com"))),
        (
            "https://example.com/a.html을 보세요",
            format!("{}을 보세요", a("https://example.com/a.html", "https://example.com/a.html")),
        ),
        ("https://example.com。", format!("{}。", a("https://example.com", "https://example.com"))),
        ("（https://example.com）", format!("（{}）", a("https://example.com", "https://example.com"))),
        // Korean after / = ? & # % + - _ . is part of the link.
        (
            "https://ko.wikipedia.org/wiki/서울_특별시 참고",
            format!(
                "{} 참고",
                a(
                    "https://ko.wikipedia.org/wiki/%EC%84%9C%EC%9A%B8_%ED%8A%B9%EB%B3%84%EC%8B%9C",
                    "https://ko.wikipedia.org/wiki/서울_특별시"
                )
            ),
        ),
        (
            "https://search.naver.com/search?query=날씨&x=비 보기",
            format!(
                "{} 보기",
                a(
                    "https://search.naver.com/search?query=%EB%82%A0%EC%94%A8&amp;x=%EB%B9%84",
                    "https://search.naver.com/search?query=날씨&amp;x=비"
                )
            ),
        ),
        ("https://한국.kr/정부", a("https://%ED%95%9C%EA%B5%AD.kr/%EC%A0%95%EB%B6%80", "https://한국.kr/정부")),
        // Nothing left to link.
        ("www에서.kr", "www에서.kr".to_string()),
        // Email addresses already stop at non-ASCII letters.
        ("help@example.com으로", format!("{}으로", a("mailto:help@example.com", "help@example.com"))),
    ];
    for (md, want) in cases {
        assert_eq!(html(md, &ai), format!("<p>{want}</p>\n"), "{md}");
    }
}
