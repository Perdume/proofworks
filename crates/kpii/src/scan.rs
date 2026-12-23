//! The scanner: one pass over the bytes, matchers fire at token starts.

use alloc::vec::Vec;

use crate::chars::*;
use crate::check::{bizno_ok, card_iin_ok, company_ok, ean13_ok, luhn_ok, rrn_check_ok, valid_date};
use crate::context::{self, Ctx, Owner};
use crate::{Confidence, Finding, Kind, Options, Reason};

pub(crate) struct Scanner<'a> {
    pub b: &'a [u8],
    pub lo: usize,
    pub hi: usize,
    pub hint: &'a [u8],
    pub opts: &'a Options,
    pub out: Vec<Finding>,
}

impl<'a> Scanner<'a> {
    #[inline]
    pub fn on(&self, k: Kind) -> bool {
        self.opts.kinds.has(k)
    }

    pub fn push(&mut self, start: usize, end: usize, kind: Kind, confidence: Confidence, reason: Reason, detail: usize) {
        if self.on(kind) && confidence >= self.opts.min_confidence {
            self.out.push(Finding { start, end, kind, confidence, reason, detail });
        }
    }

    pub fn ctx(&self, start: usize, pos: &[&str]) -> Ctx {
        context::context(self.b, self.lo, start, self.hint, pos)
    }
}

/// Scan `text[lo..hi]`; context words are looked for inside that range and in `hint`.
pub(crate) fn scan_region(text: &str, lo: usize, hi: usize, hint: &str, opts: &Options) -> Vec<Finding> {
    let Some(f) = crate::fold::fold(&text[lo..hi]) else { return scan_ascii(text, lo, hi, hint, opts) };
    let b = &text.as_bytes()[lo..hi];
    let mut out = scan_ascii(&f.text, 0, f.text.len(), hint, opts);
    for x in &mut out {
        let (start, end) = f.span(b, x.start, x.end);
        if x.detail > 0 {
            x.detail = f.span(b, x.start, x.start + x.detail).1 - start;
        }
        (x.start, x.end) = (lo + start, lo + end);
    }
    out
}

/// [`scan_region`] of a text whose numbers are written in ASCII.
fn scan_ascii(text: &str, lo: usize, hi: usize, hint: &str, opts: &Options) -> Vec<Finding> {
    let b = text.as_bytes();
    let mut s = Scanner { b, lo, hi, hint: hint.as_bytes(), opts, out: Vec::new() };
    let mut i = lo;
    let mut prev_hangul = matches!(char_before(b, lo, i), Some((p, _)) if is_hangul(p));
    while i < hi {
        let c = b[i];
        if c >= 0x80 {
            let (ch, l) = decode(b, i);
            let h = is_hangul(ch);
            if h && !prev_hangul {
                crate::name::names_at(&mut s, i);
            }
            prev_hangul = h;
            i += l;
            continue;
        }
        prev_hangul = false;
        if c.is_ascii_digit() {
            if i == lo || !b[i - 1].is_ascii_digit() {
                numeric(&mut s, i);
            }
            i += 1;
        } else {
            match c {
                b'@' => email(&mut s, i),
                b'+' => intl_phone(&mut s, i),
                b'(' => {
                    if is_digit(b, hi, i + 1) && b[i + 1] == b'0' {
                        phone(&mut s, i + 1, true);
                    }
                }
                b'A'..=b'Z' => passport(&mut s, i),
                _ => {}
            }
            if c.is_ascii_hexdigit() || c == b':' {
                ipv6(&mut s, i);
            }
            i += 1;
        }
    }
    let mut out = s.out;
    resolve(&mut out);
    out
}

/// Keep a non-overlapping subset: within each chain of overlapping candidates,
/// prefer higher confidence, then the longer span, then the earlier start.
pub(crate) fn resolve(v: &mut Vec<Finding>) {
    if v.len() < 2 {
        return;
    }
    v.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
    let mut kept: Vec<Finding> = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        // a cluster: candidates connected by overlap
        let mut j = i + 1;
        let mut reach = v[i].end;
        while j < v.len() && v[j].start < reach {
            reach = reach.max(v[j].end);
            j += 1;
        }
        if j == i + 1 {
            kept.push(v[i]);
        } else {
            let mut c: Vec<Finding> = v[i..j].to_vec();
            c.sort_by(|a, b| {
                b.confidence
                    .cmp(&a.confidence)
                    .then((b.end - b.start).cmp(&(a.end - a.start)))
                    .then(a.start.cmp(&b.start))
                    .then(a.kind.cmp(&b.kind))
            });
            let base = kept.len();
            for f in c {
                if kept[base..].iter().all(|k| f.end <= k.start || k.end <= f.start) {
                    kept.push(f);
                }
            }
            kept[base..].sort_by_key(|f| f.start);
        }
        i = j;
    }
    *v = kept;
}

