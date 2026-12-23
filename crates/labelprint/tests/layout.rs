//! Where labels go: every sheet's cells inside A4 without overlap (and the published
//! margins symmetric), measured grids refused when they cannot be, random lists on every
//! template with every line inside its cell by the width bound, sheets filled from the
//! start cell with copies, postcode order, duplicates skipped, the printer correction, and
//! the markup: only our own tags, every text escaped.

mod common;
use common::*;
use labelprint::jv;
use labelprint::layout::{self, MM_PER_PT, width};

const EPS: f64 = 1e-6;

#[test]
fn every_sheet_sits_inside_a4() {
    let ts = layout::templates();
    assert_eq!(ts.iter().filter(|t| !t.envelope).count(), 8);
    for t in ts.iter().filter(|t| !t.envelope) {
        let right = t.left + (t.cols - 1) as f64 * t.pitch_x + t.cell_w;
        let bottom = t.top + (t.rows - 1) as f64 * t.pitch_y + t.cell_h;
        // labelplanet's sheets are centred: the far margins equal the near ones
        assert!((210.0 - right - t.left).abs() < 0.011, "{}: right margin {}", t.id, 210.0 - right);
        assert!((297.0 - bottom - t.top).abs() < 0.011, "{}: bottom margin {}", t.id, 297.0 - bottom);
        assert!(t.pitch_x + EPS >= t.cell_w && t.pitch_y + EPS >= t.cell_h, "{}: cells overlap", t.id);
        assert_eq!(t.id, format!("a4-{}", t.cols * t.rows));
        // and the layout puts the cells exactly there
        let recs: Vec<labelprint::fields::Record> = (0..t.cols * t.rows)
            .map(|i| labelprint::fields::Record { row: i + 2, address1: format!("서울특별시 중구 세종대로 {i}"), name: "김민준".into(), ..Default::default() })
            .collect();
        let opt = layout::Options { template: t.clone(), ..Default::default() };
        let l = layout::layout(&recs, &opt, &mut Vec::new());
        assert_eq!((l.pages, l.labels), (1, t.cols * t.rows));
        for (i, b) in l.blocks.iter().enumerate() {
            let (c, r) = (i % t.cols, i / t.cols);
            assert!((b.x - (t.left + c as f64 * t.pitch_x)).abs() < 0.006 && (b.y - (t.top + r as f64 * t.pitch_y)).abs() < 0.006, "{} cell {i}", t.id);
        }
    }
}

#[test]
fn measured_grids() {
    assert!(layout::custom(3, 8, 63.5, 33.9, 12.9, 7.25, 66.0, 33.9).is_ok());
    assert!(layout::custom(2, 7, 99.1, 38.1, 15.15, 4.65, 101.6, 38.1).is_ok());
    for (args, part) in [
        ((3, 8, 63.5, 33.9, 12.9, 7.25, 60.0, 33.9), "겹쳐요"),
        ((3, 9, 63.5, 33.9, 12.9, 7.25, 66.0, 33.9), "밖으로"),
        ((4, 8, 63.5, 33.9, 12.9, 7.25, 66.0, 33.9), "밖으로"),
        ((3, 8, 10.0, 33.9, 12.9, 7.25, 66.0, 33.9), "15 mm"),
        ((0, 8, 63.5, 33.9, 12.9, 7.25, 66.0, 33.9), "칸 수"),
        ((3, 8, f64::NAN, 33.9, 12.9, 7.25, 66.0, 33.9), "15 mm"),
    ] {
        let (c, r, w, h, t, l, px, py) = args;
        let e = layout::custom(c, r, w, h, t, l, px, py).unwrap_err();
        assert!(e.contains(part), "{args:?}: {e}");
    }
    // through the options
    let (v, _) = run("layout", "김민준,06234,서울특별시 강남구 테헤란로 123\n".as_bytes(), "{\"template\":\"custom\",\"custom\":{\"cols\":2,\"rows\":3,\"cell_w\":90,\"cell_h\":80,\"top\":10,\"left\":10,\"pitch_x\":100,\"pitch_y\":90},\"boxes\":true}");
    assert_eq!(err(&v), None);
    assert_eq!(s(jv::get(&v, "template").unwrap(), "id"), "custom");
    let (v, _) = run("layout", b"x", "{\"template\":\"a4-99\"}");
    assert!(err(&v).unwrap().contains("모르는 용지"));
}

