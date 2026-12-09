//! multer oracle for multiguard: multer 3.1.0 as axum's `Multipart` extractor uses it
//! (`multer::parse_boundary(content-type)` then `next_field` in order) -> L view.
//! Input lines: id \t content-type hex \t body hex. Output: id \t view.
use std::io::{BufRead, Write};

fn hx(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}
fn short(e: impl std::fmt::Display) -> String {
    let s: String = e.to_string().chars().take(40).collect();
    s.chars().map(|c| if (' '..='~').contains(&c) && !"|;\t".contains(c) { c } else { '_' }).collect()
}

fn view(ct: &[u8], body: Vec<u8>) -> String {
    let ct = match std::str::from_utf8(ct) {
        Ok(s) => s,
        Err(_) => return "E:ct-not-utf8".into(),
    };
    let boundary = match multer::parse_boundary(ct) {
        Ok(b) => b,
        Err(e) => return format!("E:{}", short(e)),
    };
    let stream = futures_util::stream::once(async move { Ok::<_, std::io::Error>(bytes::Bytes::from(body)) });
    let mut mp = multer::Multipart::new(stream, boundary);
    futures_executor::block_on(async move {
        let mut parts = Vec::new();
        loop {
            match mp.next_field().await {
                Ok(None) => break,
                Ok(Some(f)) => {
                    let n = f.name().map(|s| hx(s.as_bytes())).unwrap_or("-".into());
                    let fname = f.file_name().map(|s| hx(s.as_bytes())).unwrap_or("-".into());
                    let t = f.content_type().map(|m| hx(m.to_string().as_bytes())).unwrap_or("-".into());
                    match f.bytes().await {
                        Ok(d) => parts.push(format!("n={n};f={fname};t={t};d={}", hx(&d))),
                        Err(e) => return format!("E:{}", short(e)),
                    }
                }
                Err(e) => return format!("E:{}", short(e)),
            }
        }
        format!("L:{}", parts.join("|"))
    })
}

fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::BufWriter::new(std::io::stdout());
    for line in stdin.lock().lines() {
        let line = line.unwrap();
        let mut f = line.split('\t');
        let id = f.next().unwrap();
        let ct = unhex(f.next().unwrap());
        let body = unhex(f.next().unwrap_or(""));
        let v = std::panic::catch_unwind(|| view(&ct, body)).unwrap_or_else(|_| "E:panic".into());
        writeln!(out, "{id}\t{v}").unwrap();
    }
}
