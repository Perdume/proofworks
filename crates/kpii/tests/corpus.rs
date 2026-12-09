//! Recall on synthetic personal data (check digits valid) and false alarms on
//! numbers that only look like it. The generators are deterministic, so the
//! false-alarm counts are exact; the ceilings live in tests/data/fp-limits.tsv.
mod common;
use common::*;
use kpii::{scan, Finding, Kind, KindSet, Options};
use std::collections::BTreeMap;

const N: usize = 2000;

fn opts_all() -> Options {
    Options { kinds: KindSet::all(), latest_birth_year: 2026, ..Options::default() }
}

/// Fill `tpl`'s `{}` with `v`; returns the text and the byte span of `v`.
fn place(tpl: &str, v: &str) -> (String, usize, usize) {
    let i = tpl.find("{}").unwrap();
    let t = format!("{}{}{}", &tpl[..i], v, &tpl[i + 2..]);
    (t, i, i + v.len())
}

struct Recall {
    hits: usize,
    total: usize,
    misses: Vec<String>,
}

fn check(kind: Kind, r: &mut Recall, text: &str, s: usize, e: usize, f: &[Finding]) {
    r.total += 1;
    if f.iter().any(|x| x.kind == kind && x.start == s && x.end == e) {
        r.hits += 1;
    } else if r.misses.len() < 8 {
        let got: Vec<String> = f.iter().map(|x| format!("{}:{:?}:{}", x.kind.id(), x.confidence, &text[x.start..x.end])).collect();
        r.misses.push(format!("{text:?} want {:?} got {got:?}", &text[s..e]));
    }
}

fn positives() -> BTreeMap<&'static str, (Kind, Vec<(String, usize, usize)>)> {
    let mut r = Rng::new(1);
    let mut m: BTreeMap<&'static str, (Kind, Vec<(String, usize, usize)>)> = BTreeMap::new();
    let mut add = |class: &'static str, kind: Kind, t: (String, usize, usize)| m.entry(class).or_insert((kind, Vec::new())).1.push(t);
    let filler = ["고객 {} 확인", "주민번호: {}", "주민등록번호 {}", "{} (본인)", "본인 {}입니다", "번호는 {}"];
    for k in 0..N {
        let sep = r.pick(RRN_SEPS);
        let v = rrn(&mut r, false, sep);
        add("rrn", Kind::Rrn, place(filler[k % filler.len()], &v));
        // since 2020-10: no check digit; written with a separator or a context word
        let sep = if k % 3 == 0 { "" } else { "-" };
        let v = rrn(&mut r, true, sep);
        let tpl = if sep.is_empty() { "주민번호 {}" } else { filler[k % filler.len()] };
        add("rrn-2020", Kind::Rrn, place(tpl, &v));
        let fs = r.pick(&["-", "", " "]);
        let v = frn(&mut r, fs);
        add("frn", Kind::Frn, place(r.pick(&["외국인등록번호 {}", "등록번호: {}", "{} 확인", "체류 {}"]), &v));
        let v = mobile(&mut r);
        add("phone-mobile", Kind::Phone, place(r.pick(&["연락처 {}", "{}로 연락 바랍니다", "고객 {} 확인", "전화: {}", "({})"]), &v));
        let v = landline(&mut r);
        add("phone-landline", Kind::Phone, place(r.pick(&["연락처 {}", "{}로 연락 바랍니다", "사무실 {} 확인", "팩스: {}"]), &v));
        let v = email(&mut r);
        add("email", Kind::Email, place(r.pick(&["메일 {} 로", "{}", "문의: {}.", "<{}>"]), &v));
        let (v, grouped) = card(&mut r);
        let tpl = if grouped { r.pick(&["카드 {} 승인", "{} 결제", "결제수단 {}"]) } else { "카드번호 {}" };
        add("card", Kind::Card, place(tpl, &v));
        let (bank, v) = account(&mut r);
        let tpl = match k % 4 {
            0 => format!("{bank} {{}}"),
            1 => format!("입금 계좌: {bank} {{}}"),
            2 => format!("{{}} ({bank})"),
            _ => "환불 계좌번호 {}".to_string(),
        };
        add("account", Kind::Account, place(&tpl, &v));
        let v = bizno(&mut r);
        add("bizno", Kind::BizNo, place(r.pick(&["사업자등록번호 {}", "{} 확인", "사업자: {}"]), &v));
        let v = passport(&mut r);
        add("passport", Kind::Passport, place(r.pick(&["여권번호 {}", "여권: {}", "passport no. {}"]), &v));
        let v = license(&mut r);
        add("license", Kind::License, place(r.pick(&["운전면허 {}", "면허번호: {}", "{} 확인"]), &v));
        let v = plate(&mut r);
        add("plate", Kind::Plate, place(r.pick(&["차량번호 {}", "{} 차량", "주차 {} 확인", "{}"]), &v));
        let v = ip(&mut r);
        add("ip", Kind::Ip, place(r.pick(&["접속 IP {}", "{}에서 로그인", "서버 {} 오류", "{}"]), &v));
        let (v, _) = address(&mut r);
        add("address", Kind::Address, place(r.pick(&["배송지: {}", "주소 {} 입니다", "{}", "자택 {}\n다음"]), &v));
        let v = name(&mut r);
        let tpl = r.pick(&["성명: {}", "{}님 안녕하세요", "{} 고객님", "담당자 {} 과장", "이름은 {}이고", "{}씨는 내일", "예금주 {}", "{} 님", "받는 분: {}", "고객: {}"]);
        add("name", Kind::Name, place(tpl, &v));
    }
    m
}

