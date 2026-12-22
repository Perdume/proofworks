//! Context words: the nearest one before a candidate decides.

use crate::chars::ceil_boundary;

/// How far back (bytes) context words are looked for: about 16 Hangul syllables.
pub(crate) const WINDOW: usize = 48;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Ctx {
    Pos,
    Neg,
    None,
}

/// Words that say a number is NOT personal data. Shared by every numeric kind.
pub(crate) const NEG: &[&str] = &[
    "주문", "운송장", "송장", "택배", "등기번호", "바코드", "상품", "품번", "모델", "일련번호", "시리얼", "serial",
    "쿠폰", "승인번호", "결제번호", "거래번호", "접수번호", "예약번호", "티켓", "사건번호", "isbn", "회원번호",
    "고객번호", "학번", "사번", "관리번호", "문서번호", "우편번호", "invoice", "order", "tracking", "sku", "버전",
    "version", "ver.", "코드", "인증번호", "otp", "좌석", "제조번호",
];

pub(crate) const RRN: &[&str] = &["주민", "등록번호", "생년월일", "rrn", "jumin"];
pub(crate) const FRN: &[&str] = &["외국인", "주민", "등록번호", "체류", "rrn", "jumin"];
pub(crate) const PHONE: &[&str] = &[
    "전화", "연락처", "연락", "휴대", "핸드폰", "폰", "tel", "phone", "mobile", "hp", "팩스", "fax", "문자", "카톡",
];
pub(crate) const CARD: &[&str] = &["카드", "card", "신용", "체크", "visa", "master"];
pub(crate) const ACCOUNT: &[&str] = &[
    "계좌", "입금", "송금", "이체", "예금주", "은행", "뱅크", "bank", "account", "농협", "국민", "신한", "우리",
    "하나", "기업", "카카오", "토스", "케이뱅크", "새마을", "신협", "우체국", "수협", "산업", "씨티", "sc제일",
    "부산", "대구", "경남", "광주", "전북", "제주", "저축", "증권", "환불", "가상계좌",
];
pub(crate) const BIZ: &[&str] = &["사업자", "법인", "상호", "biz"];
pub(crate) const PASSPORT: &[&str] = &["여권", "passport"];
pub(crate) const LICENSE: &[&str] = &["면허", "license", "licence"];
pub(crate) const PLATE: &[&str] = &["차량", "차번", "번호판", "자동차", "주차", "car"];
pub(crate) const IP: &[&str] = &["ip", "아이피", "접속", "서버", "host", "addr"];
pub(crate) const ADDRESS: &[&str] =
    &["주소", "배송지", "거주지", "주거지", "자택", "소재지", "수령지", "사는 곳", "사는곳", "address", "집"];

/// A 4096-bit filter over the first two bytes of every word in a list, so
/// that a position whose first two bytes start no word costs one lookup.
pub(crate) struct Filter([u64; 64]);

const fn key(b0: u8, b1: u8) -> usize {
    let x = ((b0.to_ascii_lowercase() as u64) << 8) | b1.to_ascii_lowercase() as u64;
    (x.wrapping_mul(2_654_435_761) % 4093) as usize
}

pub(crate) const fn filter(lists: &[&[&str]]) -> Filter {
    let mut f = [0u64; 64];
    let mut i = 0;
    while i < lists.len() {
        let mut j = 0;
        while j < lists[i].len() {
            let w = lists[i][j].as_bytes();
            let k = key(w[0], if w.len() > 1 { w[1] } else { 0 });
            f[k / 64] |= 1 << (k % 64);
            j += 1;
        }
        i += 1;
    }
    Filter(f)
}

impl Filter {
    #[inline]
    fn may(&self, b0: u8, b1: u8) -> bool {
        let k = key(b0, b1);
        self.0[k / 64] & (1 << (k % 64)) != 0
    }
}

const LONGEST: usize = 16;

#[inline]
fn eq_ci(a: &[u8], w: &[u8]) -> bool {
    a.len() >= w.len() && a[..w.len()].iter().zip(w).all(|(x, y)| x.to_ascii_lowercase() == *y)
}

/// The nearest word of `pos` (positive) or [`NEG`] in `win`: the one that ends last.
fn nearest(win: &[u8], pos: &[&str], pf: &Filter) -> Ctx {
    let mut best = Ctx::None;
    let mut best_end = 0;
    let mut j = win.len();
    while j > 0 {
        j -= 1;
        if (win[j] & 0xC0) == 0x80 {
            continue;
        }
        if best != Ctx::None && j + LONGEST <= best_end {
            break;
        }
        let b1 = if j + 1 < win.len() { win[j + 1] } else { 0 };
        let rest = &win[j..];
        if pf.may(win[j], b1) {
            for w in pos {
                if eq_ci(rest, w.as_bytes()) && j + w.len() >= best_end {
                    best_end = j + w.len();
                    best = Ctx::Pos;
                }
            }
        }
        if NEG_F.may(win[j], b1) {
            for w in NEG {
                if eq_ci(rest, w.as_bytes()) && j + w.len() > best_end {
                    best_end = j + w.len();
                    best = Ctx::Neg;
                }
            }
        }
    }
    best
}

const NEG_F: Filter = filter(&[NEG]);

