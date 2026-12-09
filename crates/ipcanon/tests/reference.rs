//! Oracle tests for the `ipcanon` crate: a differential against CPython's
//! `ipaddress` module (RFC 5952 `.compressed`; Go `net/netip` agrees).
mod corpus;

use ipcanon::{canonical, is_canonical, parse};

#[test]
fn rfc5952_documented() {
    assert_eq!(canonical("2001:0DB8:0:0:0:0:0:1").unwrap(), "2001:db8::1");
    assert_eq!(canonical("2001:db8::0:1").unwrap(), "2001:db8::1");
    assert_eq!(canonical("1:0:0:4:0:0:0:8").unwrap(), "1:0:0:4::8"); // longest run, not leftmost
    assert_eq!(canonical("0:0:0:0:0:0:0:0").unwrap(), "::");
    assert_eq!(canonical("::FFFF:192.168.0.1").unwrap(), "::ffff:192.168.0.1");
    // a single zero group is NOT compressed (RFC 5952 §4.2.2).
    assert_eq!(canonical("1:2:3:4:5:6:0:8").unwrap(), "1:2:3:4:5:6:0:8");
    assert_eq!(canonical("1.2.3.4").unwrap(), "1.2.3.4");
    assert_eq!(canonical("01.2.3.4"), None); // leading zero rejected
    assert_eq!(canonical("1.2.3.4%eth0"), None); // IPv4 may not carry a zone
    assert_eq!(canonical("fe80::0001%eth0").unwrap(), "fe80::1%eth0"); // zone preserved
    assert!(!is_canonical("2001:DB8::1"));
    assert!(is_canonical("2001:db8::1"));
    println!("documented: RFC 5952 compression, mapped dotted-quad, strict parse rules hold");
}

#[test]
fn differential_against_ipaddress() {
    let mut rejected = 0usize;
    let mut noncanon = 0usize;
    for (input, expect) in corpus::CASES {
        let ours = canonical(input);
        match expect {
            Some(canon) => {
                assert_eq!(ours.as_deref(), Some(*canon), "canonical({input:?})");
                // the canonical form must itself be canonical and idempotent.
                assert!(is_canonical(canon), "{canon:?} must be canonical");
                assert_eq!(canonical(canon).as_deref(), Some(*canon), "idempotent {canon:?}");
                if input != canon {
                    noncanon += 1;
                }
                if !input.contains('%') {
                    assert!(parse(input).is_some());
                }
            }
            None => {
                assert!(ours.is_none(), "{input:?} rejected by ipaddress must be rejected by us");
                rejected += 1;
            }
        }
    }
    println!(
        "oracle: {}/{} CPython ipaddress cases agree ({} rejected, {} accepted-but-non-canonical flagged), 0 mismatch",
        corpus::CASES.len(), corpus::CASES.len(), rejected, noncanon
    );
}