#[test]
fn recall() {
    let o = opts_all();
    let mut all = 0;
    let mut bad = Vec::new();
    for (class, (kind, docs)) in positives() {
        let mut r = Recall { hits: 0, total: 0, misses: Vec::new() };
        for (t, s, e) in &docs {
            check(kind, &mut r, t, *s, *e, &scan(t, &o));
        }
        println!("recall {class:15} {}/{} ({:.2}%)", r.hits, r.total, 100.0 * r.hits as f64 / r.total as f64);
        all += r.total;
        if r.hits != r.total {
            bad.push(format!("{class}: {:#?}", r.misses));
        }
    }
    println!("recall: all classes 100% on {all} documents");
    assert!(bad.is_empty(), "missed:\n{}", bad.join("\n"));
}

/// (class, context, generator)
fn negatives() -> Vec<(&'static str, &'static str, Vec<String>)> {
    let mut r = Rng::new(2);
    let neutral = ["번호 {} 확인", "{}", "참고 {} 입니다", "목록: {}, 기타"];
    let mut out: Vec<(&'static str, &'static str, Vec<String>)> = Vec::new();
    let mut mk = |class: &'static str, labels: &[&str], f: &mut dyn FnMut(&mut Rng) -> String| {
        let mut n = Vec::new();
        let mut l = Vec::new();
        for k in 0..N {
            let v = f(&mut r);
            n.push(place(neutral[k % neutral.len()], &v).0);
            if !labels.is_empty() {
                let v = f(&mut r);
                l.push(place(labels[k % labels.len()], &v).0);
            }
        }
        out.push((class, "neutral", n));
        if !labels.is_empty() {
            out.push((class, "labeled", l));
        }
    };
    mk("ean13-880", &["바코드 {}", "상품코드 {}"], &mut |r| ean13_880(r));
    mk("isbn13", &["ISBN {}", "ISBN: {}"], &mut |r| isbn13(r, false));
    mk("isbn13-hyphen", &["ISBN {}"], &mut |r| isbn13(r, true));
    mk("tracking-12", &["운송장 {}", "송장번호 {}", "택배 {}"], &mut |r| r.digits(12));
    mk("tracking-4-4-4", &["운송장 {}", "송장번호: {}"], &mut |r| format!("{}-{}-{}", r.digits(4), r.digits(4), r.digits(4)));
    mk("tracking-post-13", &["등기번호 {}", "운송장 {}"], &mut |r| format!("6{}", r.digits(12)));
    mk("order-14", &["주문번호 {}", "주문 {}"], &mut |r| format!("2026{:02}{:02}{}", r.range(1, 12), r.range(1, 28), r.digits(6)));
    mk("order-dash", &["주문번호 {}"], &mut |r| format!("2026{:02}{:02}-{}", r.range(1, 12), r.range(1, 28), r.digits(7)));
    mk("order-16", &["주문번호 {}", "결제번호 {}"], &mut |r| format!("2026{:02}{:02}{}", r.range(1, 12), r.range(1, 28), r.digits(8)));
    mk("order-yymmdd-13", &["주문번호 {}", "예약번호 {}"], &mut |r| format!("26{:02}{:02}{}", r.range(1, 12), r.range(1, 28), r.digits(7)));
    mk("date", &[], &mut |r| {
        let (y, m, d) = (r.range(1990, 2030), r.range(1, 12), r.range(1, 28));
        match r.below(5) {
            0 => format!("{y}-{m:02}-{d:02}"),
            1 => format!("{y}.{m:02}.{d:02}"),
            2 => format!("{y}{m:02}{d:02}"),
            3 => format!("{:02}.{m:02}.{d:02}", y % 100),
            _ => format!("{y}년 {m}월 {d}일"),
        }
    });
    mk("amount", &[], &mut |r| {
        let v = r.range(1000, 999_999_999);
        let s = v.to_string();
        let mut g = String::new();
        for (i, c) in s.chars().enumerate() {
            if i > 0 && (s.len() - i) % 3 == 0 {
                g.push(',');
            }
            g.push(c);
        }
        match r.below(3) {
            0 => format!("{g}원"),
            1 => format!("{s}원"),
            _ => format!("₩{g}"),
        }
    });
    mk("bizno", &["사업자등록번호 {}"], &mut |r| bizno(r));
    mk("random-digits", &[], &mut |r| {
        let n = r.range(6, 20) as usize;
        let mut d = r.digits(n);
        if d.starts_with('0') {
            d.replace_range(0..1, "7");
        }
        d
    });
    mk("random-4-4-4-4", &["쿠폰번호 {}", "시리얼 {}"], &mut |r| format!("{}-{}-{}-{}", r.digits(4), r.digits(4), r.digits(4), r.digits(4)));
    mk("service-number", &[], &mut |r| match r.below(3) {
        0 => format!("1588-{}", r.digits(4)),
        1 => format!("080-{}-{}", r.digits(3), r.digits(4)),
        _ => format!("1577-{}", r.digits(4)),
    });
    mk("version-time-mac", &["버전 {}"], &mut |r| match r.below(4) {
        0 => format!("v{}.{}.{}", r.below(10), r.below(20), r.below(100)),
        1 => format!("{}.{}.{}", r.below(10), r.below(20), r.below(100)),
        2 => format!("{:02}:{:02}:{:02}", r.below(24), r.below(60), r.below(60)),
        _ => (0..6).map(|_| format!("{:02X}", r.below(256))).collect::<Vec<_>>().join(":"),
    });
    mk("words", &[], &mut |r| {
        r.pick(&[
            "고객님 감사합니다", "선생님께 전달", "마음씨가 좋아요", "아저씨가 왔어요", "날씨가 맑음", "사장님 확인", "부모님 동의",
            "이름 변경 요청", "성명 미상", "이름을 입력하세요", "회사로 2시까지 와요", "서로 3개씩 나눠", "마음대로 5번",
            "출근길 30분 소요", "집으로 1시간", "고객: 문의가 있습니다", "담당자 변경 예정", "여러분 안녕하세요", "기사님 도착",
            "아버님 생신", "따님 결혼", "하느님 감사", "손님 3명", "주인님 확인", "이사님 보고", "원장님 승인", "도로 2개 차로",
            "강남구로 3, 4번 출구", "우리 은행 앞에서 3시", "서울 2시 출발", "활동 3회", "운동 2시간",
        ])
        .to_string()
    });
    out
}

