//! What is left out with the texts everyone was given: all of them, their page headers and
//! footers too.
mod common;

use common::pdfw::*;
use common::*;
use copycheck::{Input, Options, check};

const HEAD: &str = "2026학년도 1학기 통합사회 수행평가 보고서 양식";
const FOOT: &str = "한빛고등학교 사회과 교육과정 운영 자료";
const FORM: [&str; 2] = ["주제: 우리 동네에서 고치고 싶은 것", "나의 생각을 까닭과 함께 자유롭게 쓰시오."];
/// The first two share twelve letters (`CHANCE`): one fingerprint, usually chance, so hidden.
const CHANCE: &str = "할머니 댁에서 감자를 먹었다";
const ESSAYS: [&str; 3] = [
    "나는 이번 여름에 바다에 가서 조개를 주웠다. 파도가 높아서 무서웠지만 재미있었다. 할머니 댁에서 감자를 먹었다. 저녁에는 모닥불 앞에서 노래를 불렀다.",
    "우리 동네 도서관은 작지만 책이 많다. 사서 선생님이 친절하게 도와주셔요. 할머니 댁에서 감자를 먹었다. 토요일마다 동생과 걸어서 간다.",
    "축구 경기에서 골을 넣었을 때 정말 기뻤다. 친구들이 모두 달려와 안아 주었다. 다음 경기도 이기고 싶다.",
];

/// The form as every kind of file, `HEAD` and `FOOT` in the margins of its pages.
fn forms() -> Vec<(&'static str, Vec<u8>)> {
    let body = FORM.join("\n");
    let w = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
    let part = |tag: &str, t: &str| {
        format!("<?xml version=\"1.0\"?><w:{tag} {w}><w:p><w:r><w:t>{t}</w:t></w:r></w:p></w:{tag}>").into_bytes()
    };
    let rel = |id: &str, kind: &str| {
        format!(
            "<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}\" Target=\"{kind}9.xml\"/>"
        )
    };
    let refs = "<w:sectPr><w:headerReference xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" w:type=\"default\" r:id=\"rId98\"/><w:footerReference xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" w:type=\"default\" r:id=\"rId99\"/></w:sectPr>";
    let docx = docx_from_text(&body);
    let docx = with_edit(&docx, "word/document.xml", "</w:body>", &format!("{refs}</w:body>"));
    let docx = with_edit(
        &docx,
        "word/_rels/document.xml.rels",
        "</Relationships>",
        &format!("{}{}</Relationships>", rel("rId98", "header"), rel("rId99", "footer")),
    );
    let docx = with_entry(&docx, "word/header9.xml", &part("hdr", HEAD));
    let docx = with_entry(&docx, "word/footer9.xml", &part("ftr", FOOT));
    let ctrl = |tag: &str, t: &str| {
        format!(
            "<hp:ctrl><hp:{tag} id=\"1\" applyPageType=\"BOTH\"><hp:subList><hp:p><hp:run><hp:t>{t}</hp:t></hp:run></hp:p></hp:subList></hp:{tag}></hp:ctrl>"
        )
    };
    let hwpx = with_edit(
        &hwpx_from_text(&body),
        "Contents/section0.xml",
        "<hp:t>",
        &format!("{}{}<hp:t>", ctrl("header", HEAD), ctrl("footer", FOOT)),
    );
    let ns =
        ["office", "style", "text"].map(|n| format!("xmlns:{n}=\"urn:oasis:names:tc:opendocument:xmlns:{n}:1.0\""));
    let ns = ns.join(" ");
    let odt = [
        ("mimetype", String::from("application/vnd.oasis.opendocument.text")),
        (
            "content.xml",
            format!(
                "<office:document-content {ns}><office:body><office:text><text:p>{}</text:p><text:p>{}</text:p></office:text></office:body></office:document-content>",
                FORM[0], FORM[1]
            ),
        ),
        (
            "styles.xml",
            format!(
                "<office:document-styles {ns}><office:master-styles><style:master-page style:name=\"Standard\"><style:header><text:p>{HEAD}</text:p></style:header><style:footer><text:p>{FOOT}</text:p></style:footer></style:master-page></office:master-styles></office:document-styles>"
            ),
        ),
    ];
    let odt = zip(&odt.map(|(n, s)| (n.to_string(), s.into_bytes())), true);
    let hwp = {
        use hwpw::*;
        let mut w = W::default();
        para(&mut w, 0, &[T::C(2, b"secd"), T::C(16, b"head"), T::C(16, b"foot"), T::S(FORM[0])], P::default());
        secd(&mut w, 1, 1);
        list_ctrl(&mut w, 1, b"head", 0, &[HEAD]);
        list_ctrl(&mut w, 1, b"foot", 0, &[FOOT]);
        para(&mut w, 0, &[T::S(FORM[1])], P { last: true, ..P::default() });
        cfb(&streams(&Info::default(), &[w.b], 0, true), 9)
    };
    vec![("docx", docx), ("hwpx", hwpx), ("odt", odt), ("hwp", hwp)]
}

