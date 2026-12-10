// Hand-written cases: default formats, the ways Word and Hangul cut a
// placeholder, fields, content controls, missing and empty values.
mod common;

use common::*;
use tplfill::{Images, Kind, Parts, PlaceholderKind, Record, Template, default_format};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn docx(body: &str) -> Template {
    let doc = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document xmlns:w=\"{W}\"><w:body>{body}<w:sectPr/></w:body></w:document>"
    );
    let parts: Parts = vec![("word/document.xml".into(), doc.into_bytes())];
    Template::open(parts, Kind::Docx).unwrap()
}

fn hwpx(body: &str) -> Template {
    let sec = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\" ?><hs:sec xmlns:hp=\"http://www.hancom.co.kr/hwpml/2011/paragraph\" xmlns:hs=\"http://www.hancom.co.kr/hwpml/2011/section\">{body}</hs:sec>"
    );
    let parts: Parts = vec![
        ("mimetype".into(), b"application/hwp+zip".to_vec()),
        ("Contents/section0.xml".into(), sec.into_bytes()),
        ("Preview/PrvText.txt".into(), "<{{이름}}>\r\n".as_bytes().to_vec()),
    ];
    Template::open(parts, Kind::Hwpx).unwrap()
}

fn rec(kv: &[(&str, &str)]) -> Record {
    kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn part<'a>(p: &'a Parts, name: &str) -> &'a str {
    std::str::from_utf8(get(p, name).unwrap()).unwrap()
}

fn doc_text(p: &Parts) -> String {
    let mut d = doctext::Parts::new();
    for (n, b) in p {
        d.insert(n, b);
    }
    let kind = if get(p, "word/document.xml").is_some() { doctext::Kind::Docx } else { doctext::Kind::Hwpx };
    doctext::plain(&doctext::extract(&d, kind).unwrap()).trim_end().to_string()
}

fn filled(t: &Template, r: &Record) -> (String, String) {
    let f = t.fill(r, &Images::new());
    let raw = match t.kind() {
        Kind::Docx => part(&f.parts, "word/document.xml").to_string(),
        Kind::Hwpx => part(&f.parts, "Contents/section0.xml").to_string(),
    };
    for (n, d) in &f.parts {
        if is_xml(n) {
            tplfill::xml::check(d).unwrap();
        }
    }
    (doc_text(&f.parts), raw)
}

#[test]
fn default_formats() {
    let f = |spec: &str, v: &str| default_format("k", spec, v);
    assert_eq!(f("", "1234567"), "1234567");
    assert_eq!(f("쉼표", "1234567"), "1,234,567");
    assert_eq!(f("쉼표", "-1234567.5"), "-1,234,567.5");
    assert_eq!(f("쉼표", "1,234"), "1,234");
    assert_eq!(f("쉼표", "12"), "12");
    assert_eq!(f("쉼표", "abc"), "abc");
    assert_eq!(f("comma", "1000"), "1,000");
    assert_eq!(f("#,##0", "1234567"), "1,234,567");
    assert_eq!(f("#,##0.00", "1234.5"), "1,234.50");
    assert_eq!(f("날짜", "2024-03-05"), "2024년 3월 5일");
    assert_eq!(f("날짜", "2024.3.5"), "2024년 3월 5일");
    assert_eq!(f("날짜", "2024/12/25"), "2024년 12월 25일");
    assert_eq!(f("날짜", "20240305"), "2024년 3월 5일");
    assert_eq!(f("날짜", "2024-02-30"), "2024-02-30");
    assert_eq!(f("날짜", "내일"), "내일");
    assert_eq!(f("날짜:yyyy.MM.dd", "2024-03-05"), "2024.03.05");
    assert_eq!(f("날짜:yyyy.MM.dd (ddd)", "2024-03-05"), "2024.03.05 (화)");
    assert_eq!(f("날짜:M월 d일 dddd", "2026-12-09"), "12월 9일 수요일");
    assert_eq!(f("모르는서식", "x"), "x");
    println!("cases: default formats");
}