fn limits() -> BTreeMap<(String, String), usize> {
    include_str!("data/fp-limits.tsv")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            ((f[0].to_string(), f[1].to_string()), f[2].parse().unwrap())
        })
        .collect()
}

#[test]
fn false_alarms() {
    let o = Options { latest_birth_year: 2026, ..Options::default() };
    let lim = limits();
    let mut per_kind: BTreeMap<&str, usize> = BTreeMap::new();
    let mut total = 0;
    let mut over = Vec::new();
    let mut record = String::new();
    for (class, ctx, docs) in negatives() {
        let mut fp = 0;
        let mut ex = Vec::new();
        for t in &docs {
            let f = scan(t, &o);
            if !f.is_empty() {
                fp += 1;
                for x in &f {
                    *per_kind.entry(x.kind.id()).or_default() += 1;
                }
                if ex.len() < 3 {
                    ex.push(format!("{t:?} -> {}:{}", f[0].kind.id(), &t[f[0].start..f[0].end]));
                }
            }
        }
        total += docs.len();
        let cap = lim.get(&(class.to_string(), ctx.to_string())).copied();
        println!("false alarms {class:18} {ctx:8} {fp:4}/{} ({:.2}%) ceiling {cap:?} {ex:?}", docs.len(), 100.0 * fp as f64 / docs.len() as f64);
        record.push_str(&format!("{class}\t{ctx}\t{fp}\n"));
        if cap.is_none_or(|c| fp > c) {
            over.push(format!("{class}/{ctx}: {fp} > {cap:?}"));
        }
    }
    for (k, n) in &per_kind {
        println!("false alarms by kind: {k:8} {n:4} on {total} negatives ({:.3}%)", 100.0 * *n as f64 / total as f64);
    }
    if std::env::var("KPII_RECORD").is_ok() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/fp-limits.tsv"), format!("# class\tcontext\tmax false alarms of {N} (exact: generators are seeded)\n{record}")).unwrap();
    }
    assert!(over.is_empty(), "false alarms above the recorded ceiling: {over:?}");
}

