//! Files whose text is wrapped in markup (a web page from a learning platform, Hangul's XML
//! file, a Jupyter notebook): the essay is compared, never the tags around it, which every
//! student's file has alike.
mod common;

use common::*;
use copycheck::input::load;
use copycheck::{Check, Format, Input, Options, check};

/// What Moodle writes for an answer typed into its editor (`onlinetext.html`).
fn moodle(essay: &str) -> Vec<u8> {
    let body: String = essay.lines().map(|l| format!("<p dir=\"ltr\" style=\"text-align: left;\">{l}</p>\n")).collect();
    format!(
        "<!DOCTYPE html>\n<html dir=\"ltr\" lang=\"ko\" xml:lang=\"ko\">\n<head>\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\" />\n<title>수행평가 1: 기후 위기와 우리의 실천</title>\n</head>\n<body>\n{body}</body>\n</html>"
    )
    .into_bytes()
}

/// A page as a word processor writes it: a style sheet, settings in a conditional comment, a
/// span around every few letters, lines broken anywhere, no end tags, in CP949.
fn word_page(essay: &str) -> Vec<u8> {
    let mut s = String::from(
        "<html xmlns:o=\"urn:schemas-microsoft-com:office:office\">\n<head>\n<meta http-equiv=Content-Type content=\"text/html; charset=ks_c_5601-1987\">\n<meta name=Generator content=\"Microsoft Word 15\">\n<!--[if gte mso 9]><xml><w:WordDocument><w:View>Normal</w:View><w:Zoom>0</w:Zoom></w:WordDocument></xml><![endif]-->\n<style>\n<!--\n p.MsoNormal, li.MsoNormal {margin:0cm; text-align:justify; font-size:10.0pt; font-family:\"맑은 고딕\";}\n-->\n</style>\n<script>if (1 < 2 && 3 > 2) document.title = '</p>';</script></head>\n<body lang=KO style='tab-interval:40.0pt'>\n<div class=WordSection1>\n",
    );
    for l in essay.lines() {
        s.push_str("<p class=MsoNormal title='it > that'>");
        let letters: Vec<char> = l.chars().collect();
        for piece in letters.chunks(7) {
            let piece: String = piece.iter().collect();
            s.push_str(&format!("<span lang=EN-US style='font-size:11.0pt'>{}</span>", piece.replace(' ', "\n")));
        }
        s.push_str("<o:p>&nbsp;</o:p>\n");
    }
    cp949(&s)
}

type Wrap = fn(&str) -> Vec<u8>;
const WRAPS: [(&str, Wrap, Format); 4] = [
    ("onlinetext.html", moodle, Format::Html),
    ("page.html", word_page, Format::Html),
    ("hml", hml_from_text, Format::Hml),
    ("ipynb", ipynb_from_text, Format::Ipynb),
];

fn run(files: &[(String, Vec<u8>)], o: &Options) -> Check {
    let inputs: Vec<Input> = files.iter().map(|(n, b)| Input::new(n, b)).collect();
    check(&inputs, &[], o)
}

fn normal(s: &str) -> String {
    simdoc::normalize(s, &simdoc::Options::default()).0
}

#[test]
fn tags_are_not_the_essay() {
    let mut r = Rng(0xD0C);
    let line = |r: &mut Rng| random_text(r, 90).replace('\n', " ").trim_end().to_string();
    let essay = |r: &mut Rng| (0..4).map(|_| line(r)).collect::<Vec<_>>().join("\n");
    // every match, however short: any tag or setting left in the text would be one
    let all = Options { min_shared: 1, ..Options::default() };
    for (name, wrap, format) in WRAPS {
        let own: Vec<String> = (0..6).map(|_| essay(&mut r)).collect();
        let files: Vec<(String, Vec<u8>)> =
            own.iter().enumerate().map(|(i, e)| (format!("{i}_{name}"), wrap(e))).collect();
        for ((n, b), e) in files.iter().zip(&own) {
            let l = load(b).unwrap_or_else(|e| panic!("{n}: {e:?}"));
            assert_eq!(l.format, format, "{n}");
            let lines: Vec<&str> = l.text.lines().filter(|l| !l.trim().is_empty()).collect();
            let want: Vec<&str> = e.lines().collect();
            if name == "hml" {
                assert_eq!(lines[0], "학번과 이름을 바르게 적으세요\t선생님이 확인하는 칸입니다");
                assert_eq!(l.headers, ["2026학년도 1학기 국어과 수행평가 답안지 (서울한빛고등학교)"]);
                assert_eq!(l.footers, ["이 답안지는 채점이 끝난 뒤 돌려드립니다. 잘 보관하세요."]);
                assert_eq!(&lines[1..], &want[..]);
            } else {
                assert_eq!(lines, want, "{n}");
            }
        }
        if name != "hml" {
            let c = run(&files, &all);
            assert!(c.pairs.is_empty() && c.common.is_empty() && c.ok(), "{name}: {} pairs", c.pairs.len());
        }
        // one paragraph copied into a Word file is found, and nothing else
        let piece = own[2].lines().nth(1).unwrap();
        let docx = docx_from_text(&format!("{}\n{piece}\n", essay(&mut r)));
        let mut files = files;
        files.push((String::from("copy.docx"), docx));
        let c = run(&files, &Options { common: Some(6), ..Options::default() });
        let got: Vec<_> = c.pairs.iter().map(|p| (p.a, p.b, p.shared_chars)).collect();
        assert_eq!(got, [(2, 6, normal(piece).chars().count())], "{name}");
    }
    println!("markup: 24 essays in Moodle's and Word's web pages, .hml and .ipynb share only what was copied");
}

