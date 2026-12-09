//! Deterministic generators of Korean personal data (valid check digits) and
//! of numbers that only look like it. Shared by the corpus, round-trip and
//! robustness tests.
#![allow(dead_code)]

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo + 1)
    }
    pub fn chance(&mut self, p: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }
    pub fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize]
    }
    pub fn digits(&mut self, n: usize) -> String {
        (0..n).map(|_| (b'0' + self.below(10) as u8) as char).collect()
    }
}

fn dv(s: &str) -> Vec<u8> {
    s.bytes().filter(u8::is_ascii_digit).map(|c| c - b'0').collect()
}

fn date(r: &mut Rng, y0: u32, y1: u32) -> (u32, u32, u32) {
    loop {
        let y = r.range(y0 as u64, y1 as u64) as u32;
        let m = r.range(1, 12) as u32;
        let d = r.range(1, 31) as u32;
        if kpii::valid_date(y, m, d) {
            return (y, m, d);
        }
    }
}

pub const RRN_SEPS: &[&str] = &["-", "-", "-", " ", "", "–", "－"];

/// Resident number. `post2020`: random last six digits (no check digit).
pub fn rrn(r: &mut Rng, post2020: bool, sep: &str) -> String {
    let (y, m, d) = if post2020 { date(r, 2020, 2025) } else { date(r, 1930, 2019) };
    let (y, d) = if post2020 && y == 2020 && m < 10 { (2021, d.min(28)) } else { (y, d) };
    let g = if y >= 2000 { 3 } else { 1 } + r.below(2) as u32;
    let front = format!("{:02}{:02}{:02}", y % 100, m, d);
    if post2020 {
        return format!("{front}{sep}{g}{}", r.digits(6));
    }
    let body = format!("{front}{g}{}", r.digits(5));
    let w = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
    let s: u32 = dv(&body).iter().zip(w).map(|(&a, b)| a as u32 * b).sum();
    let c = (11 - s % 11) % 10;
    format!("{}{sep}{}{c}", &body[..6], &body[6..])
}

/// Foreigner registration number with a valid check digit.
pub fn frn(r: &mut Rng, sep: &str) -> String {
    let (y, m, d) = date(r, 1950, 2019);
    let g = if y >= 2000 { 7 } else { 5 } + r.below(2) as u32;
    let body = format!("{:02}{:02}{:02}{g}{}", y % 100, m, d, r.digits(5));
    let w = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
    let s: u32 = dv(&body).iter().zip(w).map(|(&a, b)| a as u32 * b).sum();
    let c = (13 - s % 11) % 10;
    format!("{}{sep}{}{c}", &body[..6], &body[6..])
}

pub fn mobile(r: &mut Rng) -> String {
    let p = r.pick(&["010", "010", "010", "010", "011", "016", "017", "019"]);
    let mid = if p == "010" || r.chance(0.5) { r.range(2000, 9999).to_string() } else { r.range(200, 999).to_string() };
    let last = r.digits(4);
    match r.below(6) {
        0 => format!("{p}{mid}{last}"),
        1 => format!("{p} {mid} {last}"),
        2 => format!("{p}.{mid}.{last}"),
        3 => format!("+82 {}-{mid}-{last}", &p[1..]),
        4 => format!("+82-{}-{mid}-{last}", &p[1..]),
        _ => format!("{p}-{mid}-{last}"),
    }
}

pub fn landline(r: &mut Rng) -> String {
    let a = r.pick(&["02", "031", "032", "033", "041", "042", "043", "044", "051", "052", "053", "054", "055", "061", "062", "063", "064", "070", "0505"]);
    let fixed = a == "070" || a == "0505";
    let mid = if fixed || r.chance(0.5) { r.range(2000, 9999).to_string() } else { r.range(200, 999).to_string() };
    let last = r.digits(4);
    match r.below(4) {
        0 => format!("({a}) {mid}-{last}"),
        1 => format!("{a}-{mid}{last}"),
        2 => format!("{a} {mid} {last}"),
        _ => format!("{a}-{mid}-{last}"),
    }
}

pub fn email(r: &mut Rng) -> String {
    let n = r.range(3, 12) as usize;
    let mut local: String = (0..n).map(|_| r.pick(&["a", "b", "k", "m", "s", "j", "h", "y", "1", "2", "9", "0", "e", "o", "n"])).collect();
    if r.chance(0.3) {
        local.insert(n / 2, r.pick(&['.', '_', '-']));
    }
    let dom = r.pick(&["naver.com", "gmail.com", "daum.net", "hanmail.net", "kakao.com", "company.co.kr", "univ.ac.kr", "nate.com"]);
    format!("{local}@{dom}")
}

