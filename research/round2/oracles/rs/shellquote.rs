use shell_quote::{Bash, Sh};
fn js(s: &str) -> String { let mut o = String::from("\""); for c in s.chars() { match c { '"' => o += "\\\"", '\\' => o += "\\\\", c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' => o += &format!("\\u{:04x}", c as u32), c => o.push(c) } } o + "\"" }
fn main() {
    // strings.json was written by Python json.dump (ASCII-escaped); decode \uXXXX and simple escapes
    let raw = std::fs::read_to_string("/tmp/probe_r2/shq/strings.json").unwrap();
    let mut xs = Vec::new(); let mut cur = String::new(); let mut it = raw.chars().peekable(); let mut inq = false;
    while let Some(c) = it.next() {
        if !inq { if c == '"' { inq = true } continue }
        match c {
            '"' => { inq = false; xs.push(std::mem::take(&mut cur)) }
            '\\' => match it.next().unwrap() {
                'u' => { let h: String = (0..4).map(|_| it.next().unwrap()).collect(); cur.push(char::from_u32(u32::from_str_radix(&h, 16).unwrap()).unwrap()) }
                'n' => cur.push('\n'), 't' => cur.push('\t'), 'r' => cur.push('\r'), x => cur.push(x),
            },
            c => cur.push(c),
        }
    }
    let mut out = String::from("{");
    let impls: Vec<(&str, Box<dyn Fn(&str) -> Option<String>>)> = vec![
        ("rust shlex::try_quote", Box::new(|s| shlex::try_quote(s).ok().map(|c| c.into_owned()))),
        ("rust shell-escape", Box::new(|s| Some(shell_escape::unix::escape(s.into()).into_owned()))),
        ("rust shell-words::quote", Box::new(|s| Some(shell_words::quote(s).into_owned()))),
        ("rust shell-quote Bash", Box::new(|s| String::from_utf8(Bash::quote_vec(s)).ok())),
        ("rust shell-quote Sh", Box::new(|s| String::from_utf8(Sh::quote_vec(s)).ok())),
    ];
    for (name, f) in &impls {
        let v: Vec<String> = xs.iter().map(|x| f(x).map(|q| js(&q)).unwrap_or("null".into())).collect();
        out += &format!("\"{name}\": [{}],", v.join(","));
    }
    out.pop(); out += "}";
    std::fs::write("/tmp/probe_r2/shq/q_rs.json", out).unwrap();
    eprintln!("{} strings", xs.len());
}
