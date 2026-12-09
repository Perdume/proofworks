//! Print a Markdown table: which models accept each string, and the RFC verdicts.
//!
//!     cargo run --release -p emailguard --example acceptance -- strings.hex
use emailguard::models::Model;
use emailguard::{html, rfc5321, rfc5322};

fn unhex(s: &str) -> String {
    let b: Vec<u8> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect();
    String::from_utf8(b).unwrap()
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: acceptance <strings.hex>");
    let mut head = String::from("| string | 5321 | 5322 | HTML |");
    for m in Model::ALL {
        head.push_str(&format!(" {} |", m.id()));
    }
    println!("{head}");
    println!("{}", "|---".repeat(4 + Model::ALL.len()) + "|");
    let y = |b: bool| if b { "✓" } else { "·" };
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let s = unhex(line);
        let r5321 = rfc5321::parse_mailbox(&s, rfc5321::Options::default()).is_ok();
        let u5321 = rfc5321::parse_mailbox(&s, rfc5321::Options { smtputf8: true, ..Default::default() }).is_ok();
        let o = rfc5322::Options { obsolete: true, utf8: true };
        let r5322 = match rfc5322::parse_mailbox(&s, o) {
            Ok(m) if m.addr.obsolete => "obs",
            Ok(_) => "✓",
            Err(_) => "·",
        };
        let c5321 = if r5321 {
            "✓"
        } else if u5321 {
            "utf8"
        } else {
            "·"
        };
        let mut row = format!("| `{}` | {c5321} | {r5322} | {} |", s.replace('|', "\\|"), y(html::is_valid_email(&s)));
        for m in Model::ALL {
            let r = m.read(&s);
            row.push_str(&format!(
                " {} |",
                match r {
                    emailguard::models::Reading::Accept(_) => "✓",
                    emailguard::models::Reading::Reject => "·",
                    emailguard::models::Reading::Unmodeled => "n/m",
                }
            ));
        }
        println!("{row}");
    }
}
