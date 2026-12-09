//! The loop from the brief: a generator of order sheets the way shops export them
//! (수령인 · 연락처 · 우편번호 · 주소 · 상세주소 · 상품명 · 옵션 · 수량 · 배송메모, with every
//! phone spelling, lost zeros, four date forms and Excel serials, several products in one
//! cell, cancelled and duplicated lines) → the three example recipes → the result must be
//! exactly the table computed from the true orders, and the only warnings the values that
//! were broken on purpose. Also: the same input gives the same output, and the time for
//! 100,000 rows.

mod common;
use common::{Rng, scaled};
use sheetmap::{Recipe, Table, Warning, run};

const COURIER: &str = include_str!("../examples/recipes/courier.json");
const MARKET: &str = include_str!("../examples/recipes/market.json");
const LEDGER: &str = include_str!("../examples/recipes/ledger.json");

const HEADER: [&str; 12] = [
    "주문번호",
    "주문일시",
    "수령인",
    "수령인 연락처",
    "우편번호",
    "주소",
    "상세주소",
    "상품명",
    "옵션",
    "수량",
    "배송메모",
    "주문상태",
];

#[derive(Clone, Copy, PartialEq)]
enum Broken {
    No,
    Phone,
    Zip,
    Date,
    Qty,
}

#[derive(Clone)]
struct Order {
    no: String,
    when: [i64; 5], // y m d h mi
    name: String,
    phone: (String, String, String),
    zip: String,
    addr: String,
    addr2: String,
    products: Vec<String>,
    option: String,
    qty: u32,
    memo: String,
    status: &'static str,
    broken: Broken,
    /// the row as the shop exported it
    row: Vec<String>,
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn fullwidth(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_digit() { char::from_u32(0xFF10 + (c as u32 - 48)).unwrap() } else { c }).collect()
}

const PRODUCTS: [&str; 7] = ["사과 3kg", "배 5kg", "귤 10kg", "감 2kg", "단감 5kg", "한라봉 3kg", "샤인머스캣 2kg"];
const MEMOS: [&str; 6] = ["", "", "문 앞에 놓아 주세요", "  부재 시 경비실  ", "배송 전 연락 바랍니다", "  "];
const ADDRS: [&str; 5] = [
    "서울특별시 중구 세종대로 110",
    "부산광역시 해운대구 센텀중앙로 79",
    "대전 서구 둔산로 100",
    "제주특별자치도 제주시 문연로 6",
    "경기도 수원시 팔달구 효원로 1",
];

fn order(g: &mut Rng, seq: usize) -> Order {
    let local = |g: &mut Rng, n: usize| format!("{}{}", 2 + g.below(8), g.digits(n - 1));
    let mid = 3 + g.below(2);
    let phone = match g.below(20) {
        0..=11 => ("010".to_string(), g.digits(4), g.digits(4)),
        12 => (format!("01{}", g.pick(&[1, 6, 7, 8, 9])), g.digits(mid), g.digits(4)),
        13 | 14 => ("02".into(), local(g, mid), g.digits(4)),
        15 | 16 => {
            let area = g.pick(&[
                "031", "032", "033", "041", "042", "043", "044", "051", "052", "053", "054", "055", "061", "062",
                "063", "064",
            ]);
            (area.to_string(), local(g, mid), g.digits(4))
        }
        17 => ("070".into(), g.digits(4), g.digits(4)),
        _ => (format!("050{}", 2 + g.below(7)), g.digits(mid), g.digits(4)),
    };
    let zip = format!("{:05}", 1000 + g.below(63_000));
    let (m, d) = (1 + g.below(12) as i64, 1 + g.below(28) as i64);
    let when = [2026, m, d, g.below(24) as i64, g.below(60) as i64];
    let syll = ["김", "이", "박", "최", "정", "민", "서", "준", "하", "윤", "지", "우"];
    let name = format!("{}{}{}", g.pick(&syll), g.pick(&syll), g.pick(&syll));
    let k = if g.chance(25) { 2 + g.below(2) } else { 1 };
    let mut products: Vec<String> = Vec::new();
    while products.len() < k {
        let p = g.pick(&PRODUCTS).to_string();
        if !products.contains(&p) {
            products.push(p);
        }
    }
    let option = if k == 1 { g.pick(&["", "특품", "선물용"]).to_string() } else { String::new() };
    let broken = match g.below(40) {
        0 => Broken::Phone,
        1 => Broken::Zip,
        2 => Broken::Date,
        3 => Broken::Qty,
        _ => Broken::No,
    };
    let mut o = Order {
        no: format!("20261209{seq:05}"),
        when,
        name,
        phone,
        zip,
        addr: g.pick(&ADDRS).to_string(),
        addr2: if g.chance(70) { format!("{}동 {}호", 100 + g.below(10), 101 + g.below(20)) } else { String::new() },
        products,
        option,
        qty: 1 + g.below(5) as u32,
        memo: g.pick(&MEMOS).to_string(),
        status: g.pick(&[
            "결제완료",
            "결제완료",
            "결제완료",
            "결제완료",
            "결제완료",
            "결제완료",
            "결제완료",
            "배송준비",
            "배송준비",
            "취소",
        ]),
        broken,
        row: Vec::new(),
    };
    o.row = render(g, &o);
    o
}

