//! Encoding detection: fixed cases, a generated Korean corpus (accuracy by length), damaged
//! and mixed files, random bytes.
mod common;
use common::Rng;
use hanenc::cp949::{self, Fallback};
use hanenc::{Confidence, Encoding, Reason, decode_as, detect, utf16};

fn cp(s: &str) -> Vec<u8> {
    let e = cp949::encode(s, Fallback::Question);
    assert!(e.unmappable.is_empty(), "{s}");
    e.bytes
}

#[test]
fn fixed_cases() {
    let csv = "주문번호,받는분,휴대폰\r\n20261209001,김민준,01012345678\r\n";
    let d = detect(csv.as_bytes());
    assert_eq!((d.encoding, d.confidence), (Encoding::Utf8, Confidence::High));
    let d = detect(&cp(csv));
    assert_eq!((d.encoding, d.confidence), (Encoding::Cp949, Confidence::High));
    assert!(matches!(d.reason, Reason::Cp949 { hangul: 13, rare: 0 }));
    let mut bom = b"\xEF\xBB\xBF".to_vec();
    bom.extend_from_slice(csv.as_bytes());
    let d = detect(&bom);
    assert_eq!((d.encoding, d.bom_len, d.confidence), (Encoding::Utf8, 3, Confidence::Certain));
    assert_eq!(decode_as(&bom, d.encoding).text, csv);
    for (endian, enc) in [(utf16::Endian::Little, Encoding::Utf16Le), (utf16::Endian::Big, Encoding::Utf16Be)] {
        let with = utf16::encode(csv, endian, true);
        let d = detect(&with);
        assert_eq!((d.encoding, d.bom_len, d.confidence), (enc, 2, Confidence::Certain));
        assert_eq!(decode_as(&with, enc).text, csv);
        let without = utf16::encode(csv, endian, false);
        let d = detect(&without);
        assert_eq!((d.encoding, d.confidence), (enc, Confidence::High), "{:?}", d.reason);
        assert_eq!(decode_as(&without, enc).text, csv);
    }
    let d = detect(b"a,b\r\n1,2\r\n");
    assert_eq!((d.encoding, d.reason), (Encoding::Ascii, Reason::AsciiOnly));
    assert_eq!(detect(b"").reason, Reason::Empty);
}

#[test]
fn short_ambiguous_inputs() {
    // "café" in UTF-8 is also valid CP949 (C3 A9 is a Hangul syllable); Latin context wins.
    let d = detect("café".as_bytes());
    assert_eq!(d.encoding, Encoding::Utf8);
    assert_eq!(d.alternative, Some(Encoding::Cp949));
    assert!(matches!(d.reason, Reason::BothValid { .. }));
    // A lone CP949 syllable whose bytes also form a UTF-8 character: Hangul wins.
    let one = cp("징");
    assert!(std::str::from_utf8(&one).is_ok());
    let d = detect(&one);
    assert_eq!((d.encoding, d.alternative), (Encoding::Cp949, Some(Encoding::Utf8)));
}

#[test]
fn truncated_and_mixed_files() {
    // A UTF-8 file cut in the middle of the last character.
    let s = "이름,주소\n김민준,서울특별시 강남구".as_bytes();
    let d = detect(&s[..s.len() - 1]);
    assert_eq!((d.encoding, d.confidence, d.errors), (Encoding::Utf8, Confidence::High, 1));
    // Someone appended CP949 rows to a UTF-8 file.
    let mut mixed = "이름,주소\n김민준,서울\n".as_bytes().to_vec();
    mixed.extend_from_slice(&cp("이서연,부산\n박지호,대구\n"));
    let d = detect(&mixed);
    assert_eq!(d.encoding, Encoding::Mixed);
    assert_eq!(d.reason, Reason::MixedLines { utf8_lines: 2, cp949_lines: 2 });
    assert_eq!(decode_as(&mixed, Encoding::Mixed).text, "이름,주소\n김민준,서울\n이서연,부산\n박지호,대구\n");
    // Damaged beyond line-level repair.
    let mut bad = cp("김민준 ");
    bad.extend_from_slice("서연".as_bytes());
    bad.push(0xFF);
    let d = detect(&bad);
    assert_eq!(d.confidence, Confidence::Low);
    assert!(matches!(d.reason, Reason::Damaged { .. }));
}