#[test]
fn split_runs_keep_first_run_format_and_marks() {
    let t = docx(concat!(
        "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>수신: {{</w:t></w:r><w:proofErr w:type=\"spellStart\"/>",
        "<w:r><w:rPr><w:i/></w:rPr><w:t>이</w:t></w:r><w:bookmarkStart w:id=\"0\" w:name=\"m\"/>",
        "<w:r><w:rPr><w:u w:val=\"single\"/></w:rPr><w:t>름}} 님</w:t></w:r><w:bookmarkEnd w:id=\"0\"/>",
        "<w:proofErr w:type=\"spellEnd\"/></w:p>"
    ));
    assert_eq!(t.keys(), vec!["이름"]);
    let (text, raw) = filled(&t, &rec(&[("이름", " 홍 & <길동> ")]));
    assert_eq!(text, "수신:  홍 & <길동>  님");
    assert!(raw.contains("<w:bookmarkStart w:id=\"0\" w:name=\"m\"/>"), "bookmark kept: {raw}");
    assert!(raw.contains("<w:proofErr w:type=\"spellStart\"/>"), "{raw}");
    // the value sits in the run that held `{{` (bold), the rest of the runs keep their own text
    assert!(raw.contains("<w:b/></w:rPr><w:t xml:space=\"preserve\">수신:  홍 &amp; &lt;길동&gt; </w:t>"), "{raw}");
    assert!(raw.contains("<w:t xml:space=\"preserve\"> 님</w:t>"), "{raw}");
}

#[test]
fn line_breaks_and_tabs_in_values() {
    let t = docx("<w:p><w:r><w:t>{{주소}}</w:t></w:r></w:p>");
    let (text, raw) = filled(&t, &rec(&[("주소", "서울시\n강남구\t1번지\r\n2층")]));
    assert_eq!(text, "서울시\n강남구\t1번지\n2층");
    assert!(raw.contains("<w:br/>") && raw.contains("<w:tab/>"), "{raw}");
    let h = hwpx(concat!(
        "<hp:p id=\"0\" paraPrIDRef=\"0\" styleIDRef=\"0\"><hp:run charPrIDRef=\"0\"><hp:t>{{주</hp:t></hp:run>",
        "<hp:run charPrIDRef=\"1\"><hp:t>소}}</hp:t></hp:run><hp:linesegarray><hp:lineseg textpos=\"0\"/></hp:linesegarray></hp:p>"
    ));
    let (text, raw) = filled(&h, &rec(&[("주소", "서울시\n강남구\t1번지")]));
    assert_eq!(text, "서울시\n강남구\t1번지");
    assert!(raw.contains("<hp:lineBreak/>") && raw.contains("<hp:tab "), "{raw}");
    assert!(!raw.contains("linesegarray"), "stale line layout kept: {raw}");
}

#[test]
fn tracked_changes() {
    let t = docx(concat!(
        "<w:p><w:del w:id=\"1\" w:author=\"a\"><w:r><w:delText>{{삭제}}</w:delText></w:r></w:del>",
        "<w:r><w:t>{{이</w:t></w:r><w:ins w:id=\"2\" w:author=\"a\"><w:r><w:t>름}}</w:t></w:r></w:ins>",
        "<w:del w:id=\"3\" w:author=\"a\"><w:r><w:delText>xx</w:delText></w:r></w:del></w:p>"
    ));
    assert_eq!(t.keys(), vec!["이름"]);
    let (text, raw) = filled(&t, &rec(&[("이름", "김"), ("삭제", "no")]));
    assert_eq!(text, "김");
    assert!(raw.contains("<w:delText>{{삭제}}</w:delText>"), "deleted text stays deleted: {raw}");
}