fn digits_of(b: &[u8], s: usize, e: usize, out: &mut [u8]) -> usize {
    let mut n = 0;
    for &c in &b[s..e] {
        if c.is_ascii_digit() {
            if n < out.len() {
                out[n] = c - b'0';
            }
            n += 1;
        }
    }
    n
}

fn numeric(s: &mut Scanner, i: usize) {
    if s.on(Kind::Ip) {
        ipv4(s, i);
        ipv6(s, i);
    }
    if s.on(Kind::Address) {
        crate::addr::address_at(s, i);
    }
    if !left_ok(s.b, s.lo, i) {
        return;
    }
    if s.on(Kind::Rrn) || s.on(Kind::Frn) {
        rrn(s, i);
    }
    if s.on(Kind::Phone) && s.b[i] == b'0' {
        phone(s, i, false);
    }
    if s.on(Kind::Card) {
        card(s, i);
    }
    if s.on(Kind::Account) {
        account(s, i);
    }
    if s.on(Kind::BizNo) {
        bizno(s, i);
    }
    if s.on(Kind::License) {
        license(s, i);
    }
    if s.on(Kind::Plate) {
        plate(s, i);
    }
    if s.on(Kind::Phone) {
        excel_phone(s, i);
    }
    if s.on(Kind::Rrn) || s.on(Kind::Frn) {
        excel_rrn(s, i);
    }
}

// ---------------------------------------------------------------- 주민·외국인등록번호

fn rrn(s: &mut Scanner, i: usize) {
    let (b, hi) = (s.b, s.hi);
    let e1 = digit_run(b, hi, i);
    let (end, sep) = match e1 - i {
        13 => (float_end(b, hi, e1), Gap::None),
        6 => {
            let (sep, l) = gap(b, hi, e1);
            let e2 = digit_run(b, hi, e1 + l);
            if matches!(sep, Gap::None | Gap::Dot) || e2 - (e1 + l) != 7 {
                return;
            }
            (Some(e2), sep)
        }
        1 => match boxes(b, s.lo, hi, i) {
            Some((e, sep)) => (Some(e), sep),
            None => return,
        },
        _ => return,
    };
    let Some(end) = end.filter(|&e| sep == Gap::None || right_ok(b, hi, e)) else { return };
    let mut d = [0u8; 13];
    digits_of(b, i, end, &mut d);
    rrn_digits(s, i, end, &d, sep, false);
}

/// The right edge of a run of digits that may have been stored as a float (`9001011234568.0`).
fn float_end(b: &[u8], hi: usize, e: usize) -> Option<usize> {
    let zero = e + 2 <= hi && &b[e..e + 2] == b".0" && !is_digit(b, hi, e + 2) && right_ok(b, hi, e + 2);
    (zero || right_ok(b, hi, e)).then_some(e)
}

/// Thirteen digits set apart one by one, as in the boxes of a form: their end and what
/// stands after the sixth. `None` for a part of a longer row.
fn boxes(b: &[u8], lo: usize, hi: usize, i: usize) -> Option<(usize, Gap)> {
    let single = |p: usize| is_digit(b, hi, p) && !is_digit(b, hi, p + 1) && (p == lo || !b[p - 1].is_ascii_digit());
    let mut p = i;
    while p > lo && b[p - 1] == b' ' && i - p < 4 {
        p -= 1;
    }
    if p < i && p > lo && single(p - 1) {
        return None;
    }
    let mut sep = Gap::Wide;
    p = i;
    for k in 1..=13 {
        let (g, l) = gap(b, hi, p + 1);
        let spaces = g != Gap::None && l <= 3 && b[p + 1..p + 1 + l].iter().all(|&c| c == b' ');
        if k == 13 {
            return (!(spaces && single(p + 1 + l))).then_some((p + 1, sep));
        }
        if k == 6 && matches!(g, Gap::Dash | Gap::SpacedDash) {
            sep = g;
        } else if !spaces {
            return None;
        }
        p += 1 + l;
        if !single(p) {
            return None;
        }
    }
    None
}