const WORDS: &[&str] = &[
    "김민준",
    "이서연",
    "박지호",
    "최수아",
    "정예준",
    "강하은",
    "조도윤",
    "윤지우",
    "서울특별시",
    "강남구",
    "테헤란로",
    "부산광역시",
    "해운대구",
    "경기도",
    "성남시",
    "분당구",
    "아파트",
    "동",
    "호",
    "부재시",
    "문앞",
    "빠른배송",
    "주문번호",
    "받는분",
    "휴대폰",
    "우편번호",
    "상품명",
    "옵션",
    "수량",
    "금액",
    "메모",
    "사과",
    "배",
    "빨강",
    "파랑",
    "무료배송",
    "입금",
    "출금",
    "잔액",
    "거래일시",
    "적요",
    "이체",
    "급여",
    "카드",
    "학생",
    "성적",
    "반",
    "번호",
    "담당자",
    "연락처",
    "똠양꿍",
    "햏",
    "뷁",
    "쀍",
    "확인",
    "취소",
    "반품",
    "교환",
    "합계",
    "비고",
];

fn sample(rng: &mut Rng, hangul_words: usize) -> String {
    let mut s = String::new();
    for i in 0..hangul_words {
        if i > 0 {
            s.push(match rng.below(4) {
                0 => ',',
                1 => ' ',
                2 => '\n',
                _ => ',',
            });
        }
        if rng.below(3) == 0 {
            s.push_str(&format!("{}", rng.next() % 100000));
            s.push(',');
        }
        s.push_str(WORDS[rng.below(WORDS.len())]);
    }
    s
}

#[test]
fn corpus_accuracy_by_length() {
    let mut rng = Rng(2026_1209);
    println!("detect: corpus accuracy (generated Korean office text, 2000 samples per cell)");
    println!("detect:   words  utf-8   cp949   utf-16le/be (no BOM)");
    for words in [1usize, 2, 3, 4, 8, 32] {
        let mut ok = [0usize; 4];
        let n = 2000;
        for _ in 0..n {
            let s = sample(&mut rng, words);
            if detect(s.as_bytes()).encoding == Encoding::Utf8 {
                ok[0] += 1;
            }
            if detect(&cp(&s)).encoding == Encoding::Cp949 {
                ok[1] += 1;
            }
            if detect(&utf16::encode(&s, utf16::Endian::Little, false)).encoding == Encoding::Utf16Le {
                ok[2] += 1;
            }
            if detect(&utf16::encode(&s, utf16::Endian::Big, false)).encoding == Encoding::Utf16Be {
                ok[3] += 1;
            }
        }
        println!(
            "detect:   {words:>5}  {:>5.1}%  {:>5.1}%  {:>5.1}% / {:>5.1}%",
            100.0 * ok[0] as f64 / n as f64,
            100.0 * ok[1] as f64 / n as f64,
            100.0 * ok[2] as f64 / n as f64,
            100.0 * ok[3] as f64 / n as f64
        );
        // UTF-8 and CP949 are recognised from a single word on; UTF-16 without a byte order
        // mark needs some ASCII (digits, commas, line breaks) to show its zero bytes.
        assert_eq!(ok[0], n, "utf-8 at {words} words");
        assert_eq!(ok[1], n, "cp949 at {words} words");
        if words >= 3 {
            assert_eq!((ok[2], ok[3]), (n, n), "utf-16 at {words} words");
        }
    }
}

#[test]
fn random_bytes_never_panic() {
    let mut rng = Rng(7);
    for _ in 0..50000 {
        let len = rng.below(40);
        let bytes: Vec<u8> = (0..len).map(|_| (rng.next() >> 13) as u8).collect();
        let d = detect(&bytes);
        let text = decode_as(&bytes, d.encoding);
        assert_eq!(text.errors, d.errors.max(text.errors));
    }
    println!("detect: 50000 random byte strings: no panic");
}

#[test]
fn throughput() {
    let row = "20261209001,김민준,01012345678,서울특별시 강남구 테헤란로 123,무료배송,부재시 문앞\r\n";
    let text = row.repeat(80_000);
    let bytes = cp(&text);
    let t = std::time::Instant::now();
    let d = detect(&bytes);
    let out = decode_as(&bytes, d.encoding);
    let secs = t.elapsed().as_secs_f64();
    assert_eq!(out.text, text);
    let mb = bytes.len() as f64 / 1e6;
    println!("detect: {mb:.1} MB CP949 detected and decoded in {:.0} ms ({:.0} MB/s)", secs * 1000.0, mb / secs);
    let t = std::time::Instant::now();
    let e = cp949::encode(&text, Fallback::Similar);
    let secs = t.elapsed().as_secs_f64();
    assert_eq!(e.bytes, bytes);
    println!("detect: same text encoded to CP949 in {:.0} ms ({:.0} MB/s)", secs * 1000.0, mb / secs);
}