fn random_list(rng: &mut Rng, n: usize) -> String {
    let mut csv = String::from("이름,직함,소속,우편번호,주소,상세주소\n");
    for _ in 0..n {
        let sido = *rng.pick(SIDO);
        let road = *rng.pick(ROADS);
        let mut addr = format!("{sido} {}구 {road} {}", ["중", "남", "북", "동", "서", "수성", "해운대"][rng.below(7)], 1 + rng.below(3000));
        if rng.below(5) == 0 {
            addr.push_str(" 아주긴건물이름이붙은주소한줄로는절대로다들어가지않는긴단어");
        }
        let detail = match rng.below(4) {
            0 => String::new(),
            1 => format!("{}동 {}호", 101 + rng.below(20), 101 + rng.below(2000)),
            2 => format!("{}층 민원실 (역삼동)", 1 + rng.below(30)),
            _ => "본관 별관 사이 연결통로 지나 세 번째 문 행정지원과 사무실".to_string(),
        };
        let org = if rng.below(3) == 0 { "주식회사 한국가나다라마바사 총무팀" } else { "" };
        let title = ["", "과장", "선생님", "팀장"][rng.below(4)];
        csv.push_str(&format!("{},{title},{org},{:05},{addr},{detail}\n", rng.pick(NAMES), 1000 + rng.below(63000)));
    }
    csv
}

#[test]
fn random_lists_fit_their_cells() {
    let mut rng = Rng(20261218);
    let mut checked = 0usize;
    let mut overflow = 0usize;
    for t in layout::templates() {
        for round in 0..6 {
            let csv = random_list(&mut rng, 40);
            let opts = format!(
                "{{\"name\":\"a.csv\",\"template\":\"{}\",\"boxes\":true,\"postcode\":\"{}\",\"sender\":\"서울특별시 중구 세종대로 110\\n서울시청 총무과\"}}",
                t.id,
                ["top", "bottom", "none"][round % 3]
            );
            let (v, html) = run("layout", csv.as_bytes(), &opts);
            assert_eq!(err(&v), None);
            let html = String::from_utf8(html).unwrap();
            let over_rows: Vec<i64> = rules(&v).iter().filter(|(r, _)| r == "overflow").map(|(_, n)| *n).collect();
            for b in jv::arr_of(&v, "boxes") {
                let (bx, by, bw, bh) = (n_f(b, "x"), n_f(b, "y"), n_f(b, "w"), n_f(b, "h"));
                assert!(bx >= -EPS && by >= -EPS && bx + bw <= n_f(jv::get(&v, "template").unwrap(), "page_w") + EPS && by + bh <= n_f(jv::get(&v, "template").unwrap(), "page_h") + EPS);
                let over = jv::bool_of(b, "overflow", false);
                if over {
                    overflow += 1;
                    if n(b, "row") > 0 {
                        assert!(over_rows.contains(&n(b, "row")), "overflow box without its note");
                    }
                    continue;
                }
                for ln in jv::arr_of(b, "lines") {
                    let (x, y, pt) = (n_f(ln, "x"), n_f(ln, "y"), n_f(ln, "pt"));
                    let w = width(&s(ln, "text"), pt, jv::bool_of(ln, "bold", false));
                    assert!(x >= 1.0 && x + w <= bw - x + 0.01, "{}: line wider than its cell: {}", t.id, s(ln, "text"));
                    assert!(y >= 0.0 && y + pt * MM_PER_PT <= bh + 0.01, "{}: line below its cell", t.id);
                    assert!(pt >= layout::MIN_PT - EPS);
                    checked += 1;
                }
            }
            assert_eq!(html.matches("class=\"lp-box\"").count(), jv::arr_of(&v, "boxes").len());
        }
    }
    eprintln!("random lists: {checked} lines inside their cells on 10 templates, {overflow} boxes reported as overflowing");
    assert!(checked > 10_000 && overflow > 0);
}

fn n_f(v: &Value, k: &str) -> f64 {
    jv::get(v, k).and_then(jv::as_f64).unwrap()
}

