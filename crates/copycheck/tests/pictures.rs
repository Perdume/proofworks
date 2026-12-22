//! Letters inside pictures are not read, so they are never taken for "nothing shared" and a
//! line stamped on a scan is never taken for the essay.
//!
//! - scans: pages that are a picture with a scanner's mark, a fax header or a typed name line
//!   are scans (refused, or left out and said); slides over a picture and scans with a text
//!   layer are text.
//! - pictures: a document that is hardly more than photos is compared and marked as read in
//!   part, in every format; an ordinary photo is said and nothing more.
mod common;

use common::pdfw::*;
use common::*;
use copycheck::{Check, Input, LoadError, Options, check, input, json};

fn two(a: &[u8], b: &[u8], ext: &str) -> Check {
    check(
        &[Input::new(&format!("가.{ext}"), a), Input::new(&format!("나.{ext}"), b)],
        &[],
        &Options::default(),
    )
}

/// A picture over the whole page.
fn scan() -> String {
    picture(0.0, 0.0, 595.0, 842.0)
}

const MARK: &str = "Scanned with CamScanner";

#[test]
fn a_line_stamped_on_a_scan_is_not_the_essay() {
    // five scanned pages each, of different essays: only the scanner's mark is text
    let stamped: Vec<String> = (0..5).map(|_| scan() + &show(420.0, 12.0, 9.0, MARK)).collect();
    let mut other = stamped.clone();
    other.push(scan() + &show(420.0, 12.0, 9.0, MARK));
    let c = two(&pdf(&stamped), &pdf(&other), "pdf");
    assert!(c.pairs.is_empty(), "{:?}", c.pairs);
    assert!(c.docs.is_empty());
    assert!(c.skipped.iter().all(|s| s.error == LoadError::PdfScanned) && c.skipped.len() == 2, "{:?}", c.skipped);
    // one page; a fax header; a name typed above the photo of a handwritten page
    let fax = "2026-12-20 14:03 보낸 곳: 한빛고등학교 교무실 받는 곳: 02-0000-0000 1/1쪽";
    let name = "2026학년도 1학기 국어 수행평가 2학년 3반 5번 김하나";
    let photo = picture(60.0, 60.0, 475.0, 633.0);
    for page in [
        scan() + &show(420.0, 12.0, 9.0, MARK),
        scan() + &show(40.0, 822.0, 9.0, fax),
        photo + &show(60.0, 780.0, 14.0, name),
        scan() + &show(40.0, 822.0, 9.0, fax) + &show(420.0, 12.0, 9.0, MARK) + &show(290.0, 24.0, 9.0, "- 1 -"),
    ] {
        assert_eq!(input::load(&pdf(&[page.clone()])).err(), Some(LoadError::PdfScanned), "{page}");
    }
    println!("scans: a scanner's mark, a fax header or a name line on a picture of a page is no text to compare");
}

#[test]
fn scanned_pages_in_a_typed_file_are_left_out_and_said() {
    let mut r = Rng(11);
    let page = |r: &mut Rng| column(60.0, 780.0, 11.0, 40, &random_text(r, 600));
    let (a, b) = (page(&mut r), page(&mut r));
    let stamped = scan() + &show(420.0, 12.0, 9.0, MARK) + &show(60.0, 822.0, 9.0, "국어 수행평가 보고서 (붙임 자료)");
    let c = two(&pdf(&[a.clone(), stamped.clone()]), &pdf(&[b.clone(), stamped.clone()]), "pdf");
    assert_eq!(c.docs.len(), 2, "{:?}", c.skipped);
    assert!(c.pairs.is_empty(), "{:?}", c.pairs);
    for (i, d) in c.docs.iter().enumerate() {
        assert!(!c.corpus.text(i).contains("CamScanner"), "{}", c.corpus.text(i));
        let unread = d.unread.as_deref().expect("the scanned page is said");
        assert!(unread.contains("2쪽 가운데 1쪽"), "{unread}");
    }
    // a page of the file was not compared: not a clean result
    assert!(!c.ok());
    let line = json::line(&c, &[], false);
    assert!(json_ok(&line));
    assert_eq!(line.matches("\"rule\":\"copycheck/partly-read\"").count(), 2, "{line}");
    println!("scans: scanned pages with a stamp in a typed file are left out, said, and the result is not ok");
}