/// Judge 13 digits as a registration number. `excel` is set for a table cell
/// under a 주민번호 column whose leading zeros were lost.
fn rrn_digits(s: &mut Scanner, i: usize, end: usize, d: &[u8; 13], sep: Gap, excel: bool) {
    let yy = d[0] as u32 * 10 + d[1] as u32;
    let mm = d[2] as u32 * 10 + d[3] as u32;
    let dd = d[4] as u32 * 10 + d[5] as u32;
    let g = d[6];
    let century = match g {
        1 | 2 | 5 | 6 => 1900,
        3 | 4 | 7 | 8 => 2000,
        9 | 0 => 1800,
        _ => return,
    };
    let year = century + yy;
    // the numbers began in 1968: nobody born before 1860 has one
    if !valid_date(year, mm, dd) || year < 1860 || year > s.opts.latest_birth_year as u32 {
        return;
    }
    let foreign = (5..=8).contains(&g);
    let kind = if foreign { Kind::Frn } else { Kind::Rrn };
    if !s.on(kind) {
        return;
    }
    let ok = rrn_check_ok(d, foreign);
    // 1800s births only with a valid check digit (they predate the reform anyway).
    if century == 1800 && !ok {
        return;
    }
    // Numbers issued since 2020-10 have random last six digits, so a check
    // digit that happens to match proves nothing for those birth dates.
    let post_reform = year > 2020 || (year == 2020 && mm >= 10);
    let evidence = ok && !post_reform;
    let dash = matches!(sep, Gap::Dash | Gap::SpacedDash);
    let (mut ctx, owner) = context::registration(s.b, s.lo, i, s.hint, foreign);
    // 법인등록번호 has the same shape and a check digit of its own. Under its label only a number
    // that fails that one and passes ours is a person's. Without a label it is told by the two
    // digits only where the person would be born in 1911-1928: the random digits of a number
    // issued since 2020-10 are a company's one time in ten.
    let company = company_ok(d);
    match owner {
        Owner::Company if !evidence || company => return,
        Owner::Company => ctx = Ctx::Neg,
        Owner::Unknown if company && !ok && century == 1900 => return,
        _ if ctx == Ctx::Neg && !excel && !(dash && evidence) => return,
        _ => {}
    }
    let pos = ctx == Ctx::Pos;
    if sep == Gap::Wide && !pos {
        return;
    }
    // Korean product barcodes (EAN-13, prefix 880) read as 1988 birth dates.
    if sep == Gap::None && !pos && d[0] == 8 && d[1] == 8 && d[2] == 0 && ean13_ok(d) {
        return;
    }
    let (conf, reason) = if excel {
        (if evidence { Confidence::High } else { Confidence::Medium }, Reason::ExcelZero)
    } else if pos {
        (Confidence::High, if ok { Reason::RrnChecksum } else { Reason::RrnNoChecksum })
    } else if ctx == Ctx::Neg {
        // the check digit against another word (`고객번호 900101-1234568`)
        (Confidence::Medium, Reason::RrnChecksum)
    } else if sep != Gap::None {
        // 900101-1234567: the separator says "registration number"
        (if evidence { Confidence::High } else { Confidence::Medium }, if ok { Reason::RrnChecksum } else { Reason::RrnNoChecksum })
    } else if evidence && century != 1800 {
        (Confidence::High, Reason::RrnChecksum)
    } else {
        // 13 bare digits without a check digit or a context word: could be an
        // order or tracking number that starts with a date
        (Confidence::Low, if ok { Reason::RrnChecksum } else { Reason::RrnNoChecksum })
    };
    s.push(i, end, kind, conf, reason, 0);
}

/// A cell under a 주민번호 header that the spreadsheet stored as a number, without the
/// leading zeros of a birth date in 2000-2009: 12 digits, for 2000 itself 11 or 10.
fn excel_rrn(s: &mut Scanner, i: usize) {
    if s.hint.is_empty() || i != s.lo {
        return;
    }
    let e = digit_run(s.b, s.hi, i);
    let n = e - i;
    if !(10..=12).contains(&n) || !(e == s.hi || &s.b[e..s.hi] == b".0") {
        return;
    }
    let mut d = [0u8; 13];
    digits_of(s.b, i, e, &mut d[13 - n..]);
    let (ctx, owner) = context::registration(s.b, s.lo, i, s.hint, false);
    // the shorter ones look like phone and business numbers: the header must say whose it is
    if ctx == Ctx::Pos && (n == 12 || (owner == Owner::Person && matches!(d[6], 3 | 4 | 7 | 8))) {
        rrn_digits(s, i, e, &d, Gap::None, true);
    }
}

// ---------------------------------------------------------------- 전화번호

struct PhoneMatch {
    end: usize,
    mobile: bool,
    seps: bool,
    paren: bool,
}