/// The order the way one of many shops writes it.
fn render(g: &mut Rng, o: &Order) -> Vec<String> {
    let (p, m, l) = &o.phone;
    let national = format!("{p}{m}{l}");
    let phone = if o.broken == Broken::Phone {
        format!("{p}-{m}-{}", &l[..2]) // two digits short: no class of number has that length
    } else {
        match g.below(10) {
            0 => format!("{p}-{m}-{l}"),
            1 => national.clone(),
            2 => national[1..].to_string(),       // number cell lost the zero
            3 => format!("{}.0", &national[1..]), // and was read as a float
            4 => format!("{p} {m} {l}"),
            5 => format!("{p}.{m}.{l}"),
            6 => format!("+82 {}-{m}-{l}", &p[1..]),
            7 => fullwidth(&format!("{p}-{m}-{l}")),
            8 => format!("({p}) {m}-{l}"),
            _ => format!(" {p}\u{a0}{m}\u{a0}{l} "),
        }
    };
    let zip = if o.broken == Broken::Zip {
        format!("{}-{}", g.digits(3), g.digits(3))
    } else {
        let z = &o.zip;
        match g.below(4) {
            0 => z.clone(),
            1 => z.trim_start_matches('0').to_string(),
            2 => format!("{}.0", z.trim_start_matches('0')),
            _ => format!(" {z} "),
        }
    };
    let [y, mo, d, h, mi] = o.when;
    let when = if o.broken == Broken::Date {
        format!("{y}-02-30 {h:02}:{mi:02}:00")
    } else {
        match g.below(6) {
            0 => format!("{y}-{mo:02}-{d:02} {h:02}:{mi:02}:00"),
            1 => format!(
                "{y}.{mo}.{d} {} {}:{mi:02}",
                if h < 12 { "오전" } else { "오후" },
                if h % 12 == 0 { 12 } else { h % 12 }
            ),
            2 => format!("{y}{mo:02}{d:02}{h:02}{mi:02}00"),
            3 => {
                let days = days_from_civil(y, mo, d) - days_from_civil(1899, 12, 30);
                format!("{:.10}", days as f64 + (h * 3600 + mi * 60) as f64 / 86_400.0)
            }
            4 => format!("{y}/{mo:02}/{d:02} {h:02}:{mi:02}"),
            _ => format!("{y}년 {mo}월 {d}일 {h}시 {mi}분"),
        }
    };
    let products = o.products.join(if g.chance(50) { " / " } else { "/" });
    let qty = if o.broken == Broken::Qty {
        "두 개".to_string()
    } else {
        match g.below(4) {
            0 => o.qty.to_string(),
            1 => format!("{}개", o.qty),
            2 => format!(" {} ", o.qty),
            _ => fullwidth(&o.qty.to_string()),
        }
    };
    let pad = |s: &str, g: &mut Rng| if g.chance(10) { format!(" {s} ") } else { s.to_string() };
    vec![
        o.no.clone(),
        when,
        pad(&o.name, g),
        phone,
        zip,
        pad(&o.addr, g),
        o.addr2.clone(),
        products,
        o.option.clone(),
        qty,
        o.memo.clone(),
        o.status.to_string(),
    ]
}

