//! Address classification: registry spot checks, and agreement with the
//! stable predicates of Rust's `std::net` on a million random addresses.

mod common;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use common::Rng;
use ipresolve::class::{classify_v4, classify_v6, effective, teredo_server};
use ipresolve::{Kind, classify};

#[test]
fn registry_spot_checks() {
    let cases: &[(&str, Kind, bool)] = &[
        ("0.0.0.0", Kind::Unspecified, false),
        ("0.1.2.3", Kind::ThisNetwork, false),
        ("10.255.255.255", Kind::Private, false),
        ("100.64.0.0", Kind::SharedAddressSpace, false),
        ("100.127.255.255", Kind::SharedAddressSpace, false),
        ("100.128.0.0", Kind::Global, true),
        ("127.255.255.255", Kind::Loopback, false),
        ("169.254.169.254", Kind::LinkLocal, false),
        ("172.15.255.255", Kind::Global, true),
        ("172.16.0.0", Kind::Private, false),
        ("172.31.255.255", Kind::Private, false),
        ("172.32.0.0", Kind::Global, true),
        ("192.0.0.0", Kind::ProtocolAssignment, false),
        ("192.0.0.8", Kind::ProtocolAssignment, false),
        ("192.0.0.9", Kind::GlobalService, true),
        ("192.0.0.10", Kind::GlobalService, true),
        ("192.0.0.170", Kind::ProtocolAssignment, false),
        ("192.0.2.1", Kind::Documentation, false),
        ("192.31.196.1", Kind::GlobalService, true),
        ("192.52.193.1", Kind::GlobalService, true),
        ("192.88.99.1", Kind::Deprecated6to4Relay, false),
        ("192.168.0.1", Kind::Private, false),
        ("192.175.48.1", Kind::GlobalService, true),
        ("198.18.0.0", Kind::Benchmarking, false),
        ("198.19.255.255", Kind::Benchmarking, false),
        ("198.20.0.0", Kind::Global, true),
        ("198.51.100.1", Kind::Documentation, false),
        ("203.0.113.1", Kind::Documentation, false),
        ("224.0.0.1", Kind::Multicast, false),
        ("239.255.255.255", Kind::Multicast, false),
        ("240.0.0.1", Kind::Reserved, false),
        ("255.255.255.254", Kind::Reserved, false),
        ("255.255.255.255", Kind::Broadcast, false),
        ("8.8.8.8", Kind::Global, true),
        ("::", Kind::Unspecified, false),
        ("::1", Kind::Loopback, false),
        ("::2", Kind::Ipv4Compatible, false),
        ("::127.0.0.1", Kind::Ipv4Compatible, false),
        ("::ffff:8.8.8.8", Kind::Ipv4Mapped, false),
        ("64:ff9b::8.8.8.8", Kind::Nat64, true),
        ("64:ff9b:1::1", Kind::Nat64Local, false),
        ("100::1", Kind::Discard, false),
        ("100:0:0:1::1", Kind::DummyPrefix, false),
        ("2001::1", Kind::Teredo, false),
        ("2001:1::1", Kind::GlobalService, true),
        ("2001:1::4", Kind::ProtocolAssignment, false),
        ("2001:2::1", Kind::Benchmarking, false),
        ("2001:3::1", Kind::GlobalService, true),
        ("2001:4:112::1", Kind::GlobalService, true),
        ("2001:10::1", Kind::DeprecatedOrchid, false),
        ("2001:20::1", Kind::GlobalService, true),
        ("2001:30::1", Kind::GlobalService, true),
        ("2001:200::1", Kind::Global, true),
        ("2001:db8::1", Kind::Documentation, false),
        ("2002::1", Kind::SixToFour, false),
        ("2606:4700:4700::1111", Kind::Global, true),
        ("2620:4f:8000::1", Kind::GlobalService, true),
        ("3fff::1", Kind::Documentation, false),
        ("3fff:1000::", Kind::Global, true),
        ("5f00::1", Kind::SegmentRouting, false),
        ("fc00::1", Kind::UniqueLocal, false),
        ("fdff:ffff::1", Kind::UniqueLocal, false),
        ("fe80::1", Kind::LinkLocal, false),
        ("febf::1", Kind::LinkLocal, false),
        ("fec0::1", Kind::SiteLocal, false),
        ("ff02::1", Kind::Multicast, false),
    ];
    for &(s, kind, global) in cases {
        let i = classify(s.parse().unwrap());
        assert_eq!((i.kind, i.global), (kind, global), "{s}");
    }
    println!("class: {} registry entries classified as listed", cases.len());
}