#[test]
fn plain_text_stays_as_it_is() {
    for t in [
        "<나의 여름 방학>\n바다에 가서 조개를 주웠다.",
        "<b조> 토론 정리\n찬성 쪽이 먼저 말했다.",
        "< 1 > 물의 순환\n바다의 물이 하늘로 올라간다.",
        "HTML에서는 <p>가 문단이고 <br>이 줄바꿈이다. &nbsp;는 빈칸이다.",
        "{ \"nbformat\"이라는 말이 든 메모 }",
        "MIME-Version: 1.0이라는 줄은 메일의 머리에 있다.\n\nContent-Type: multipart/mixed도 그렇다.",
    ] {
        let l = load(t.as_bytes()).unwrap();
        assert_eq!((l.format, l.text.as_str()), (Format::Txt, t));
    }
    println!("markup: a title in <angle brackets> and an essay about HTML are plain text");
}

#[test]
fn files_that_only_wrap_or_point_are_refused() {
    let gdoc = |id: &str| {
        let note = "WARNING! DO NOT EDIT THIS FILE! ANY CHANGES MADE WILL BE LOST!";
        format!("{{\"\":\"{note}\",\"doc_id\":\"{id}\",\"resource_key\":\"\",\"email\":\"class3@school.example\"}}")
    };
    let url = "[InternetShortcut]\r\nURL=https://docs.example.com/document/d/1/edit\r\nIconIndex=0\r\n";
    let mht = "From: <Saved by Blink>\r\nSnapshot-Content-Location: https://blog.example.com/1\r\nSubject: =?utf-8?Q?=EB=8F=85?=\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related;\r\n\ttype=\"text/html\";\r\n\tboundary=\"----MultipartBoundary--abc----\"\r\n\r\n------MultipartBoundary--abc----\r\nContent-Type: text/html\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n<html><body>=EB=82=98</body></html>\r\n";
    let word = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<?mso-application progid=\"Word.Document\"?>\r\n<w:wordDocument xmlns:w=\"http://schemas.microsoft.com/office/word/2003/wordml\"><w:body><w:p><w:r><w:t>나는 바다에 갔다</w:t></w:r></w:p></w:body></w:wordDocument>";
    let cut = |file: Vec<u8>, piece: &str| String::from_utf8(file).unwrap().replace(piece, "");
    let fodt = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" office:mimetype=\"application/vnd.oasis.opendocument.text\"><office:body/></office:document>";
    for (what, file, want) in [
        ("gdoc", gdoc("1AbC"), "link"),
        ("url", url.to_string(), "link"),
        ("mht", mht.to_string(), "packed"),
        ("word xml", word.to_string(), "packed"),
        ("fodt", fodt.to_string(), "packed"),
        ("cut notebook", cut(ipynb_from_text("가나다라 마바사"), "]}"), "broken"),
        ("cut hml", cut(hml_from_text("가나다라 마바사"), "</SECTION>"), "broken"),
    ] {
        match load(file.as_bytes()) {
            Err(e) => assert_eq!(e.id(), want, "{what}"),
            Ok(l) => panic!("{what}: read as {:?}: {}", l.format, l.text),
        }
    }
    // two students' links to their documents were the same text but for a number
    let link = |id: &str| (format!("{id}.gdoc"), gdoc(id).into_bytes());
    let c = run(&[link("1AbC"), link("1XyZ")], &Options::default());
    assert!(c.pairs.is_empty() && c.skipped.len() == 2 && !c.ok());
    // a page that holds only pictures has nothing to compare
    let page = |src: &str| (src.to_string(), format!("<html><title>과제</title><img src={src}></html>").into_bytes());
    let c = run(&[page("1.png"), page("2.png")], &Options::default());
    assert_eq!(c.skipped.iter().map(|s| s.error.id()).collect::<Vec<_>>(), ["empty", "empty"]);
    println!("markup: links (.gdoc, .url), .mht, Word 2003 XML and flat ODT are refused with what to do");
}
