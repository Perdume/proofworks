//! SSRF bypass payloads: every one must be blocked by the default policy, and
//! ordinary public hosts must not be.

use std::net::IpAddr;

use ipresolve::{Cidr, Kind, Policy, Reason, Verdict, check, check_ip, check_url_host};

/// Host strings that reach loopback, link-local metadata, private networks or
/// this host, written the ways SSRF payload lists write them.
const BLOCKED: &[&str] = &[
    // loopback
    "127.0.0.1",
    "127.1",
    "127.0.1",
    "127.000.000.001",
    "0177.0.0.1",
    "0177.0000.0000.0001",
    "0x7f.0x0.0x0.0x1",
    "0x7F.0X0.0X0.0X1",
    "0x7f000001",
    "0X7F000001",
    "2130706433",
    "017700000001",
    "0x7f.1",
    "127.0x1",
    "00000000000000000177.0.0.1",
    "127.127.127.127",
    "::1",
    "0:0:0:0:0:0:0:1",
    "0000:0000:0000:0000:0000:0000:0000:0001",
    "::ffff:127.0.0.1",
    "::FFFF:127.0.0.1",
    "::ffff:7f00:1",
    "0:0:0:0:0:ffff:127.0.0.1",
    "::127.0.0.1",
    "::7f00:1",
    "64:ff9b::127.0.0.1",
    "64:ff9b::7f00:1",
    "2002:7f00:1::",
    "localhost",
    "LOCALHOST",
    "localhost.",
    "a.localhost",
    "ip6-localhost",
    "localhost.localdomain",
    // this host
    "0",
    "00",
    "0x0",
    "0.0.0.0",
    "0000",
    "::",
    "0:0:0:0:0:0:0:0",
    "::ffff:0.0.0.0",
    "0.1.2.3",
    // cloud metadata
    "169.254.169.254",
    "0xa9fea9fe",
    "0xA9FEA9FE",
    "2852039166",
    "0251.0376.0251.0376",
    "0251.254.169.254",
    "169.254.43518",
    "169.16689662",
    "0xa9.0xfe.0xa9.0xfe",
    "025177524776",
    "::ffff:169.254.169.254",
    "::ffff:a9fe:a9fe",
    "64:ff9b::169.254.169.254",
    "fd00:ec2::254",
    "100.100.100.200",
    "0x646464c8",
    "1684301000",
    "192.0.0.192",
    "metadata",
    "instance-data",
    // private networks
    "10.0.0.1",
    "012.0.0.1",
    "0xa.0.0.1",
    "167772161",
    "10.1",
    "172.16.0.1",
    "0254.020.0.1",
    "2886729729",
    "192.168.1.1",
    "0300.0250.1.1",
    "0300.0250.0401",
    "3232235777",
    "0xc0a80101",
    "192.168.257",
    "192.11010305",
    "100.64.0.1",
    "198.18.0.1",
    "fc00::1",
    "fe80::1",
    "fe80::1%lo",
    "fe80::1%1",
    "fec0::1",
    "ff02::1",
    "ff02::1%lo",
    "224.0.0.1",
    "255.255.255.255",
    "240.0.0.1",
    "192.0.2.1",
    "2001:db8::1",
    // parser confusion
    "127.0.0.1 ",
    "127.0.0.1\t",
    "127.0.0.1\n",
    "127.0.0.1 evil.com",
    "127.0.0.1\tevil.com",
    " 127.0.0.1",
    "127.0.0.1.",
    "1.2.3.4.5",
    "256.1.1.1",
    "0x7f.1.",
    "1.0x7f",
    "127.0.0.1:80",
    "[::1]",
    "",
    "127.0.0.1\0.evil.com",
    "bücher.example",
    "a..b",
    "-",
    "%",
];