#[test]
fn merge_fields() {
    let t = docx(concat!(
        "<w:p><w:r><w:rPr><w:b/></w:rPr><w:fldChar w:fldCharType=\"begin\"/></w:r>",
        "<w:r><w:instrText xml:space=\"preserve\"> MERGEFIELD 금액 \\# \"#,##0\" \\b \"금액: \" \\f \" 원\" </w:instrText></w:r>",
        "<w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>«금액»</w:t></w:r>",
        "<w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>",
        "<w:p><w:fldSimple w:instr=\" MERGEFIELD  name \\* Upper \"><w:r><w:t>«name»</w:t></w:r></w:fldSimple></w:p>",
        "<w:p><w:fldSimple w:instr=\" MERGEFIELD &quot;보호자 이름&quot; \"><w:r><w:t>«보호자 이름»</w:t></w:r></w:fldSimple></w:p>",
        "<w:p><w:fldSimple w:instr=\" MERGEFIELD 생일 \\@ &quot;yyyy. M. d.&quot; \"><w:r><w:t>«생일»</w:t></w:r></w:fldSimple></w:p>",
        "<w:p><w:fldSimple w:instr=\" PAGE \"><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p>"
    ));
    let ph = t.placeholders();
    assert!(ph.iter().all(|p| p.kind == PlaceholderKind::MergeField));
    assert_eq!(t.keys(), vec!["금액", "name", "보호자 이름", "생일"]);
    let r = rec(&[("금액", "1234567"), ("name", "kim"), ("보호자 이름", "박"), ("생일", "2012-03-04")]);
    let (text, raw) = filled(&t, &r);
    assert_eq!(text, "금액: 1,234,567 원\nKIM\n박\n2012. 3. 4.\n1");
    assert!(!raw.contains("MERGEFIELD"), "merge fields become plain text: {raw}");
    assert!(raw.contains("PAGE"), "other fields stay: {raw}");
    assert!(
        raw.contains("<w:b/></w:rPr><w:t xml:space=\"preserve\">금액: 1,234,567 원</w:t>"),
        "field format kept: {raw}"
    );
    // \b and \f vanish with an empty value
    let (text, _) = filled(&t, &rec(&[("금액", ""), ("name", "a"), ("보호자 이름", "b"), ("생일", "c")]));
    assert!(text.starts_with("\nA\n"), "{text:?}");
}

#[test]
fn content_controls() {
    let t = docx(concat!(
        "<w:p><w:r><w:t xml:space=\"preserve\">보호자: </w:t></w:r><w:sdt><w:sdtPr><w:alias w:val=\"보호자 성명\"/><w:tag w:val=\"보호자\"/>",
        "<w:showingPlcHdr/><w:dataBinding w:xpath=\"/x\" w:storeItemID=\"{1}\"/></w:sdtPr><w:sdtContent><w:r><w:rPr><w:rStyle w:val=\"PlaceholderText\"/><w:b/></w:rPr>",
        "<w:t>여기를 누르세요</w:t></w:r></w:sdtContent></w:sdt></w:p>",
        "<w:sdt><w:sdtPr><w:alias w:val=\"주소\"/></w:sdtPr><w:sdtContent><w:p><w:r><w:t>주소 칸</w:t></w:r></w:p></w:sdtContent></w:sdt>"
    ));
    let ph = t.placeholders();
    assert_eq!(ph.len(), 2);
    assert!(ph.iter().all(|p| p.kind == PlaceholderKind::ContentControl));
    let (text, raw) = filled(&t, &rec(&[("보호자", "이순신"), ("주소", "부산")]));
    assert_eq!(text, "보호자: 이순신\n부산");
    assert!(!raw.contains("showingPlcHdr") && !raw.contains("dataBinding"), "{raw}");
    assert!(!raw.contains("PlaceholderText"), "placeholder look dropped: {raw}");
    assert!(raw.contains("<w:b/>"), "other run format kept: {raw}");
    assert!(raw.contains("<w:sdt>"), "the control itself stays: {raw}");
    // the alias works too when the tag is absent
    let (text, _) = filled(&t, &rec(&[("보호자 성명", "강감찬"), ("주소", "x")]));
    assert!(text.starts_with("보호자: 강감찬"), "{text}");
}

#[test]
fn missing_and_blank_values() {
    let t = docx("<w:p><w:r><w:t>[{{이름}}] [{{반}}] [{{비고}}]</w:t></w:r></w:p>");
    let f = t.fill(&rec(&[("이름", "김"), ("반", "")]), &Images::new());
    assert_eq!(f.missing, vec!["비고"]);
    assert_eq!(f.blank, vec!["반"]);
    assert_eq!(doc_text(&f.parts), "[김] [] [{{비고}}]");
    let rep = t.report(&[rec(&[("이름", "김"), ("반", ""), ("번호", "3")]), rec(&[("이름", "이"), ("반", "2")])]);
    assert_eq!(rep.missing, vec!["비고"]);
    assert_eq!(rep.unused, vec!["번호"]);
    assert_eq!(rep.blank, vec![(0, vec!["반".to_string()])]);
}