/// Parse a national number at `j`. With `implicit_zero` the leading 0 was
/// dropped (`+82 10-...`).
fn parse_phone(b: &[u8], hi: usize, j: usize, implicit_zero: bool, paren: bool) -> Option<PhoneMatch> {
    let mut p = j;
    if !implicit_zero {
        if p >= hi || b[p] != b'0' {
            return None;
        }
        p += 1;
    }
    let at = |k: usize| if k < hi { b[k] } else { 0 };
    // area code without its leading 0; (digits, fixed 4-digit middle, mobile)
    let (alen, fixed4, mobile) = match at(p) {
        b'1' if b"016789".contains(&at(p + 1)) => (2, at(p + 1) == b'0', true),
        b'2' => (1, false, false),
        b'3' if b"123".contains(&at(p + 1)) => (2, false, false),
        b'4' if b"1234".contains(&at(p + 1)) => (2, false, false),
        b'5' if b"0".contains(&at(p + 1)) && b"2345678".contains(&at(p + 2)) => (3, true, false),
        b'5' if b"12345".contains(&at(p + 1)) => (2, false, false),
        b'6' if b"1234".contains(&at(p + 1)) => (2, false, false),
        b'7' if at(p + 1) == b'0' => (2, true, false),
        _ => return None,
    };
    let area_end = p + alen;
    if area_end > hi || !b[p..area_end].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let run_end = digit_run(b, hi, j);
    let mut seps = false;
    let mut used_paren = false;
    let (mid, end) = if run_end > area_end {
        let rest = run_end - area_end;
        if rest == 7 || rest == 8 {
            (rest - 4, run_end)
        } else if rest == 3 || rest == 4 {
            let (g, l) = gap(b, hi, run_end);
            if matches!(g, Gap::None | Gap::Wide) {
                return None;
            }
            let e = digit_run(b, hi, run_end + l);
            if e - (run_end + l) != 4 {
                return None;
            }
            seps = true;
            (rest, e)
        } else {
            return None;
        }
    } else {
        // separator after the area code
        let (g, mut l) = gap(b, hi, area_end);
        if paren && at(area_end) == b')' {
            l = 1 + gap(b, hi, area_end + 1).1;
            used_paren = true;
        } else if matches!(g, Gap::None | Gap::Wide) {
            return None;
        }
        seps = true;
        let ms = area_end + l;
        let me = digit_run(b, hi, ms);
        let ml = me - ms;
        if ml == 3 || ml == 4 {
            let (g, l2) = gap(b, hi, me);
            if matches!(g, Gap::None | Gap::Wide) {
                return None;
            }
            let e = digit_run(b, hi, me + l2);
            if e - (me + l2) != 4 {
                return None;
            }
            (ml, e)
        } else if ml == 7 || ml == 8 {
            (ml - 4, me)
        } else {
            return None;
        }
    };
    if fixed4 && mid != 4 {
        return None;
    }
    if !right_ok(b, hi, end) {
        return None;
    }
    Some(PhoneMatch { end, mobile, seps, paren: used_paren })
}

/// Phone at `i` (a `0`). `paren`: the number is preceded by `(` at `i - 1`.
pub(crate) fn phone(s: &mut Scanner, i: usize, paren: bool) {
    if !s.on(Kind::Phone) {
        return;
    }
    let Some(m) = parse_phone(s.b, s.hi, i, false, paren) else { return };
    if paren && !m.paren {
        return; // `(010-1234-5678)`: the plain match at `i` covers it
    }
    let start = if paren { i - 1 } else { i };
    if paren && !left_ok(s.b, s.lo, start) {
        return;
    }
    let ctx = s.ctx(start, context::PHONE);
    let reason = if m.mobile { Reason::Mobile } else { Reason::Landline };
    let conf = match (m.mobile, m.seps, ctx) {
        (_, _, Ctx::Pos) => Confidence::High,
        (true, true, _) => Confidence::High,
        (_, false, Ctx::Neg) => return,
        (false, true, Ctx::Neg) => Confidence::Low,
        (true, false, _) => Confidence::Medium,
        (false, true, _) => Confidence::Medium,
        (false, false, _) => Confidence::Low,
    };
    s.push(start, m.end, Kind::Phone, conf, reason, 0);
}

/// `+82 10-1234-5678`, `+82-2-123-4567`, `+82 (0)10 ...`, `+821012345678`.
fn intl_phone(s: &mut Scanner, i: usize) {
    let (b, hi) = (s.b, s.hi);
    if !s.on(Kind::Phone) || i + 3 > hi || &b[i + 1..i + 3] != b"82" {
        return;
    }
    if i > s.lo && is_word(b[i - 1]) {
        return;
    }
    let mut p = i + 3;
    if p + 4 <= hi && matches!(b[p], b'-' | b' ' | b'.') && &b[p + 1..p + 4] == b"(0)" {
        p += 1;
    }
    if p + 3 <= hi && &b[p..p + 3] == b"(0)" {
        p += 3;
    }
    match gap(b, hi, p) {
        (Gap::Wide, _) => return,
        (_, l) => p += l,
    }
    let zero = p < hi && b[p] == b'0';
    if let Some(m) = parse_phone(b, hi, p, !zero, false) {
        let reason = Reason::Intl;
        s.push(i, m.end, Kind::Phone, if m.mobile || m.seps { Confidence::High } else { Confidence::Medium }, reason, 0);
    }
}