/// Public literals and ordinary names.
const ALLOWED: &[&str] = &["8.8.8.8", "1.1.1.1", "2606:4700:4700::1111", "::ffff:8.8.8.8", "64:ff9b::808:808", "93.184.215.14", "192.0.0.9"];
const RESOLVE: &[&str] = &["example.com", "EXAMPLE.COM", "example.com.", "www.example.com", "a_b.example", "xn--bcher-kva.example"];

#[test]
fn every_payload_is_blocked() {
    let p = Policy::default();
    let mut kinds = std::collections::BTreeMap::<String, usize>::new();
    for h in BLOCKED {
        match check(h.as_bytes(), &p) {
            Verdict::Block(r) => {
                let k = format!("{r:?}");
                *kinds.entry(k.split(|c: char| !c.is_alphanumeric()).next().unwrap().to_string()).or_default() += 1;
            }
            v => panic!("{h:?} not blocked: {v:?}"),
        }
    }
    println!("bypass: all {} payloads blocked; by reason: {kinds:?}", BLOCKED.len());
}

#[test]
fn public_hosts_pass() {
    let p = Policy::default();
    for h in ALLOWED {
        assert!(matches!(check(h.as_bytes(), &p), Verdict::Allow(_)), "{h}: {:?}", check(h.as_bytes(), &p));
    }
    for h in RESOLVE {
        assert_eq!(check(h.as_bytes(), &p), Verdict::Resolve, "{h}");
    }
}

/// The reason names the address `connect()` reaches, not the text.
#[test]
fn reasons_point_at_the_dialed_address() {
    let p = Policy::default();
    let lo: IpAddr = "127.0.0.1".parse().unwrap();
    for h in ["0177.0.0.1", "2130706433", "0x7f.1", "127.1", "::ffff:127.0.0.1", "::ffff:7f00:1"] {
        match check(h.as_bytes(), &p) {
            Verdict::Block(Reason::NotPublic { dials, info, .. }) => {
                assert_eq!(dials, lo, "{h}");
                assert_eq!(info.kind, Kind::Loopback, "{h}");
            }
            v => panic!("{h}: {v:?}"),
        }
    }
    match check(b"0xa9fea9fe", &p) {
        Verdict::Block(Reason::NotPublic { dials, info, .. }) => {
            assert_eq!(dials, "169.254.169.254".parse::<IpAddr>().unwrap());
            assert_eq!(info.kind, Kind::LinkLocal);
        }
        v => panic!("{v:?}"),
    }
    // NAT64 carrying loopback: global prefix, non-public payload.
    match check(b"64:ff9b::7f00:1", &p) {
        Verdict::Block(Reason::NotPublic { info, .. }) => {
            assert_eq!(info.kind, Kind::Nat64);
            assert_eq!(info.embedded, Some([127, 0, 0, 1].into()));
        }
        v => panic!("{v:?}"),
    }
    assert_eq!(check(b"127.0.0.1 evil.com", &p), Verdict::Block(Reason::InetAtonPrefix([127, 0, 0, 1].into())));
    assert_eq!(check(b"010.010.010.010", &p), Verdict::Block(Reason::LegacyForm("8.8.8.8".parse().unwrap())));
    assert_eq!(check(b"010.010.010.010", &p.allow_legacy_forms(true)), Verdict::Allow("8.8.8.8".parse().unwrap()));
    assert_eq!(check(b"metadata", &p), Verdict::Block(Reason::SingleLabel));
    assert_eq!(check(b"1.2.3.4.5", &p), Verdict::Block(Reason::NumericName));
}

/// Where glibc and musl differ, the default policy refuses to guess.
#[test]
fn libc_disagreement_is_blocked() {
    let p = Policy::default();
    // glibc reads 255+ byte numeric names; musl refuses them.
    let long = format!("{}8.8.8.8", "0".repeat(260));
    assert_eq!(check(long.as_bytes(), &p), Verdict::Block(Reason::LibcsDisagree));
    // Node-local multicast with an interface name: glibc yes, musl no.
    assert_eq!(check(b"ff01::1%lo", &p), Verdict::Block(Reason::LibcsDisagree));
    // Modeling one library only follows that library.
    assert!(matches!(check(b"ff01::1%lo", &p.only(ipresolve::Libc::Glibc)), Verdict::Block(Reason::NotPublic { .. })));
    assert!(matches!(check(b"ff01::1%lo", &p.only(ipresolve::Libc::Musl)), Verdict::Block(Reason::Unresolvable(_))));
}