/// What generic "mask before you paste" tools do (research/nondev/probes/p4):
/// `\d{6}-?\d{7}`, `01\d[-. ]?\d{3,4}[-. ]?\d{4}`, `\d{4}-?\d{4}-?\d{4}-?\d{4}`,
/// written out by hand.
fn naive(t: &str) -> bool {
    let b = t.as_bytes();
    let dig = |i: usize| i < b.len() && b[i].is_ascii_digit();
    // match a sequence of (digits count, optional separator set) at i
    fn seq(b: &[u8], i: usize, parts: &[(usize, usize)], seps: &[u8]) -> bool {
        if parts.is_empty() {
            return true;
        }
        let (lo, hi) = parts[0];
        for n in (lo..=hi).rev() {
            if i + n <= b.len() && b[i..i + n].iter().all(u8::is_ascii_digit) {
                let j = i + n;
                if parts.len() == 1 {
                    return true;
                }
                if j < b.len() && seps.contains(&b[j]) && seq(b, j + 1, &parts[1..], seps) {
                    return true;
                }
                if seq(b, j, &parts[1..], seps) {
                    return true;
                }
            }
        }
        false
    }
    (0..b.len()).any(|i| {
        dig(i)
            && (seq(b, i, &[(6, 6), (7, 7)], b"-")
                || (b[i] == b'0' && dig(i + 1) && b[i + 1] == b'1' && dig(i + 2) && seq(b, i + 3, &[(0, 0), (3, 4), (4, 4)], b"-. "))
                || seq(b, i, &[(4, 4), (4, 4), (4, 4), (4, 4)], b"-"))
    })
}

#[test]
fn naive_baseline() {
    let mut fp = 0;
    let mut total = 0;
    let o = Options { latest_birth_year: 2026, ..Options::default() };
    let mut ours = 0;
    for (class, _, docs) in negatives() {
        if class == "words" {
            continue;
        }
        for t in &docs {
            total += 1;
            fp += naive(t) as usize;
            ours += scan(t, &o).iter().any(|f| matches!(f.kind, Kind::Rrn | Kind::Frn | Kind::Phone | Kind::Card)) as usize;
        }
    }
    println!(
        "baseline: simple patterns flag {fp}/{total} look-alike numbers ({:.1}%), kpii flags {ours} ({:.2}%) as resident, phone or card numbers",
        100.0 * fp as f64 / total as f64,
        100.0 * ours as f64 / total as f64
    );
    assert!(ours * 10 < fp);
}