pub fn luhn_complete(prefix: &str, len: usize, r: &mut Rng) -> String {
    let mut s = String::from(prefix);
    s.push_str(&r.digits(len - prefix.len() - 1));
    for c in 0..10u8 {
        let t = format!("{s}{c}");
        if kpii::luhn_ok(&dv(&t)) {
            return t;
        }
    }
    unreachable!()
}

/// (number, grouped)
pub fn card(r: &mut Rng) -> (String, bool) {
    let (p, len) = r.pick(&[("4", 16), ("51", 16), ("53", 16), ("2221", 16), ("9410", 16), ("3528", 16), ("6011", 16), ("62", 16), ("37", 15), ("34", 15)]);
    let n = luhn_complete(p, len, r);
    if len == 15 {
        let sep = r.pick(&["-", " "]);
        return (format!("{}{sep}{}{sep}{}", &n[..4], &n[4..10], &n[10..]), true);
    }
    match r.below(3) {
        0 => (n, false),
        1 => (format!("{}-{}-{}-{}", &n[..4], &n[4..8], &n[8..12], &n[12..]), true),
        _ => (format!("{} {} {} {}", &n[..4], &n[4..8], &n[8..12], &n[12..]), true),
    }
}

pub const BANKS: &[(&str, &[usize])] = &[
    ("국민은행", &[6, 2, 6]),
    ("신한은행", &[3, 3, 6]),
    ("우리은행", &[4, 3, 6]),
    ("하나은행", &[3, 6, 5]),
    ("농협", &[3, 4, 4, 2]),
    ("기업은행", &[3, 6, 2, 3]),
    ("카카오뱅크", &[4, 2, 7]),
    ("토스뱅크", &[4, 4, 4]),
    ("새마을금고", &[4, 2, 6, 1]),
    ("SC제일은행", &[3, 2, 6]),
    ("우체국", &[6, 2, 6]),
];

/// (bank, number)
pub fn account(r: &mut Rng) -> (String, String) {
    let i = r.below(BANKS.len() as u64) as usize;
    let (bank, lay) = BANKS[i];
    let parts: Vec<String> = lay.iter().map(|&l| {
        let mut d = r.digits(l);
        if d.starts_with('0') {
            d.replace_range(0..1, "1");
        }
        d
    }).collect();
    (bank.to_string(), parts.join("-"))
}

pub fn bizno(r: &mut Rng) -> String {
    loop {
        let d = r.digits(9);
        for c in 0..10u8 {
            let t = format!("{d}{c}");
            if kpii::bizno_ok(&dv(&t)) {
                return format!("{}-{}-{}", &t[..3], &t[3..5], &t[5..]);
            }
        }
    }
}

pub fn passport(r: &mut Rng) -> String {
    let l = r.pick(&["M", "M", "S", "R", "G", "D"]);
    if r.chance(0.5) {
        format!("{l}{}", r.digits(8))
    } else {
        let c = (b'A' + r.below(26) as u8) as char;
        format!("{l}{}{c}{}", r.digits(3), r.digits(4))
    }
}

pub const REGIONS: &[&str] = &["서울", "부산", "경기", "강원", "충북", "충남", "전북", "전남", "경북", "경남", "제주", "대구", "인천", "광주", "대전", "울산"];