struct Sheet {
    table: Table,
    /// the true order behind each source row
    truth: Vec<Order>,
}

fn sheet(g: &mut Rng, n: usize) -> Sheet {
    let mut truth: Vec<Order> = (0..n).map(|i| order(g, i)).collect();
    // some lines exported twice
    for i in 0..n {
        if g.chance(5) {
            let dup = truth[i].clone();
            let at = g.below(truth.len() + 1);
            truth.insert(at, dup);
        }
    }
    // shuffle a little so the sheet is not in order-number order
    for i in (1..truth.len()).rev() {
        if g.chance(30) {
            let j = g.below(i + 1);
            truth.swap(i, j);
        }
    }
    let table = Table {
        header: HEADER.iter().map(|s| s.to_string()).collect(),
        rows: truth.iter().map(|o| o.row.clone()).collect(),
    };
    Sheet { table, truth }
}

fn first_rows(truth: &[Order], key: impl Fn(&Order) -> String) -> Vec<&Order> {
    let mut seen = std::collections::HashSet::new();
    truth.iter().filter(|o| seen.insert(key(o))).collect()
}

type Expected = (Vec<Vec<String>>, Vec<Warning>);

fn qty_out(o: &Order, row: usize, col: usize, w: &mut Vec<Warning>) -> String {
    if o.broken == Broken::Qty {
        w.push(Warning { row, col, why: "number" });
        o.row[9].replace('개', "")
    } else {
        o.qty.to_string()
    }
}

fn courier_expected(truth: &[Order]) -> Expected {
    let mut lines: Vec<(&Order, &String)> = Vec::new();
    let live: Vec<&Order> = truth.iter().filter(|o| o.status != "취소").collect();
    let mut seen = std::collections::HashSet::new();
    for o in &live {
        for p in &o.products {
            if seen.insert((o.no.clone(), p.clone())) {
                lines.push((o, p));
            }
        }
    }
    lines.sort_by(|a, b| a.0.no.cmp(&b.0.no)); // stable, like the sort row step
    let mut w = Vec::new();
    let rows = lines
        .iter()
        .enumerate()
        .map(|(r, (o, p))| {
            let (a, b, c) = &o.phone;
            let phone = if o.broken == Broken::Phone {
                w.push(Warning { row: r, col: 1, why: "phone" });
                o.row[3].clone()
            } else {
                format!("{a}-{b}-{c}")
            };
            let zip = if o.broken == Broken::Zip {
                w.push(Warning { row: r, col: 2, why: "zip5" });
                o.row[4].clone()
            } else {
                o.zip.clone()
            };
            let addr = if o.addr2.is_empty() { o.addr.clone() } else { format!("{} {}", o.addr, o.addr2) };
            let item = if o.option.is_empty() { p.to_string() } else { format!("{p} {}", o.option) };
            let qty = qty_out(o, r, 5, &mut w);
            let memo = if o.memo.trim().is_empty() { "-".to_string() } else { o.memo.trim().to_string() };
            vec![o.name.clone(), phone, zip, addr, item, qty, memo, o.no.clone()]
        })
        .collect();
    (rows, w)
}

fn market_expected(truth: &[Order]) -> Expected {
    let live: Vec<Order> = truth.iter().filter(|o| o.status != "취소").cloned().collect();
    let kept = first_rows(&live, |o| format!("{}\u{1f}{}", o.no, o.row[7].trim()));
    let mut w = Vec::new();
    let rows = kept
        .iter()
        .enumerate()
        .map(|(r, o)| {
            let [y, m, d, _, _] = o.when;
            let date = if o.broken == Broken::Date {
                w.push(Warning { row: r, col: 0, why: "date" });
                o.row[1].clone()
            } else {
                format!("{y}{m:02}{d:02}")
            };
            let (a, b, c) = &o.phone;
            let phone = if o.broken == Broken::Phone {
                w.push(Warning { row: r, col: 2, why: "phone" });
                o.row[3].clone()
            } else {
                format!("{a}{b}{c}")
            };
            let zip = if o.broken == Broken::Zip {
                w.push(Warning { row: r, col: 3, why: "zip5" });
                o.row[4].clone()
            } else {
                o.zip.clone()
            };
            let qty = qty_out(o, r, 7, &mut w);
            let memo = if o.memo.trim().is_empty() { "없음".to_string() } else { o.memo.clone() };
            vec![date, o.name.clone(), phone, zip, o.addr.clone(), o.addr2.clone(), o.products[0].clone(), qty, memo]
        })
        .collect();
    (rows, w)
}