/// A cell under a phone header that a spreadsheet stored as a number:
/// `1012345678` (010-1234-5678 without its 0).
fn excel_phone(s: &mut Scanner, i: usize) {
    if s.hint.is_empty() || i != s.lo {
        return;
    }
    let (b, hi) = (s.b, s.hi);
    let e = digit_run(b, hi, i);
    if e != hi || b[i] == b'0' {
        return;
    }
    let n = e - i;
    let ok = match b[i] {
        b'1' => n == 10 && b[i + 1] == b'0' || n == 9 && b"16789".contains(&b[i + 1]),
        b'2' => n == 8 || n == 9,
        b'3'..=b'6' => n == 9 || n == 10,
        b'7' => n == 10 && b[i + 1] == b'0',
        _ => false,
    };
    if ok && s.ctx(i, context::PHONE) == Ctx::Pos {
        s.push(i, e, Kind::Phone, Confidence::Medium, Reason::ExcelZero, 0);
    }
}

// ---------------------------------------------------------------- 카드번호

const DASHES: &[Gap] = &[Gap::Dash, Gap::SpacedDash];
const DASHES_OR_SPACE: &[Gap] = &[Gap::Dash, Gap::SpacedDash, Gap::Space];

/// Digit groups separated by one uniform separator of `seps`, or none.
fn groups(b: &[u8], hi: usize, i: usize, seps: &[Gap], out: &mut [(usize, usize)]) -> usize {
    let mut n = 0;
    let mut p = i;
    let mut sep = Gap::None;
    loop {
        let e = digit_run(b, hi, p);
        out[n] = (p, e);
        n += 1;
        let (g, l) = gap(b, hi, e);
        if n == out.len() || !seps.contains(&g) || (n > 1 && g != sep) {
            break;
        }
        sep = g;
        p = e + l;
    }
    n
}

fn card(s: &mut Scanner, i: usize) {
    let (b, hi) = (s.b, s.hi);
    let mut g = [(0, 0); 5];
    let n = groups(b, hi, i, DASHES_OR_SPACE, &mut g);
    let mut lens = [0usize; 5];
    for k in 0..n {
        lens[k] = g[k].1 - g[k].0;
    }
    const LAYOUTS: [&[usize]; 4] = [&[4, 4, 4, 4, 3], &[4, 4, 4, 4], &[4, 6, 5], &[4, 6, 4]];
    // (end, grouped) if the groups up to `k` are a card
    let card = |k: usize| {
        let mut d = [0u8; 19];
        let nd = digits_of(b, i, g[k].1, &mut d);
        let d = &d[..nd];
        (right_ok(b, hi, g[k].1) && luhn_ok(d) && card_iin_ok(d)).then_some((g[k].1, k > 0))
    };
    let end = if (13..=19).contains(&lens[0]) {
        card(0)
    } else {
        // a fifth group that does not belong to the number may be its security code
        LAYOUTS.iter().filter(|l| l.len() <= n && lens.starts_with(l)).find_map(|l| card(l.len() - 1))
    };
    let Some((end, grouped)) = end else { return };
    let conf = match s.ctx(i, context::CARD) {
        Ctx::Neg => return,
        Ctx::Pos => Confidence::High,
        Ctx::None if grouped => Confidence::Medium,
        Ctx::None => Confidence::Low,
    };
    s.push(i, end, Kind::Card, conf, Reason::CardLuhn, 0);
}

// ---------------------------------------------------------------- 계좌번호

/// Dash layouts banks print (digits per group).
const BANK_LAYOUTS: &[&[usize]] = &[
    &[3, 2, 6],    // SC제일, 신한(구)
    &[3, 3, 6],    // 신한, 케이뱅크
    &[4, 3, 6],    // 우리
    &[3, 6, 5],    // 하나
    &[6, 2, 6],    // 국민, 농협, 우체국
    &[3, 2, 4, 3], // 국민(구)
    &[3, 4, 4, 2], // 농협
    &[3, 6, 2, 3], // 기업
    &[4, 2, 7],    // 카카오뱅크
    &[4, 4, 4],    // 토스뱅크
    &[4, 2, 6, 1], // 새마을금고
    &[3, 6, 3],    // 씨티
    &[3, 4, 4, 3], // 지방은행
    &[3, 2, 6, 1], // 수협
];