#[test]
fn sheets_start_copies_order() {
    let csv = "이름,우편번호,주소\n가,48058,부산광역시 해운대구 센텀중앙로 79\n나,06234,서울특별시 강남구 테헤란로 123\n다,,대전광역시 서구 둔산로 100\n라,35242,대전광역시 서구 둔산로 100\n나,06234,서울특별시 강남구 테헤란로 123\n";
    let rows_of = |opts: &str| -> (Vec<(i64, i64, i64, i64)>, i64) {
        let (v, _) = run("layout", csv.as_bytes(), &format!("{{\"name\":\"a.csv\",\"boxes\":true,{opts}}}"));
        assert_eq!(err(&v), None, "{opts}");
        (jv::arr_of(&v, "boxes").iter().map(|b| (n(b, "page"), n(b, "row"), n_f(b, "x").round() as i64, n_f(b, "y").round() as i64)).collect(), n(&v, "pages"))
    };
    // 24 cells; start at cell 23 (index 22): two on the first sheet, the rest on the next
    let (b, pages) = rows_of("\"template\":\"a4-24\",\"start\":22");
    assert_eq!(pages, 2);
    assert_eq!(b.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>(), vec![(0, 2), (0, 3), (1, 4), (1, 5), (1, 6)]);
    assert_eq!((b[0].2, b[0].3), (73, 250), "cell 23: column 2, row 8");
    let (b, _) = rows_of("\"sort\":\"postcode\"");
    assert_eq!(b.iter().map(|x| x.1).collect::<Vec<_>>(), vec![3, 6, 5, 2, 4], "postcode order, stable, none last");
    let (b, _) = rows_of("\"skip_duplicates\":true");
    assert_eq!(b.iter().map(|x| x.1).collect::<Vec<_>>(), vec![2, 3, 4, 5]);
    let (b, pages) = rows_of("\"template\":\"a4-8\",\"copies\":3");
    assert_eq!((b.len(), pages), (15, 2));
    assert_eq!(b.iter().take(4).map(|x| x.1).collect::<Vec<_>>(), vec![2, 2, 2, 3]);
    let (b, pages) = rows_of("\"template\":\"env-small\",\"sender\":\"보내는 곳\"");
    assert_eq!(pages, 5);
    assert_eq!(b.len(), 10, "a sender block and a recipient block a page");
    assert_eq!(b.iter().filter(|x| x.1 == 0).count(), 5);
    let (b, _) = rows_of("\"template\":\"a4-14\",\"offset_x\":1.5,\"offset_y\":-2");
    assert_eq!((b[0].2, b[0].3), (6, 13), "4.65 + 1.5, 15.15 - 2");
    let (_, html) = run("layout", csv.as_bytes(), "{\"name\":\"a.csv\",\"offset_x\":1.5,\"offset_y\":-2}");
    assert!(String::from_utf8(html).unwrap().contains("left:6.15mm;top:13.15mm"));
}

#[test]
fn honorific_and_postcode_place() {
    let csv = "이름,직함,우편번호,주소\n김민준,과장,06234,서울특별시 강남구 테헤란로 123\n";
    let lines = |opts: &str| -> Vec<String> {
        let (v, _) = run("layout", csv.as_bytes(), &format!("{{\"name\":\"a.csv\",\"boxes\":true,{opts}}}"));
        jv::arr_of(&jv::arr_of(&v, "boxes")[0], "lines").iter().map(|l| s(l, "text")).collect()
    };
    assert_eq!(lines("\"x\":0"), vec!["06234", "서울특별시 강남구 테헤란로 123", "김민준 과장 귀하"]);
    assert_eq!(lines("\"honorific\":\"님\",\"postcode\":\"bottom\""), vec!["서울특별시 강남구 테헤란로 123", "김민준 과장님", "06234"]);
    assert_eq!(lines("\"honorific\":\"께\",\"map\":{\"title\":-1}")[2], "김민준께");
    assert_eq!(lines("\"honorific\":\"님\",\"map\":{\"title\":-1}")[2], "김민준 님");
    assert_eq!(lines("\"honorific\":\"앞\",\"map\":{\"title\":-1}")[2], "김민준 앞");
    assert_eq!(lines("\"honorific\":\"\",\"postcode\":\"none\""), vec!["서울특별시 강남구 테헤란로 123", "김민준 과장"]);
}