/// Filters for the positive lists.
pub(crate) const RRN_F: Filter = filter(&[RRN]);
pub(crate) const FRN_F: Filter = filter(&[FRN]);
pub(crate) const PHONE_F: Filter = filter(&[PHONE]);
pub(crate) const CARD_F: Filter = filter(&[CARD]);
pub(crate) const ACCOUNT_F: Filter = filter(&[ACCOUNT]);
pub(crate) const BIZ_F: Filter = filter(&[BIZ]);
pub(crate) const PASSPORT_F: Filter = filter(&[PASSPORT]);
pub(crate) const LICENSE_F: Filter = filter(&[LICENSE]);
pub(crate) const PLATE_F: Filter = filter(&[PLATE]);
pub(crate) const IP_F: Filter = filter(&[IP]);
pub(crate) const ADDRESS_F: Filter = filter(&[ADDRESS]);

fn filter_of(pos: &[&str]) -> &'static Filter {
    // the lists are statics, so their addresses identify them
    let p = pos.as_ptr();
    for (l, f) in [
        (RRN, &RRN_F),
        (FRN, &FRN_F),
        (PHONE, &PHONE_F),
        (CARD, &CARD_F),
        (ACCOUNT, &ACCOUNT_F),
        (BIZ, &BIZ_F),
        (PASSPORT, &PASSPORT_F),
        (LICENSE, &LICENSE_F),
        (PLATE, &PLATE_F),
        (IP, &IP_F),
        (ADDRESS, &ADDRESS_F),
    ] {
        if core::ptr::eq(l.as_ptr(), p) {
            return f;
        }
    }
    &ALL_F
}

const ALL_F: Filter = Filter([u64::MAX; 64]);

/// The `WINDOW` bytes before `start` on the same line.
fn window(b: &[u8], lo: usize, start: usize) -> &[u8] {
    let mut s = ceil_boundary(b, start.saturating_sub(WINDOW).max(lo));
    if let Some(nl) = b[s..start].iter().rposition(|&c| c == b'\n') {
        s += nl + 1;
    }
    &b[s..start]
}

/// The context of a candidate starting at `start`: the nearest context word in
/// the [`window`] before it (positive words `pos`, or the shared negative
/// words), else the `hint` (a table header).
pub(crate) fn context(b: &[u8], lo: usize, start: usize, hint: &[u8], pos: &[&str]) -> Ctx {
    let pf = filter_of(pos);
    match nearest(window(b, lo, start), pos, pf) {
        Ctx::None if !hint.is_empty() => nearest(hint, pos, pf),
        c => c,
    }
}

/// Whose registration number a label names. 주민등록번호 and 법인등록번호 have the same shape.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Owner {
    Person,
    Company,
    /// No such label, a bare 등록번호, or one for both (`주민(법인)등록번호`).
    Unknown,
}

/// What a label ending in 번호 is made of besides the words that say whose it is.
const LABEL_PARTS: &[&str] = &["번호", "등록", "등기", "사업자", " ", "(", ")", "/", "·", ","];

/// The label that ends with the last 번호 of `t`: its owner and its start and end.
fn last_label(t: &[u8]) -> Option<(Owner, usize, usize)> {
    let end = t.windows(6).rposition(|w| w == "번호".as_bytes())? + 6;
    let (mut s, mut person, mut company) = (end, false, false);
    loop {
        let has = |w: &&str| t[..s].ends_with(w.as_bytes());
        if let Some(w) = ["주민", "외국인"].iter().find(|w| has(w)) {
            person = true;
            s -= w.len();
        } else if has(&"법인") {
            company = true;
            s -= 6;
        } else if let Some(w) = LABEL_PARTS.iter().find(|w| has(w)) {
            s -= w.len();
        } else {
            break;
        }
    }
    let owner = match (person, company) {
        (true, false) => Owner::Person,
        (false, true) => Owner::Company,
        _ => Owner::Unknown,
    };
    Some((owner, s, end))
}

/// [`context`] of a resident (`foreign`: a foreigner's) number, and whose number the label
/// before it or the header says it is.
pub(crate) fn registration(b: &[u8], lo: usize, start: usize, hint: &[u8], foreign: bool) -> (Ctx, Owner) {
    let win = window(b, lo, start);
    // a label belongs to the first number after it
    let near = last_label(win).filter(|l| win[l.2..].iter().filter(|c| c.is_ascii_digit()).count() < 6);
    // a header names all that its column holds (`주민번호/학번`)
    let mut header = Owner::Unknown;
    let mut t = hint;
    while let Some((o, s, _)) = last_label(t) {
        header = match (header, o) {
            (Owner::Unknown, o) | (o, Owner::Unknown) => o,
            (a, b) if a == b => a,
            _ => {
                header = Owner::Unknown;
                break;
            }
        };
        t = &t[..s];
    }
    let (pos, pf) = if foreign { (FRN, &FRN_F) } else { (RRN, &RRN_F) };
    let ctx = match nearest(win, pos, pf) {
        Ctx::None if header == Owner::Person => Ctx::Pos,
        Ctx::None => nearest(hint, pos, pf),
        c => c,
    };
    let owner = near.map_or(Owner::Unknown, |l| l.0);
    (ctx, if owner == Owner::Unknown { header } else { owner })
}

/// Does one of `words` appear within `len` bytes after `end` on the same line?
pub(crate) fn after_has(b: &[u8], hi: usize, end: usize, len: usize, words: &[&str]) -> bool {
    let mut e = (end + len).min(hi);
    while e < hi && (b[e] & 0xC0) == 0x80 {
        e += 1;
    }
    let mut win = &b[end..e];
    if let Some(nl) = win.iter().position(|&c| c == b'\n') {
        win = &win[..nl];
    }
    (0..win.len()).any(|j| words.iter().any(|w| eq_ci(&win[j..], w.as_bytes())))
}