fn account(s: &mut Scanner, i: usize) {
    let (b, hi) = (s.b, s.hi);
    let mut g = [(0, 0); 5];
    let n = groups(b, hi, i, DASHES, &mut g);
    let end = g[n - 1].1;
    if !right_ok(b, hi, end) {
        return;
    }
    let mut lens_a = [0usize; 5];
    for k in 0..n {
        lens_a[k] = g[k].1 - g[k].0;
    }
    let lens = &lens_a[..n];
    let total: usize = lens.iter().sum();
    if n == 1 {
        if !(10..=14).contains(&total) {
            return;
        }
    } else if !(10..=16).contains(&total) || lens.iter().any(|&l| l == 0) {
        return;
    }
    // shapes that belong to other kinds
    if lens == [3, 2, 5] || lens == [2, 2, 6, 2] || lens == [6, 7] {
        return;
    }
    if b[i] == b'0' && parse_phone(b, hi, i, false, false).is_some() {
        return; // a phone number
    }
    let known = BANK_LAYOUTS.iter().any(|l| *l == lens);
    let ctx = s.ctx(i, context::ACCOUNT);
    let after = context::after_has(b, hi, end, 18, &["은행", "뱅크", "농협", "국민", "신한", "우리", "하나", "기업", "카카오", "토스", "새마을", "신협", "우체국", "예금주"]);
    let pos = ctx == Ctx::Pos || (ctx == Ctx::None && after);
    if ctx == Ctx::Neg {
        return;
    }
    let (conf, reason) = match (pos, known, n) {
        (true, true, _) => (Confidence::High, Reason::AccountBank),
        (true, false, _) => (Confidence::Medium, Reason::AccountContext),
        (false, true, _) => (Confidence::Low, Reason::FormatOnly),
        (false, false, _) => return,
    };
    s.push(i, end, Kind::Account, conf, reason, 0);
}

// ---------------------------------------------------------------- 사업자등록번호

fn bizno(s: &mut Scanner, i: usize) {
    let (b, hi) = (s.b, s.hi);
    let mut g = [(0, 0); 3];
    let n = groups(b, hi, i, DASHES, &mut g);
    let mut la = [0usize; 3];
    for k in 0..n {
        la[k] = g[k].1 - g[k].0;
    }
    let lens = &la[..n];
    let end = g[n - 1].1;
    if !(lens == [3, 2, 5] || lens == [10]) || !right_ok(b, hi, end) {
        return;
    }
    let mut d = [0u8; 10];
    digits_of(b, i, end, &mut d);
    if !bizno_ok(&d) {
        return;
    }
    let ctx = s.ctx(i, context::BIZ);
    let conf = match (ctx, n) {
        (Ctx::Neg, _) => return,
        (Ctx::Pos, _) => Confidence::High,
        (_, 3) => Confidence::Medium,
        _ => Confidence::Low,
    };
    s.push(i, end, Kind::BizNo, conf, Reason::BizChecksum, 0);
}

// ---------------------------------------------------------------- 운전면허번호

pub(crate) const REGIONS: &[&str] = &[
    "서울", "부산", "경기", "강원", "충북", "충남", "전북", "전남", "경북", "경남", "제주", "대구", "인천", "광주", "대전",
    "울산", "세종",
];

/// The region word (and one optional space) right before `i`: its start.
fn region_before(b: &[u8], lo: usize, i: usize) -> Option<usize> {
    let mut e = i;
    if e > lo && b[e - 1] == b' ' {
        e -= 1;
    }
    let st = hangul_run_start(b, lo, e);
    if st + 6 == e && REGIONS.iter().any(|r| eq(&b[st..e], r)) && !matches!(char_before(b, lo, st), Some((c, _)) if is_hangul(c)) {
        Some(st)
    } else {
        None
    }
}