#[test]
fn what_does_not_fit_the_paper_is_told() {
    let csv = "이름,우편번호,주소\n김민준,06234,서울특별시 강남구 테헤란로 123\n이서연,48058,부산광역시 해운대구 센텀중앙로 79\n";
    let lay = |opts: &str| run("layout", csv.as_bytes(), &format!("{{\"name\":\"a.csv\",{opts}}}")).0;
    // 15 lines of a sender on an envelope with room for fewer: one note, not one per page
    let sender = |n: usize| (1..=n).map(|i| format!("보내는 곳 {i}")).collect::<Vec<_>>().join("\\n");
    let v = lay(&format!("\"template\":\"env-small\",\"sender\":\"{}\"", sender(15)));
    assert_eq!(rules(&v), vec![("overflow".to_string(), 0)]);
    let v = lay(&format!("\"template\":\"env-small\",\"sender\":\"{}\"", sender(3)));
    assert_eq!(rules(&v), vec![]);
    // a first cell the sheet does not have
    let v = lay("\"template\":\"a4-14\",\"start\":98");
    assert!(err(&v).is_some_and(|e| e.contains("14")), "{:?}", err(&v));
    assert_eq!(err(&lay("\"template\":\"a4-14\",\"start\":13")), None);
}

#[test]
fn markup_is_ours_and_text_is_escaped() {
    let nasty = ["<script>alert(1)</script>", "\"><img src=x onerror=alert(1)>", "a&b<c>d'e\"f", "\u{1}\u{7f}\u{2028}탭\t문자"];
    let mut csv = String::from("이름,주소\n");
    for (i, x) in nasty.iter().enumerate() {
        csv.push_str(&format!("\"{}\",\"서울특별시 강남구 테헤란로 {i} {}\"\n", x.replace('"', "\"\""), x.replace('"', "\"\"")));
    }
    for op in ["layout", "document"] {
        let (v, html) = run(op, csv.as_bytes(), "{\"name\":\"a.csv\",\"title\":\"<b>x</b>\",\"sender\":\"<i>s</i>\",\"template\":\"a4-8\"}");
        assert_eq!(err(&v), None);
        let html = String::from_utf8(html).unwrap();
        // every tag is one of ours
        let mut rest = html.as_str();
        while let Some(i) = rest.find('<') {
            let tag: String = rest[i + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '/' || *c == '!').collect();
            let name = tag.trim_start_matches('/').to_ascii_lowercase();
            assert!(["style", "div", "!doctype", "html", "head", "meta", "title", "body", "b", "br"].contains(&name.as_str()), "{op}: <{tag}");
            rest = &rest[i + 1..];
        }
        assert!(!html.contains("<script") && !html.contains("<img") && !html.contains("<i>"));
        assert!(html.contains("&lt;script&gt;") && html.contains("&amp;b&lt;c&gt;d&#39;e&quot;f"));
        assert!(!html.contains('\u{1}') && !html.contains('\u{7f}'));
    }
}

#[test]
fn the_document_carries_the_fragment() {
    let csv = "이름,우편번호,주소\n김민준,06234,서울특별시 강남구 테헤란로 123\n";
    let (v, frag) = run("layout", csv.as_bytes(), "{\"name\":\"a.csv\",\"template\":\"env-large\",\"guides\":true}");
    let (d, doc) = run("document", csv.as_bytes(), "{\"name\":\"a.csv\",\"template\":\"env-large\",\"guides\":true,\"title\":\"송년회 초대장/봉투\"}");
    let (frag, doc) = (String::from_utf8(frag).unwrap(), String::from_utf8(doc).unwrap());
    assert!(doc.contains(&frag));
    assert!(frag.starts_with("<style>@page{size:330mm 245mm;margin:0}"));
    assert!(frag.contains("class=\"lp-doc lp-guides\""));
    assert!(doc.contains("<title>송년회 초대장/봉투</title>"));
    assert!(doc.contains("default-src 'none'"));
    assert_eq!(s(&d, "filename"), "송년회 초대장_봉투.html");
    assert_eq!(n(&v, "pages"), 1);
}