/// A page as a word processor prints it: the header, the lines from the top, the footer.
fn page(lines: &str) -> String {
    show(85.0, 800.0, 9.0, HEAD) + &column(85.0, 760.0, 11.0, 38, lines) + &show(85.0, 40.0, 9.0, FOOT)
}

/// Students fill in the form and hand in a PDF of one page: nothing in it says which lines are
/// the page's header and footer, so they are in its text. The form's own are a margin.
#[test]
fn a_forms_header_and_footer_are_left_out_of_a_pdf() {
    let essays: Vec<Vec<u8>> = ESSAYS.iter().map(|e| pdf(&[page(&format!("{}\n{e}", FORM.join("\n")))])).collect();
    let names = ["s1.pdf", "s2.pdf", "s3.pdf"];
    let inputs: Vec<Input> = names.iter().zip(&essays).map(|(n, b)| Input::new(n, b)).collect();
    let own: Vec<Input> = names.iter().zip(ESSAYS).map(|(n, e)| Input::new(n, e.as_bytes())).collect();
    let chance = check(&own, &[], &Options { min_shared: 1, ..Options::default() });
    assert_eq!(chance.pairs.len(), 1);
    assert_eq!(&chance.corpus.text(0)[chance.pairs[0].spans[0].a.clone()], CHANCE);
    let plain = check(&inputs, &[], &Options::default());
    assert_eq!(plain.pairs.len(), 3, "the form itself is shared");
    assert!(plain.corpus.text(0).contains("보고서 양식") && plain.corpus.text(0).contains("운영 자료"));
    let mut forms = forms();
    // the form itself as a PDF of two pages: its running lines are known and left out of its text
    let two = [page(&FORM.join("\n")), page("느낀 점을 두 문장으로 쓰시오.")];
    forms.push(("pdf", pdf(&two)));
    for (ext, form) in &forms {
        let form = Input::new(&format!("양식.{ext}"), form);
        for min_shared in [2, 1] {
            let c = check(&inputs, std::slice::from_ref(&form), &Options { min_shared, ..Options::default() });
            assert!(c.handouts_skipped.is_empty(), "{ext}");
            let said: Vec<String> = c.pairs.iter().map(|p| copycheck::json::pair_message(&c, p)).collect();
            // nothing of the form, not even where its lines meet the margins: a fingerprint there
            // would lift the chance match over the limit of two
            assert_eq!(c.pairs.len(), 2 - min_shared, "{ext}, --min-shared {min_shared}: {said:?}");
            assert!(c.pairs.iter().all(|p| p.shared_fingerprints == 1 && p.shared_chars == 12), "{ext}: {said:?}");
        }
    }
    println!("handout: a form's page header and footer, in 5 formats, are left out of one-page PDFs with the form");
}