fn license(s: &mut Scanner, i: usize) {
    let (b, hi) = (s.b, s.hi);
    let mut g = [(0, 0); 4];
    let n = groups(b, hi, i, DASHES_OR_SPACE, &mut g);
    let mut lens = [0usize; 4];
    for k in 0..n {
        lens[k] = g[k].1 - g[k].0;
    }
    if !(lens[..4] == [2, 2, 6, 2] || lens[..3] == [2, 6, 2] || (n == 1 && lens[0] == 12)) {
        return;
    }
    let ctx = s.ctx(i, context::LICENSE);
    if ctx == Ctx::Neg {
        return;
    }
    let (start, end) = if n >= 4 && lens[..4] == [2, 2, 6, 2] && right_ok(b, hi, g[3].1) {
        let r = (b[i] - b'0') as u32 * 10 + (b[i + 1] - b'0') as u32;
        if !((11..=26).contains(&r) || r == 28) {
            return;
        }
        (i, g[3].1)
    } else if n >= 3 && lens[..3] == [2, 6, 2] && right_ok(b, hi, g[2].1) {
        match region_before(b, s.lo, i) {
            Some(st) => (st, g[2].1),
            None if ctx == Ctx::Pos => (i, g[2].1),
            None => return,
        }
    } else if n == 1 && lens[0] == 12 && ctx == Ctx::Pos && right_ok(b, hi, g[0].1) {
        (i, g[0].1)
    } else {
        return;
    };
    let conf = if ctx == Ctx::Pos { Confidence::High } else { Confidence::Medium };
    s.push(start, end, Kind::License, conf, Reason::License, 0);
}

// ---------------------------------------------------------------- 차량번호

/// The use letters on Korean plates.
const PLATE_SET: SylSet = SylSet::of(PLATE_LETTERS);
const PLATE_LETTERS: &str = "가나다라마거너더러머버서어저고노도로모보소오조구누두루무부수우주아바사자배하허호육공해국합";

fn plate(s: &mut Scanner, i: usize) {
    let (b, hi) = (s.b, s.hi);
    let e = digit_run(b, hi, i);
    if !(2..=3).contains(&(e - i)) {
        return;
    }
    let mut p = e;
    if p < hi && b[p] == b' ' {
        p += 1;
    }
    if !hangul_at(b, hi, p) {
        return;
    }
    if !PLATE_SET.first(&b[p..p + 3]) {
        return;
    }
    p += 3;
    if p < hi && b[p] == b' ' {
        p += 1;
    }
    let e2 = digit_run(b, hi, p);
    if e2 - p != 4 || !right_ok(b, hi, e2) {
        return;
    }
    let start = region_before(b, s.lo, i).unwrap_or(i);
    let conf = match s.ctx(start, context::PLATE) {
        Ctx::Neg => return,
        Ctx::Pos => Confidence::High,
        Ctx::None => Confidence::Medium,
    };
    s.push(start, e2, Kind::Plate, conf, Reason::Plate, 0);
}

// ---------------------------------------------------------------- IP

fn octet(b: &[u8], hi: usize, p: usize) -> Option<usize> {
    let e = digit_run(b, hi, p);
    let n = e - p;
    if n == 0 || n > 3 || (n > 1 && b[p] == b'0') {
        return None;
    }
    let v = b[p..e].iter().fold(0u32, |a, &c| a * 10 + (c - b'0') as u32);
    if v > 255 { None } else { Some(e) }
}

fn ipv4(s: &mut Scanner, i: usize) {
    let (b, hi) = (s.b, s.hi);
    if i > s.lo && (is_word(b[i - 1]) || b[i - 1] == b'.' || b[i - 1] == b':') {
        return;
    }
    let mut p = i;
    for k in 0..4 {
        let Some(e) = octet(b, hi, p) else { return };
        p = e;
        if k < 3 {
            if p >= hi || b[p] != b'.' {
                return;
            }
            p += 1;
        }
    }
    if p < hi && (is_word(b[p]) || (b[p] == b'.' && is_digit(b, hi, p + 1))) {
        return;
    }
    let conf = match s.ctx(i, context::IP) {
        Ctx::Neg => return,
        Ctx::Pos => Confidence::High,
        Ctx::None => Confidence::Medium,
    };
    s.push(i, p, Kind::Ip, conf, Reason::Ipv4, 0);
}

fn ipv6(s: &mut Scanner, i: usize) {
    if !s.on(Kind::Ip) {
        return;
    }
    let (b, hi) = (s.b, s.hi);
    if i > s.lo && (is_word(b[i - 1]) || b[i - 1] == b':' || b[i - 1] == b'.') {
        return;
    }
    let mut e = i;
    while e < hi && (b[e].is_ascii_hexdigit() || b[e] == b':' || b[e] == b'.') && e - i < 46 {
        e += 1;
    }
    if e < hi && is_word(b[e]) {
        return;
    }
    while e > i && b[e - 1] == b'.' {
        e -= 1;
    }
    let tok = &b[i..e];
    if tok.iter().filter(|&&c| c == b':').count() < 2 {
        return;
    }
    // trailing single ':' is punctuation, `::` at the end is part of the address
    let tok = if tok.ends_with(b":") && !tok.ends_with(b"::") { &tok[..tok.len() - 1] } else { tok };
    if !ipv6_ok(tok) {
        return;
    }
    let conf = match s.ctx(i, context::IP) {
        Ctx::Neg => return,
        Ctx::Pos => Confidence::High,
        Ctx::None => Confidence::Medium,
    };
    s.push(i, i + tok.len(), Kind::Ip, conf, Reason::Ipv6, 0);
}