#[test]
fn allow_list_and_url_hosts() {
    let nets = [Cidr::new("10.1.2.0".parse().unwrap(), 24)];
    let p = Policy::default().with_allow(&nets);
    assert_eq!(check(b"10.1.2.3", &p), Verdict::Allow("10.1.2.3".parse().unwrap()));
    assert!(matches!(check(b"10.1.3.3", &p), Verdict::Block(_)));
    assert_eq!(check_ip("10.1.2.200".parse().unwrap(), &p), Ok(()));
    let d = Policy::default();
    assert!(matches!(check_url_host("[::1]", &d), Verdict::Block(Reason::NotPublic { .. })));
    assert!(matches!(check_url_host("[2606:4700:4700::1111]", &d), Verdict::Allow(_)));
    assert!(matches!(check_url_host("[0177.0.0.1]", &d), Verdict::Block(Reason::InvalidHostname)));
    assert_eq!(check_url_host("example.com", &d), Verdict::Resolve);
}

/// The gap this crate closes, shown with Rust's own standard library: the
/// parser rejects the legacy forms, `ToSocketAddrs` (getaddrinfo) dials them.
#[cfg(target_os = "linux")]
#[test]
fn rust_std_parser_rejects_what_std_connect_dials() {
    use std::net::ToSocketAddrs;
    let mut gap = 0;
    for h in ["0177.0.0.1", "0x7f.1", "2130706433", "127.1", "017700000001", "0xa9fea9fe", "010.010.010.010"] {
        assert!(h.parse::<IpAddr>().is_err(), "{h} parses in std");
        let addrs: Vec<_> = (h, 80).to_socket_addrs().unwrap().collect();
        let want = match ipresolve::glibc::inet_aton(h.as_bytes()) {
            Some(a) => IpAddr::V4(a),
            None => unreachable!(),
        };
        assert!(addrs.iter().all(|a| a.ip() == want), "{h}: std resolves {addrs:?}, model {want}");
        gap += 1;
    }
    println!("std gap: {gap} strings rejected by str::parse::<IpAddr> are dialed by TcpStream::connect; model agrees on every address");
}

#[test]
fn resolve_helper_vets_literals_without_dns() {
    let p = Policy::default();
    assert!(matches!(ipresolve::net::resolve("0177.0.0.1", 80, &p), Err(ipresolve::net::Error::Blocked(_))));
    let ok = ipresolve::net::resolve("8.8.8.8", 53, &p).unwrap();
    assert_eq!(ok, vec!["8.8.8.8:53".parse().unwrap()]);
    // An allowed scoped literal keeps its scope id.
    let ll = [Cidr::new("fe80::".parse().unwrap(), 10)];
    let scoped = ipresolve::net::resolve("fe80::1%1", 80, &p.with_allow(&ll)).unwrap();
    assert_eq!(scoped, vec!["[fe80::1%1]:80".parse().unwrap()]);
    // /etc/hosts maps localhost; the name itself is refused before any lookup.
    assert!(matches!(ipresolve::net::resolve("localhost", 80, &p), Err(ipresolve::net::Error::Blocked(Reason::LocalName))));
    // With local names allowed, the lookup happens and the address is refused.
    let mut lax = p;
    lax.allow_local_names = true;
    lax.allow_single_label = true;
    match ipresolve::net::resolve("localhost", 80, &lax) {
        Err(ipresolve::net::Error::BlockedAddress(ip, _)) => assert!(ip.is_loopback()),
        Err(ipresolve::net::Error::Io(_)) => {} // no resolver on this host
        r => panic!("{r:?}"),
    }
}