#[test]
fn text_over_a_picture_stays_text() {
    let mut r = Rng(12);
    // a slide: few letters, large, on a picture
    let slide = picture(0.0, 0.0, 960.0, 540.0)
        + &show(80.0, 300.0, 40.0, "우리 동네 하천은 왜 흐려졌을까")
        + &show(80.0, 220.0, 24.0, "2학년 3반 탐구 보고서 김하나");
    let l = input::load(&pdf_sized(960.0, 540.0, &[slide])).unwrap();
    assert!(l.text.contains("하천은 왜 흐려졌을까"), "{}", l.text);
    // a scan with a text layer under the picture (a scanner program's text recognition)
    let shared = "우리 동네 하천은 여름마다 물이 줄어들고 바닥에 쌓인 흙이 냄새를 풍긴다";
    let layer = |r: &mut Rng| -> String {
        let t = format!("{}\n{shared}\n{}", random_text(r, 300), random_text(r, 300));
        let mut s = String::new();
        let mut y = 780.0;
        for para in t.lines() {
            for l in para.chars().collect::<Vec<_>>().chunks(40) {
                s += &show_mode(60.0, y, 11.0, 3, &l.iter().collect::<String>());
                y -= 18.0;
            }
        }
        s + &scan()
    };
    let (a, b) = (pdf(&[layer(&mut r)]), pdf(&[layer(&mut r)]));
    let c = two(&a, &b, "pdf");
    assert_eq!((c.docs.len(), c.pairs.len()), (2, 1), "{:?}", c.skipped);
    // a background picture under every page: the short last page is text like the others
    let ground = picture(0.0, 0.0, 595.0, 842.0);
    let body = ground.clone() + &column(60.0, 780.0, 11.0, 40, &random_text(&mut r, 500));
    let last = ground + &column(60.0, 780.0, 11.0, 40, "그래서 나는 내일부터 텀블러를 쓰기로 했다.");
    let l = input::load(&pdf(&[body, last])).unwrap();
    assert!(l.text.contains("텀블러를 쓰기로 했다"), "{}", l.text);
    println!("scans: a slide's large letters, a text layer under a scan and text over a background picture are read");
}

/// A document with a name line and a photo (its last byte `n`), in every format with pictures.
fn photo_of_an_essay(line: &str, n: u8) -> Vec<(&'static str, Vec<u8>)> {
    let photo = [b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00", &[n][..]].concat();
    let with = |package: &[u8], name: &str| with_entry(package, name, &photo);
    let hwp = {
        use hwpw::*;
        let mut w = W::default();
        para(&mut w, 0, &[T::C(2, b"secd"), T::S(line)], P::default());
        secd(&mut w, 1, 1);
        para(&mut w, 0, &[T::C(11, b"gso ")], P { last: true, ..P::default() });
        picture(&mut w, 1, 1, 42_000, 56_000, None);
        cfb(&streams(&Info::default(), &[w.b], 0, true), 9)
    };
    let odt = with_entry(&read("class/s01.odt"), "Pictures/100000.jpg", &photo);
    vec![
        ("docx", with(&docx_from_text(line), "word/media/image1.jpeg")),
        ("hwpx", with(&hwpx_from_text(line), "BinData/image1.jpg")),
        ("hwp", hwp),
        ("pdf", pdf(&[picture(85.0, 100.0, 425.0, 319.0) + &show(85.0, 780.0, 11.0, line)])),
        ("odt", odt),
    ]
}

#[test]
fn a_photo_of_an_essay_is_not_nothing_shared() {
    let (a, b) = (photo_of_an_essay("2학년 3반 5번 김하나", 1), photo_of_an_essay("2학년 3반 6번 이두리", 2));
    for ((ext, a), (_, b)) in a.iter().zip(&b) {
        let c = two(a, b, ext);
        assert_eq!((c.docs.len(), c.docs[0].pictures), (2, 1), "{ext}: {:?}", c.skipped);
        if *ext == "odt" {
            // an essay with a photo in it: the photo is counted, the essay was compared
            assert!(c.docs[0].unread.is_none(), "{:?}", c.docs[0].unread);
            continue;
        }
        let unread = c.docs[0].unread.as_deref().unwrap_or_else(|| panic!("{ext}: nothing said"));
        assert!(unread.contains("그림"), "{ext}: {unread}");
        assert!(!c.ok() && c.pairs.is_empty(), "{ext}");
        assert!(json::line(&c, &[], false).contains("\"rule\":\"copycheck/partly-read\""), "{ext}");
    }
    // the same title line in both and nothing else: the letters are the same, not the essays
    let title = "2026학년도 1학기 국어 수행평가 나의 진로 탐색 보고서";
    let c = two(&photo_of_an_essay(title, 1)[0].1, &photo_of_an_essay(title, 2)[0].1, "docx");
    assert_eq!(c.pairs.len(), 1);
    let m = json::pair_message(&c, &c.pairs[0]);
    assert!(!m.contains("글 전체가 같아요") && m.contains("그림"), "{m}");
    println!("pictures: a name line and a photo in 4 formats: read in part, said, never \"nothing shared\"");
}