fn ledger_expected(truth: &[Order]) -> Expected {
    let mut kept = first_rows(truth, |o| format!("{}\u{1f}{}", o.no, o.row[7].trim()));
    kept.sort_by(|a, b| b.no.cmp(&a.no));
    let mut w = Vec::new();
    let rows = kept
        .iter()
        .enumerate()
        .map(|(r, o)| {
            let [y, m, d, h, mi] = o.when;
            let (date, time) = if o.broken == Broken::Date {
                w.push(Warning { row: r, col: 0, why: "date" });
                w.push(Warning { row: r, col: 1, why: "date" });
                (o.row[1].clone(), o.row[1].clone())
            } else {
                (format!("{y}년 {m}월 {d}일"), format!("{h:02}:{mi:02}"))
            };
            let status = match o.status {
                "결제완료" => "완료",
                "배송준비" => "준비",
                _ => "취소",
            };
            let qty = qty_out(o, r, 4, &mut w);
            vec![date, time, o.no.clone(), status.to_string(), qty, o.products.last().unwrap().clone()]
        })
        .collect();
    (rows, w)
}

#[test]
fn order_sheets_to_three_forms() {
    type Form = (&'static str, &'static str, fn(&[Order]) -> Expected);
    let forms: [Form; 3] = [
        ("courier", COURIER, courier_expected),
        ("market", MARKET, market_expected),
        ("ledger", LEDGER, ledger_expected),
    ];
    let mut g = Rng(2026);
    let sheets = scaled(40);
    let (mut src_rows, mut out_rows, mut warned) = (0, 0, 0);
    for _ in 0..sheets {
        let n = 20 + g.below(60);
        let s = sheet(&mut g, n);
        src_rows += s.table.rows.len();
        for (name, recipe, expected) in &forms {
            let r = Recipe::from_json(recipe).unwrap();
            let (out, warnings) = run(&r, &s.table).unwrap();
            let (rows, want_w) = expected(&s.truth);
            assert_eq!(out.header, r.columns.iter().map(|c| c.name.clone()).collect::<Vec<_>>());
            for (i, (got, want)) in out.rows.iter().zip(&rows).enumerate() {
                assert_eq!(got, want, "{name}: row {i}");
            }
            assert_eq!(out.rows.len(), rows.len(), "{name}: row count");
            assert_eq!(warnings, want_w, "{name}: warnings");
            out_rows += out.rows.len();
            warned += warnings.len();
        }
    }
    println!(
        "orders: {sheets} generated order sheets ({src_rows} lines; 10 phone spellings, lost zeros, 6 date forms, Excel serials, products in one cell, cancelled and duplicated lines) x 3 forms: {out_rows} output rows equal the truth; the {warned} warnings are exactly the values broken on purpose"
    );
}

#[test]
fn same_input_same_output_and_speed() {
    let mut g = Rng(99);
    let n = 100_000;
    let s = sheet(&mut g, n);
    let rows = s.table.rows.len();
    for (name, recipe) in [("courier", COURIER), ("market", MARKET), ("ledger", LEDGER)] {
        let r = Recipe::from_json(recipe).unwrap();
        let t = std::time::Instant::now();
        let a = run(&r, &s.table).unwrap();
        let el = t.elapsed();
        let b = run(&r, &s.table).unwrap();
        assert!(a == b, "{name}: two runs differ");
        assert!(el.as_secs_f64() < 20.0, "{name}: {el:?}");
        println!(
            "throughput: {name} recipe on {rows} order lines -> {} rows in {:.0} ms ({:.0} rows/s), twice with equal results",
            a.0.rows.len(),
            el.as_secs_f64() * 1000.0,
            rows as f64 / el.as_secs_f64()
        );
    }
}
