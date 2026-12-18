//! Damaged and hostile input: every operation on mutated fixtures, random bytes and random
//! option objects, without a panic, and each answer a JSON object.

mod common;
use common::*;

const FIXTURES: &[&str] = &["주소록.xlsx", "주소록.xls", "학부모-cp949.csv", "붙여넣기-utf16.txt", "은행-html.xls", "거래처-2003.xls"];

fn opts(rng: &mut Rng) -> String {
    let t = ["a4-8", "a4-14", "a4-24", "a4-65", "env-small", "env-large", "custom", "", "nope"][rng.below(9)];
    let num = |rng: &mut Rng| -> String {
        match rng.below(6) {
            0 => "-1".into(),
            1 => "1e308".into(),
            2 => "\"7\"".into(),
            3 => "null".into(),
            _ => format!("{}", rng.below(400)),
        }
    };
    format!(
        "{{\"template\":\"{t}\",\"custom\":{{\"cols\":{},\"rows\":{},\"cell_w\":{},\"cell_h\":{},\"top\":{},\"left\":{},\"pitch_x\":{},\"pitch_y\":{}}},\"start\":{},\"copies\":{},\"offset_x\":{},\"max_pt\":{},\"map\":{{\"address\":{},\"name\":{}}},\"sheet\":{},\"header\":{},\"boxes\":true,\"sender\":\"\\u0000<a>\\n\"}}",
        num(rng), num(rng), num(rng), num(rng), num(rng), num(rng), num(rng), num(rng), num(rng), num(rng), num(rng), num(rng), num(rng), num(rng), num(rng),
        ["true", "false", "null"][rng.below(3)]
    )
}

#[test]
fn mutated_inputs_never_panic() {
    let n: usize = std::env::var("LABELPRINT_FUZZ").ok().and_then(|s| s.parse().ok()).unwrap_or(1500);
    let mut rng = Rng(0x1abe1);
    let files: Vec<Vec<u8>> = FIXTURES.iter().map(|f| fixture(f)).collect();
    for i in 0..n {
        let mut b = match i % 4 {
            0 => (0..rng.below(300)).map(|_| rng.next() as u8).collect::<Vec<u8>>(),
            _ => files[rng.below(files.len())].clone(),
        };
        for _ in 0..1 + rng.below(8) {
            if b.is_empty() {
                break;
            }
            let at = rng.below(b.len());
            match rng.below(4) {
                0 => b[at] = rng.next() as u8,
                1 => b.truncate(at),
                2 => b.insert(at, [b'\n', b',', b'\t', b'"', 0, 0xFF][rng.below(6)]),
                _ => {
                    let end = (at + rng.below(64)).min(b.len());
                    b.drain(at..end);
                }
            }
        }
        let o = opts(&mut rng);
        for op in ["read", "layout", "document"] {
            let out = labelprint::run(op, &b, o.as_bytes());
            assert!(out.meta.starts_with('{') && out.meta.ends_with('}'), "{op}");
            labelprint::jv::parse(out.meta.as_bytes()).unwrap();
        }
    }
    eprintln!("robust: {n} mutated inputs through read, layout and document without a panic");
}

#[test]
fn big_lists_stay_quick() {
    let mut csv = String::from("이름,우편번호,주소,상세주소\n");
    for i in 0..5000 {
        csv.push_str(&format!("사람{i},{:05},서울특별시 강남구 테헤란로 {i},{}동 {}호\n", 6000 + i % 3000, 100 + i % 50, i));
    }
    let t = std::time::Instant::now();
    let o = labelprint::run("layout", csv.as_bytes(), b"{\"name\":\"a.csv\",\"template\":\"a4-24\"}");
    let took = t.elapsed();
    assert!(o.meta.contains("\"labels\":5000"));
    eprintln!("robust: 5,000 addresses laid out in {:.0} ms ({} KB of markup)", took.as_secs_f64() * 1000.0, o.data.len() / 1024);
    assert!(took.as_secs_f64() < 5.0);
}

#[test]
fn huge_font_sizes_are_bounded() {
    // a size the person may not ask for (1e308 - 0.25 is 1e308; 1e400 reads as infinity):
    // every template still lays out, at no more than 28 pt
    let list = "김민준\t04524\t서울특별시 중구 세종대로 110\t2층 민원실\n".as_bytes();
    for t in ["env-small", "env-large", "a4-8", "a4-65"] {
        for p in ["1e308", "1e400", "-3", "0.001"] {
            let o = format!("{{\"template\":\"{t}\",\"max_pt\":{p},\"sender\":\"서울특별시 중구 세종대로 110\",\"boxes\":true}}");
            let out = labelprint::run("layout", list, o.as_bytes());
            let v = labelprint::jv::parse(out.meta.as_bytes()).unwrap();
            assert_eq!(labelprint::jv::u32_of(&v, "labels"), Some(1), "{t} {p}: {}", out.meta);
            for b in labelprint::jv::arr_of(&v, "boxes") {
                for l in labelprint::jv::arr_of(b, "lines") {
                    assert!(labelprint::jv::f64_of(l, "pt").unwrap() <= 28.0 * 1.15 + 1e-9, "{t} {p}");
                }
            }
        }
    }
}