#[test]
fn embedded_ipv4() {
    let e = |s: &str| classify(s.parse().unwrap()).embedded.map(|a| a.to_string());
    assert_eq!(e("::ffff:127.0.0.1").as_deref(), Some("127.0.0.1"));
    assert_eq!(e("64:ff9b::a9fe:a9fe").as_deref(), Some("169.254.169.254"));
    assert_eq!(e("2002:c0a8:0101::1").as_deref(), Some("192.168.1.1"));
    assert_eq!(e("::7f00:1").as_deref(), Some("127.0.0.1"));
    // Teredo: client is the inverted low 32 bits, server is bits 32..64.
    let t: Ipv6Addr = "2001:0:4136:e378:8000:63bf:3fff:fdd2".parse().unwrap();
    assert_eq!(classify_v6(t).embedded, Some(Ipv4Addr::new(192, 0, 2, 45)));
    assert_eq!(teredo_server(t), Some(Ipv4Addr::new(65, 54, 227, 120)));
    assert!(!classify("64:ff9b::7f00:1".parse().unwrap()).is_public());
    assert!(classify("64:ff9b::808:808".parse().unwrap()).is_public());
    assert_eq!(effective("::ffff:10.0.0.1".parse().unwrap()), "10.0.0.1".parse::<IpAddr>().unwrap());
}

/// Rust's stable predicates are a subset of the registry; wherever one says
/// yes, the classification must say the matching kind (or a more specific
/// non-global one), and public addresses never satisfy any of them.
#[test]
fn agrees_with_std_predicates() {
    let mut r = Rng(0x5eed);
    let n = 1_000_000;
    for _ in 0..n {
        let a = Ipv4Addr::from(r.next() as u32);
        let i = classify_v4(a);
        if a.is_loopback() {
            assert_eq!(i.kind, Kind::Loopback, "{a}");
        }
        if a.is_private() {
            assert_eq!(i.kind, Kind::Private, "{a}");
        }
        if a.is_link_local() {
            assert_eq!(i.kind, Kind::LinkLocal, "{a}");
        }
        if a.is_multicast() {
            assert_eq!(i.kind, Kind::Multicast, "{a}");
        }
        if a.is_documentation() {
            assert_eq!(i.kind, Kind::Documentation, "{a}");
        }
        if a.is_broadcast() {
            assert_eq!(i.kind, Kind::Broadcast, "{a}");
        }
        if i.global {
            assert!(!(a.is_loopback() || a.is_private() || a.is_link_local() || a.is_multicast() || a.is_documentation() || a.is_unspecified()), "{a}");
        }
        // Bias half the IPv6 samples into the special /16s.
        let hi = if r.chance(1, 2) { *r.pick(&[0u128, 0x64ff9b, 0x2001, 0x2002, 0xfc00, 0xfd00, 0xfe80, 0xfec0, 0xff02, 0x100, 0x3fff, 0x5f00]) } else { 0 };
        let x = ((r.next() as u128) << 64 | r.next() as u128) >> if hi != 0 { 16 } else { 0 } | hi << 112;
        let b = Ipv6Addr::from(x);
        let j = classify_v6(b);
        if b.is_loopback() {
            assert_eq!(j.kind, Kind::Loopback, "{b}");
        }
        if b.is_unspecified() {
            assert_eq!(j.kind, Kind::Unspecified, "{b}");
        }
        if b.is_multicast() {
            assert_eq!(j.kind, Kind::Multicast, "{b}");
        }
        if b.is_unique_local() {
            assert_eq!(j.kind, Kind::UniqueLocal, "{b}");
        }
        if b.is_unicast_link_local() {
            assert_eq!(j.kind, Kind::LinkLocal, "{b}");
        }
        if j.global {
            assert!(!(b.is_loopback() || b.is_unspecified() || b.is_multicast() || b.is_unique_local() || b.is_unicast_link_local()), "{b}");
        }
    }
    println!("class: {n} random IPv4 + {n} random IPv6 agree with std::net predicates");
}
