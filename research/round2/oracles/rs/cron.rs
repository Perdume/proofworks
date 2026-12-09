use chrono::{TimeZone, Utc};
use std::io::BufRead;
use std::str::FromStr;
fn main() {
    let f = std::fs::File::open("/tmp/probe_r2/cron/cases.jsonl").unwrap();
    let start = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
    let cases: Vec<(String, usize)> = std::io::BufReader::new(f).lines().map(|l| {
        let l = l.unwrap();
        let e = l.split("\"expr\": \"").nth(1).unwrap().split('"').next().unwrap().to_string();
        let n = l.split("\"ref\": [").nth(1).unwrap().matches('T').count();
        (e, n)
    }).collect();
    let mut out = String::from("{");
    for name in ["croner-rs", "saffron", "cron-rs(0 sec prefix)"] {
        let t = std::time::Instant::now();
        let mut rows = Vec::new();
        for (e, n) in &cases {
            let r: Result<Vec<String>, String> = (|| {
                let mut v = Vec::new();
                match name {
                    "croner-rs" => {
                        let c = croner::Cron::from_str(e).map_err(|x| format!("{x:?}"))?;
                        let mut t = start;
                        for _ in 0..*n { t = c.find_next_occurrence(&t, false).map_err(|x| format!("{x:?}"))?; v.push(t.format("%Y-%m-%dT%H:%M").to_string()); }
                    }
                    "saffron" => {
                        let c = saffron::Cron::from_str(e).map_err(|x| format!("{x:?}"))?;
                        let mut t = start;
                        for _ in 0..*n { t = c.next_after(t).ok_or("none")?; v.push(t.format("%Y-%m-%dT%H:%M").to_string()); }
                    }
                    _ => {
                        let s = cron::Schedule::from_str(&format!("0 {e}")).map_err(|x| format!("{x}"))?;
                        for t in s.after(&start).take(*n) { v.push(t.format("%Y-%m-%dT%H:%M").to_string()); }
                    }
                }
                Ok(v)
            })();
            rows.push(match r { Ok(v) => format!("[{}]", v.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(",")), Err(x) => format!("\"ERR:{}\"", x.chars().filter(|c| *c != '"' && *c != '\\').take(40).collect::<String>()) });
        }
        eprintln!("{name} {:.0} exprs/s", cases.len() as f64 / t.elapsed().as_secs_f64());
        out += &format!("\"{name}\": [{}],", rows.join(","));
    }
    out.pop(); out += "}";
    std::fs::write("/tmp/probe_r2/cron/out_rs.json", out).unwrap();
}
