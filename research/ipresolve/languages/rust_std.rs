// Rust std over the ipresolve corpus: str::parse::<IpAddr>.
use std::io::BufRead;
fn main() {
    let f = std::fs::File::open(std::env::args().nth(1).unwrap()).unwrap();
    for line in std::io::BufReader::new(f).lines() {
        let line = line.unwrap();
        let h = line.split('\t').next().unwrap();
        let b: Vec<u8> = (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect();
        let parsed = std::str::from_utf8(&b).ok().and_then(|s| s.parse::<std::net::IpAddr>().ok());
        match parsed {
            Some(ip) => println!("{{\"hex\":\"{h}\",\"rust\":\"{ip}\"}}"),
            None => println!("{{\"hex\":\"{h}\",\"rust\":null}}"),
        }
    }
}