pub fn license(r: &mut Rng) -> String {
    if r.chance(0.5) {
        let code = r.pick(&["11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "28"]);
        format!("{code}-{}-{}-{}", r.digits(2), r.digits(6), r.digits(2))
    } else {
        format!("{} {}-{}-{}", r.pick(REGIONS), r.digits(2), r.digits(6), r.digits(2))
    }
}

pub fn plate(r: &mut Rng) -> String {
    let l = r.pick(&["가", "나", "다", "라", "마", "거", "너", "더", "러", "머", "버", "서", "어", "저", "고", "노", "도", "로", "모", "보", "소", "오", "조", "구", "누", "두", "루", "무", "부", "수", "우", "주", "하", "허", "호", "배"]);
    let n = if r.chance(0.5) { r.range(10, 99).to_string() } else { r.range(100, 699).to_string() };
    match r.below(3) {
        0 => format!("{n}{l}{}", r.range(1000, 9999)),
        1 => format!("{} {n}{l} {}", r.pick(REGIONS), r.range(1000, 9999)),
        _ => format!("{n}{l} {}", r.range(1000, 9999)),
    }
}

pub fn ip(r: &mut Rng) -> String {
    if r.chance(0.7) {
        format!("{}.{}.{}.{}", r.range(1, 223), r.below(256), r.below(256), r.range(1, 254))
    } else if r.chance(0.5) {
        (0..8).map(|_| format!("{:x}", r.below(65536))).collect::<Vec<_>>().join(":")
    } else {
        format!("2001:db8:{:x}::{:x}:{:x}", r.below(65536), r.range(1, 65535), r.range(1, 65535))
    }
}

pub const SIGUNGU: &[&str] = &["강남구", "서초구", "영등포구", "마포구", "성남시 분당구", "수원시 팔달구", "해운대구", "수성구", "남동구", "유성구", "청주시 상당구", "전주시 완산구", "제주시", "춘천시", "포항시 북구", "양평군"];
pub const SIDO: &[&str] = &["서울특별시", "서울", "경기도", "부산광역시", "대구광역시", "인천광역시", "대전광역시", "충청북도", "전북특별자치도", "제주특별자치도", "강원특별자치도", "경상북도"];
pub const ROADS: &[&str] = &["테헤란로", "세종대로", "올림픽로35길", "영등포로3길", "봉은사로86길", "판교역로", "중앙로1번길", "해운대해변로", "동대구로", "남부순환로", "가로수길", "월드컵북로"];
pub const DONGS: &[&str] = &["역삼동", "서교동", "정자동", "봉명리", "종로1가", "우동", "신림동", "용두리"];

/// (address, start of the hidden part in bytes)
pub fn address(r: &mut Rng) -> (String, usize) {
    let mut s = String::new();
    if r.chance(0.8) {
        s.push_str(r.pick(SIDO));
        s.push(' ');
    }
    s.push_str(r.pick(SIGUNGU));
    s.push(' ');
    if r.chance(0.75) {
        s.push_str(r.pick(ROADS));
        s.push(' ');
        let cut = s.len();
        s.push_str(&r.range(1, 999).to_string());
        if r.chance(0.2) {
            s.push_str(&format!("-{}", r.range(1, 30)));
        }
        match r.below(4) {
            0 => s.push_str(&format!(", {}동 {}호", r.range(101, 120), r.range(101, 2504))),
            1 => s.push_str(&format!(" {}층", r.range(1, 30))),
            2 => s.push_str(&format!(" ({})", r.pick(DONGS))),
            _ => {}
        }
        (s, cut)
    } else {
        s.push_str(r.pick(DONGS));
        s.push(' ');
        let cut = s.len();
        s.push_str(&format!("{}-{}", r.range(1, 999), r.range(1, 99)));
        if r.chance(0.3) {
            s.push_str("번지");
        }
        (s, cut)
    }
}

const SUR: &[&str] = &["김", "이", "박", "최", "정", "강", "조", "윤", "장", "임", "한", "오", "서", "신", "권", "황", "안", "송", "류", "전", "홍", "고", "문", "양", "손", "배", "백", "허", "남궁", "선우", "제갈", "황보"];
const GIVEN: &[&str] = &["민", "서", "지", "현", "준", "우", "수", "영", "하", "은", "도", "윤", "진", "호", "연", "주", "성", "재", "혁", "아", "예", "나", "경", "희", "철", "동", "길", "태", "정", "원"];

pub fn name(r: &mut Rng) -> String {
    let s = r.pick(SUR);
    let g1 = r.pick(GIVEN);
    let g2 = r.pick(GIVEN);
    if s.chars().count() == 2 || r.chance(0.08) { format!("{s}{g1}") } else { format!("{s}{g1}{g2}") }
}

// ---------------------------------------------------------------- look-alikes

pub fn ean13_880(r: &mut Rng) -> String {
    let b = format!("880{}", r.digits(9));
    let s: u32 = dv(&b).iter().enumerate().map(|(i, &x)| x as u32 * if i % 2 == 1 { 3 } else { 1 }).sum();
    format!("{b}{}", (10 - s % 10) % 10)
}

pub fn isbn13(r: &mut Rng, hyphen: bool) -> String {
    let b = format!("{}89{}", r.pick(&["978", "979"]), r.digits(7));
    let s: u32 = dv(&b).iter().enumerate().map(|(i, &x)| x as u32 * if i % 2 == 1 { 3 } else { 1 }).sum();
    let n = format!("{b}{}", (10 - s % 10) % 10);
    if hyphen { format!("{}-{}-{}-{}-{}", &n[..3], &n[3..5], &n[5..9], &n[9..12], &n[12..]) } else { n }
}
