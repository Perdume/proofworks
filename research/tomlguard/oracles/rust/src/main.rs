//! usage: tomlguard-oracle-rust PARSER DOCS.json > OUT.json (see ../py/driver.py)
//! PARSER: toml08 | toml12;  `bench FILE...` times toml 1.2.3 parsing
use serde_json::{json, Map, Value as J};

fn bits(f: f64) -> String {
    if f.is_nan() {
        "nan".into()
    } else {
        format!("{:016x}", f.to_bits())
    }
}

macro_rules! tagger {
    ($name:ident, $m:ident) => {
        fn $name(v: &$m::Value) -> J {
            use $m::Value as V;
            match v {
                V::String(s) => json!(["s", s]),
                V::Integer(i) => json!(["i", i.to_string()]),
                V::Float(f) => json!(["f", bits(*f)]),
                V::Boolean(b) => json!(["b", b]),
                V::Datetime(d) => json!(["dt", d.to_string()]),
                V::Array(a) => json!(["a", a.iter().map($name).collect::<Vec<_>>()]),
                V::Table(t) => {
                    let mut m = Map::new();
                    for (k, x) in t.iter() {
                        m.insert(k.clone(), $name(x));
                    }
                    json!(["t", m])
                }
            }
        }
    };
}
tagger!(tag08, toml08);
tagger!(tag12, toml12);

fn bench(path: &str) {
    let text = std::fs::read_to_string(path).unwrap();
    let mb = text.len() as f64 / 1e6;
    let mut best = f64::MAX;
    for _ in 0..5 {
        let t = std::time::Instant::now();
        let doc = text.parse::<toml12::Table>().unwrap();
        best = best.min(t.elapsed().as_secs_f64());
        std::hint::black_box(doc);
    }
    println!(
        "toml 1.2.3 {path}: {mb:.1} MB in {:.1} ms = {:.0} MB/s (best of 5)",
        best * 1e3,
        mb / best
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args[1] == "bench" {
        for p in &args[2..] {
            bench(p);
        }
        return;
    }
    let docs: Vec<(String, String)> =
        serde_json::from_str(&std::fs::read_to_string(&args[2]).unwrap()).unwrap();
    let mut out = Map::new();
    for (name, text) in docs {
        let r = std::panic::catch_unwind(|| match args[1].as_str() {
            "toml08" => text
                .parse::<toml08::Table>()
                .map(|t| tag08(&toml08::Value::Table(t)))
                .map_err(|e| e.to_string()),
            "toml12" => text
                .parse::<toml12::Table>()
                .map(|t| tag12(&toml12::Value::Table(t)))
                .map_err(|e| e.to_string()),
            p => panic!("unknown parser {p}"),
        });
        let entry = match r {
            Ok(Ok(v)) => json!({"ok": true, "v": v}),
            Ok(Err(e)) => {
                json!({"ok": false, "e": e.lines().next().unwrap_or("").chars().take(200).collect::<String>()})
            }
            Err(_) => json!({"ok": false, "e": "panic"}),
        };
        out.insert(name, entry);
    }
    println!("{}", J::Object(out));
}