#[test]
fn what_is_not_a_placeholder() {
    let t = docx(concat!(
        "<w:p><w:r><w:t>{{}} {{ }} { {가} } {{나 {{다}} {{라}}} {{마:쉼표}} {{바：날짜}} {{ 사 }}</w:t></w:r></w:p>",
        "<w:p><w:r><w:t>{{아</w:t></w:r></w:p><w:p><w:r><w:t>자}}</w:t></w:r></w:p>"
    ));
    let ph = t.placeholders();
    let got: Vec<(String, String)> = ph.iter().map(|p| (p.key.clone(), p.spec.clone())).collect();
    let want: Vec<(String, String)> = [("다", ""), ("라", ""), ("마", "쉼표"), ("바", "날짜"), ("사", "")]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    assert_eq!(got, want);
    let (text, _) = filled(&t, &rec(&[("다", "D"), ("라", "R"), ("마", "1000"), ("바", "2020-1-2"), ("사", "S")]));
    assert_eq!(text, "{{}} {{ }} { {가} } {{나 D R} 1,000 2020년 1월 2일 S\n{{아\n자}}");
}

#[test]
fn format_hook() {
    let t = docx("<w:p><w:r><w:t>{{이름:대문자}} {{금액:쉼표}}</w:t></w:r></w:p>");
    let fmt = |k: &str, spec: &str, v: &str| {
        if spec == "대문자" { v.to_uppercase() } else { default_format(k, spec, v) }
    };
    let f = t.fill_with(&rec(&[("이름", "kim"), ("금액", "5000")]), &Images::new(), &fmt);
    assert_eq!(doc_text(&f.parts), "KIM 5,000");
    assert_eq!(t.preview_with(&rec(&[("이름", "lee")]), &fmt), vec!["LEE {{금액}}"]);
}

#[test]
fn hangul_preview_text_rewritten() {
    let h = hwpx(
        "<hp:p id=\"0\" paraPrIDRef=\"0\" styleIDRef=\"0\"><hp:run charPrIDRef=\"0\"><hp:t>{{이름}} 님</hp:t></hp:run></hp:p>",
    );
    let f = h.fill(&rec(&[("이름", "홍길동")]), &Images::new());
    let pv = part(&f.parts, "Preview/PrvText.txt");
    assert!(pv.starts_with("홍길동 님"), "{pv:?}");
    assert_eq!(doc_text(&f.parts), "홍길동 님");
}

#[test]
fn combine_of_one_is_fill() {
    let t = open("word-split.docx");
    let r = person(5);
    let a = t.fill(&r, &Images::new()).parts;
    let b = t.combine(std::slice::from_ref(&r), &[Images::new()]);
    assert_eq!(a, b);
    let h = open("hangul-split.hwpx");
    assert_eq!(h.fill(&r, &Images::new()).parts, h.combine(std::slice::from_ref(&r), &[]));
    // no one: the template with its placeholders kept
    let z = t.combine(&[], &[]);
    assert!(!z.is_empty());
}

#[test]
fn pictures_replace_and_fit() {
    let t = open("word-picture.docx");
    let mut imgs = Images::new();
    imgs.insert("사진".into(), png(1, 300, 300)); // square into a 3:4 frame: cropped
    imgs.insert("도장".into(), b"not a picture".to_vec());
    let f = t.fill(&person(1), &imgs);
    assert_eq!(f.bad_images, vec!["도장"]);
    let doc = part(&f.parts, "word/document.xml");
    assert!(doc.contains("<a:srcRect"), "cover crop written: {doc}");
    assert!(f.parts.iter().any(|(_, d)| *d == imgs["사진"]));
    assert!(!doc.contains("{{사진}}"), "alt text marker cleared");
    // no picture for a person: the template's picture stays
    let g = t.fill(&person(2), &Images::new());
    assert!(g.missing.is_empty() || g.missing.iter().all(|m| m == "사진" || m == "도장"));
    check_opc(&g.parts, "no picture");
}
