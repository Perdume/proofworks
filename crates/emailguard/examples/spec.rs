//! Print emailguard's verdicts on a hex corpus in the format of
//! research/emailguard/spec/check.py (one flag per judgment, same order).
//!
//!     cargo run --release -p emailguard --example spec -- corpus.hex > verdicts.txt
use emailguard::{html, rfc5321, rfc5322};

fn unhex(s: &str) -> String {
    let b: Vec<u8> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect();
    String::from_utf8(b).unwrap()
}

fn flags(s: &str) -> String {
    let o = |obsolete, utf8| rfc5322::Options { obsolete, utf8 };
    let m = |smtputf8, unregistered_tags, no_limits| rfc5321::Options { smtputf8, unregistered_tags, no_limits };
    let v = [
        rfc5322::parse_addr_spec(s, o(false, false)).is_ok(),
        rfc5322::parse_addr_spec(s, o(true, false)).is_ok(),
        rfc5322::parse_mailbox(s, o(false, false)).is_ok(),
        rfc5322::parse_mailbox(s, o(true, false)).is_ok(),
        rfc5322::parse_addr_spec(s, o(false, true)).is_ok(),
        rfc5322::parse_addr_spec(s, o(true, true)).is_ok(),
        rfc5322::parse_mailbox(s, o(false, true)).is_ok(),
        rfc5322::parse_mailbox(s, o(true, true)).is_ok(),
        rfc5321::parse_mailbox(s, m(false, false, false)).is_ok(),
        rfc5321::parse_mailbox(s, m(true, false, false)).is_ok(),
        rfc5321::parse_mailbox(s, m(false, true, true)).is_ok(),
        html::is_valid_email(s),
    ];
    v.iter().map(|&b| if b { '1' } else { '0' }).collect()
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: spec <corpus.hex>");
    let mut out = String::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        out.push_str(&flags(&unhex(line)));
        out.push('\n');
    }
    print!("{out}");
}
