//! CIDR-prefix oracle tests: a differential against CPython `ipaddress`
//! `ip_network` (strict and `strict=False`) and containment. Go `net/netip`
//! agrees. Only `/n` and bare-address forms are covered (netmask strings are
//! out of scope).
mod prefix_corpus;

use ipcanon::{canonical_prefix, network_of, prefix_contains};

#[test]
fn documented_prefixes() {
    assert_eq!(canonical_prefix("192.168.1.0/24").unwrap(), "192.168.1.0/24");
    assert_eq!(canonical_prefix("192.168.1.5/24"), None); // host bits set
    assert_eq!(network_of("192.168.1.5/24").unwrap(), "192.168.1.0/24");
    assert_eq!(canonical_prefix("10.0.0.0/08").unwrap(), "10.0.0.0/8"); // leading zero in len
    assert_eq!(canonical_prefix("1.2.3.4").unwrap(), "1.2.3.4/32"); // bare -> /32
    assert_eq!(canonical_prefix("2001:db8::/129"), None); // len out of range
    assert_eq!(network_of("2001:db8::1/32").unwrap(), "2001:db8::/32");
    assert_eq!(prefix_contains("192.168.1.0/24", "192.168.1.5"), Some(true));
    assert_eq!(prefix_contains("192.168.1.0/24", "192.168.2.5"), Some(false));
    assert_eq!(prefix_contains("10.0.0.0/8", "::1"), Some(false)); // cross-family
    println!("documented: strict/lenient CIDR, leading-zero len, bare address, containment hold");
}

#[test]
fn prefix_differential() {
    let mut rejected = 0usize;
    let mut noncanon = 0usize;
    for (input, strict, lenient) in prefix_corpus::PREFIX {
        assert_eq!(canonical_prefix(input).as_deref(), *strict, "strict {input:?}");
        assert_eq!(network_of(input).as_deref(), *lenient, "lenient {input:?}");
        match strict {
            None => rejected += 1,
            Some(c) if input != c => noncanon += 1,
            _ => {}
        }
    }
    println!(
        "oracle: {}/{} CPython ip_network cases agree (strict + strict=False), {} strict-rejected, {} non-canonical, 0 mismatch",
        prefix_corpus::PREFIX.len(), prefix_corpus::PREFIX.len(), rejected, noncanon
    );
}

#[test]
fn containment_differential() {
    for (prefix, addr, want) in prefix_corpus::CONTAINS {
        assert_eq!(prefix_contains(prefix, addr), Some(*want), "contains({prefix:?},{addr:?})");
    }
    println!("oracle: {}/{} CPython containment cases agree, 0 mismatch", prefix_corpus::CONTAINS.len(), prefix_corpus::CONTAINS.len());
}
