use ignore::gitignore::GitignoreBuilder;
use std::io::BufRead;
fn main() {
    let f = std::fs::File::open("/tmp/probe_r2/gitignore/cases.jsonl").unwrap();
    let t = std::time::Instant::now();
    let mut out = Vec::new();
    let mut n = 0;
    for line in std::io::BufReader::new(f).lines() {
        let line = line.unwrap();
        // tiny JSON extraction: reuse python-produced arrays via a dumb parser
        let v: Vec<Vec<String>> = parse(&line);
        let (pats, files) = (&v[0], &v[1]);
        let mut b = GitignoreBuilder::new("/r");
        for p in pats { let _ = b.add_line(None, p); }
        let res = match b.build() {
            Ok(g) => {
                let mut r: Vec<String> = files.iter().filter(|f| g.matched_path_or_any_parents(format!("/r/{f}"), false).is_ignore()).cloned().collect();
                r.sort(); format!("{:?}", r)
            }
            Err(e) => format!("\"ERR:{}\"", e.to_string().replace('"', "'").chars().take(30).collect::<String>()),
        };
        out.push(res); n += 1;
    }
    eprintln!("rust-ignore {:.0} cases/s", n as f64 / t.elapsed().as_secs_f64());
    std::fs::write("/tmp/probe_r2/gitignore/out_rs.txt", out.join("\n")).unwrap();
}
// extract "pats":[..] and "files":[..] string arrays (JSON escapes \\ and \" only)
fn parse(l: &str) -> Vec<Vec<String>> {
    ["\"pats\": [", "\"files\": ["].iter().map(|k| {
        let s = &l[l.find(k).unwrap() + k.len()..];
        let mut v = Vec::new(); let mut cur = String::new(); let mut inq = false; let mut esc = false;
        for ch in s.chars() {
            if inq { if esc { cur.push(ch); esc = false } else if ch == '\\' { esc = true } else if ch == '"' { inq = false; v.push(std::mem::take(&mut cur)) } else { cur.push(ch) } }
            else if ch == '"' { inq = true } else if ch == ']' { break }
        }
        v
    }).collect()
}