fn ipv6_ok(t: &[u8]) -> bool {
    let dbl = t.windows(2).filter(|w| w == b"::").count();
    if dbl > 1 || t.windows(3).any(|w| w == b":::") {
        return false;
    }
    let mut groups = 0usize;
    let mut nonempty = 0usize;
    let parts: Vec<&[u8]> = t.split(|&c| c == b':').collect();
    for (k, p) in parts.iter().enumerate() {
        if p.is_empty() {
            continue;
        }
        if p.contains(&b'.') {
            // embedded IPv4, last part only
            if k != parts.len() - 1 || !v4_ok(p) {
                return false;
            }
            groups += 2;
            nonempty += 1;
            continue;
        }
        if p.len() > 4 || !p.iter().all(u8::is_ascii_hexdigit) {
            return false;
        }
        groups += 1;
        nonempty += 1;
    }
    if dbl == 1 {
        // a single ':' at either end is invalid unless part of '::'
        if (t[0] == b':' && !t.starts_with(b"::")) || (t[t.len() - 1] == b':' && !t.ends_with(b"::")) {
            return false;
        }
        groups < 8 && nonempty >= 3
    } else {
        groups == 8 && parts.iter().all(|p| !p.is_empty())
    }
}

fn v4_ok(p: &[u8]) -> bool {
    let mut k = 0;
    for part in p.split(|&c| c == b'.') {
        k += 1;
        if part.is_empty() || part.len() > 3 || !part.iter().all(u8::is_ascii_digit) || (part.len() > 1 && part[0] == b'0') {
            return false;
        }
        if part.iter().fold(0u32, |a, &c| a * 10 + (c - b'0') as u32) > 255 {
            return false;
        }
    }
    k == 4
}

// ---------------------------------------------------------------- 이메일

fn is_local(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b"._%+-_".contains(&c)
}

fn email(s: &mut Scanner, at: usize) {
    if !s.on(Kind::Email) {
        return;
    }
    let (b, lo, hi) = (s.b, s.lo, s.hi);
    let mut st = at;
    while st > lo && is_local(b[st - 1]) && at - st < 64 {
        st -= 1;
    }
    while st < at && (b[st] == b'.' || b[st] == b'-' || b[st] == b'+') {
        st += 1;
    }
    if st == at || b[at - 1] == b'.' {
        return;
    }
    // domain: labels of [A-Za-z0-9-] separated by '.', last label letters only
    let mut p = at + 1;
    let mut labels = 0;
    let mut last_alpha = false;
    let mut end = at + 1;
    loop {
        let ls = p;
        while p < hi && (b[p].is_ascii_alphanumeric() || b[p] == b'-') && p - ls < 63 {
            p += 1;
        }
        if p == ls || b[ls] == b'-' || b[p - 1] == b'-' {
            break;
        }
        labels += 1;
        last_alpha = p - ls >= 2 && b[ls..p].iter().all(u8::is_ascii_alphabetic);
        end = p;
        if p + 1 < hi && b[p] == b'.' && b[p + 1].is_ascii_alphanumeric() {
            p += 1;
        } else {
            break;
        }
    }
    if labels < 2 || !last_alpha {
        // the last label may have been a non-TLD; the longest valid prefix is
        // not worth recovering
        return;
    }
    if end < hi && (b[end] == b'@' || b[end] == b'_') {
        return;
    }
    s.push(st, end, Kind::Email, Confidence::High, Reason::Email, 0);
}

// ---------------------------------------------------------------- 여권번호

fn passport(s: &mut Scanner, i: usize) {
    if !s.on(Kind::Passport) {
        return;
    }
    let (b, hi) = (s.b, s.hi);
    if !b"MSRGDT".contains(&b[i]) || (i > s.lo && is_word(b[i - 1])) {
        return;
    }
    let p = i + 1;
    let e = digit_run(b, hi, p);
    let end = if e - p == 8 {
        e
    } else if e - p == 3 && e < hi && b[e].is_ascii_uppercase() {
        let e2 = digit_run(b, hi, e + 1);
        if e2 - (e + 1) != 4 {
            return;
        }
        e2
    } else {
        return;
    };
    if !right_ok(b, hi, end) {
        return;
    }
    let conf = match s.ctx(i, context::PASSPORT) {
        Ctx::Pos => Confidence::High,
        Ctx::Neg => return,
        Ctx::None => Confidence::Low,
    };
    s.push(i, end, Kind::Passport, conf, Reason::Passport, 0);
}
