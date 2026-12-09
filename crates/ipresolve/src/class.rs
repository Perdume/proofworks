//! What an address is: the IANA IPv4 and IPv6 Special-Purpose Address
//! Registries, plus multicast, the deprecated site-local and
//! IPv4-compatible ranges, and the IPv4 address embedded in mapped, NAT64,
//! 6to4, Teredo and IPv4-compatible IPv6 addresses.
//!
//! The longest matching prefix wins, as in the registries (192.0.0.9/32 is
//! globally reachable inside the non-global 192.0.0.0/24).

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// The special-purpose range an address falls in, or `Global`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Kind {
    /// No special-purpose range: ordinary public unicast.
    Global,
    /// 0.0.0.0/32 and ::/128. `connect()` to it reaches this host on Linux.
    Unspecified,
    /// 0.0.0.0/8 "this network" (RFC 791).
    ThisNetwork,
    /// 127.0.0.0/8 and ::1/128.
    Loopback,
    /// 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16 (RFC 1918).
    Private,
    /// 100.64.0.0/10 carrier-grade NAT (RFC 6598). Alibaba Cloud metadata
    /// (100.100.100.200) lives here.
    SharedAddressSpace,
    /// 169.254.0.0/16 and fe80::/10. Cloud metadata (169.254.169.254) lives here.
    LinkLocal,
    /// 192.0.0.0/24 and 2001::/23 IETF protocol assignments (except the
    /// anycast services listed as globally reachable).
    ProtocolAssignment,
    /// 192.0.2.0/24, 198.51.100.0/24, 203.0.113.0/24, 2001:db8::/32, 3fff::/20.
    Documentation,
    /// 198.18.0.0/15 and 2001:2::/48.
    Benchmarking,
    /// 240.0.0.0/4 (except the broadcast address).
    Reserved,
    /// 255.255.255.255.
    Broadcast,
    /// 224.0.0.0/4 and ff00::/8.
    Multicast,
    /// 192.88.99.0/24, the deprecated 6to4 relay anycast (RFC 7526).
    Deprecated6to4Relay,
    /// fc00::/7 unique local (RFC 4193). AWS IPv6 metadata (fd00:ec2::254) lives here.
    UniqueLocal,
    /// fec0::/10, deprecated site-local (RFC 3879).
    SiteLocal,
    /// 100::/64 discard-only (RFC 6666).
    Discard,
    /// 100:0:0:1::/64 dummy prefix (RFC 9780).
    DummyPrefix,
    /// ::ffff:0:0/96. On a dual-stack socket `connect()` dials the embedded IPv4.
    Ipv4Mapped,
    /// ::/96 minus :: and ::1, deprecated IPv4-compatible (RFC 4291).
    Ipv4Compatible,
    /// 64:ff9b::/96 well-known NAT64 prefix (RFC 6052): a NAT64 gateway
    /// forwards to the embedded IPv4.
    Nat64,
    /// 64:ff9b:1::/48 local-use NAT64 (RFC 8215).
    Nat64Local,
    /// 2002::/16 6to4 (RFC 3056): embeds an IPv4.
    SixToFour,
    /// 2001::/32 Teredo (RFC 4380): embeds the server and the (inverted) client IPv4.
    Teredo,
    /// 2001:10::/28, deprecated ORCHID.
    DeprecatedOrchid,
    /// 5f00::/16 SRv6 segment identifiers (RFC 9602).
    SegmentRouting,
    /// An anycast service the registry lists as globally reachable
    /// (PCP, TURN, DNS-SD SRP, AS112, AMT, ORCHIDv2, DRIP).
    GlobalService,
}

/// Classification of one address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Info {
    /// The range.
    pub kind: Kind,
    /// Whether the range is globally reachable (the registries' column, with
    /// multicast, the deprecated ranges and transition ranges marked `false`).
    pub global: bool,
    /// The IPv4 address this IPv6 address carries, when it carries one
    /// (mapped, IPv4-compatible, NAT64, 6to4; for Teredo the client).
    pub embedded: Option<Ipv4Addr>,
}

impl Info {
    /// Whether a server-side fetcher may connect here: the range is globally
    /// reachable and so is any IPv4 it embeds.
    pub fn is_public(&self) -> bool {
        self.global && self.embedded.is_none_or(|v4| classify_v4(v4).global)
    }
}

const fn v4(a: u8, b: u8, c: u8, d: u8) -> u32 {
    u32::from_be_bytes([a, b, c, d])
}

// (prefix, length, kind, globally reachable)
const V4: &[(u32, u8, Kind, bool)] = &[
    (v4(0, 0, 0, 0), 8, Kind::ThisNetwork, false),
    (v4(0, 0, 0, 0), 32, Kind::Unspecified, false),
    (v4(10, 0, 0, 0), 8, Kind::Private, false),
    (v4(100, 64, 0, 0), 10, Kind::SharedAddressSpace, false),
    (v4(127, 0, 0, 0), 8, Kind::Loopback, false),
    (v4(169, 254, 0, 0), 16, Kind::LinkLocal, false),
    (v4(172, 16, 0, 0), 12, Kind::Private, false),
    (v4(192, 0, 0, 0), 24, Kind::ProtocolAssignment, false),
    (v4(192, 0, 0, 9), 32, Kind::GlobalService, true),
    (v4(192, 0, 0, 10), 32, Kind::GlobalService, true),
    (v4(192, 0, 2, 0), 24, Kind::Documentation, false),
    (v4(192, 31, 196, 0), 24, Kind::GlobalService, true),
    (v4(192, 52, 193, 0), 24, Kind::GlobalService, true),
    (v4(192, 88, 99, 0), 24, Kind::Deprecated6to4Relay, false),
    (v4(192, 168, 0, 0), 16, Kind::Private, false),
    (v4(192, 175, 48, 0), 24, Kind::GlobalService, true),
    (v4(198, 18, 0, 0), 15, Kind::Benchmarking, false),
    (v4(198, 51, 100, 0), 24, Kind::Documentation, false),
    (v4(203, 0, 113, 0), 24, Kind::Documentation, false),
    (v4(224, 0, 0, 0), 4, Kind::Multicast, false),
    (v4(240, 0, 0, 0), 4, Kind::Reserved, false),
    (v4(255, 255, 255, 255), 32, Kind::Broadcast, false),
];

const fn v6(g: [u16; 8]) -> u128 {
    let mut x = 0u128;
    let mut i = 0;
    while i < 8 {
        x = (x << 16) | g[i] as u128;
        i += 1;
    }
    x
}

const V6: &[(u128, u8, Kind, bool)] = &[
    (v6([0, 0, 0, 0, 0, 0, 0, 0]), 96, Kind::Ipv4Compatible, false),
    (v6([0, 0, 0, 0, 0, 0, 0, 0]), 128, Kind::Unspecified, false),
    (v6([0, 0, 0, 0, 0, 0, 0, 1]), 128, Kind::Loopback, false),
    (v6([0, 0, 0, 0, 0, 0xffff, 0, 0]), 96, Kind::Ipv4Mapped, false),
    (v6([0x64, 0xff9b, 0, 0, 0, 0, 0, 0]), 96, Kind::Nat64, true),
    (v6([0x64, 0xff9b, 1, 0, 0, 0, 0, 0]), 48, Kind::Nat64Local, false),
    (v6([0x100, 0, 0, 0, 0, 0, 0, 0]), 64, Kind::Discard, false),
    (v6([0x100, 0, 0, 1, 0, 0, 0, 0]), 64, Kind::DummyPrefix, false),
    (v6([0x2001, 0, 0, 0, 0, 0, 0, 0]), 23, Kind::ProtocolAssignment, false),
    (v6([0x2001, 0, 0, 0, 0, 0, 0, 0]), 32, Kind::Teredo, false),
    (v6([0x2001, 1, 0, 0, 0, 0, 0, 1]), 128, Kind::GlobalService, true),
    (v6([0x2001, 1, 0, 0, 0, 0, 0, 2]), 128, Kind::GlobalService, true),
    (v6([0x2001, 1, 0, 0, 0, 0, 0, 3]), 128, Kind::GlobalService, true),
    (v6([0x2001, 2, 0, 0, 0, 0, 0, 0]), 48, Kind::Benchmarking, false),
    (v6([0x2001, 3, 0, 0, 0, 0, 0, 0]), 32, Kind::GlobalService, true),
    (v6([0x2001, 4, 0x112, 0, 0, 0, 0, 0]), 48, Kind::GlobalService, true),
    (v6([0x2001, 0x10, 0, 0, 0, 0, 0, 0]), 28, Kind::DeprecatedOrchid, false),
    (v6([0x2001, 0x20, 0, 0, 0, 0, 0, 0]), 28, Kind::GlobalService, true),
    (v6([0x2001, 0x30, 0, 0, 0, 0, 0, 0]), 28, Kind::GlobalService, true),
    (v6([0x2001, 0xdb8, 0, 0, 0, 0, 0, 0]), 32, Kind::Documentation, false),
    (v6([0x2002, 0, 0, 0, 0, 0, 0, 0]), 16, Kind::SixToFour, false),
    (v6([0x2620, 0x4f, 0x8000, 0, 0, 0, 0, 0]), 48, Kind::GlobalService, true),
    (v6([0x3fff, 0, 0, 0, 0, 0, 0, 0]), 20, Kind::Documentation, false),
    (v6([0x5f00, 0, 0, 0, 0, 0, 0, 0]), 16, Kind::SegmentRouting, false),
    (v6([0xfc00, 0, 0, 0, 0, 0, 0, 0]), 7, Kind::UniqueLocal, false),
    (v6([0xfe80, 0, 0, 0, 0, 0, 0, 0]), 10, Kind::LinkLocal, false),
    (v6([0xfec0, 0, 0, 0, 0, 0, 0, 0]), 10, Kind::SiteLocal, false),
    (v6([0xff00, 0, 0, 0, 0, 0, 0, 0]), 8, Kind::Multicast, false),
];

fn best<T: Copy + PartialEq + core::ops::BitAnd<Output = T> + core::ops::Shl<u32, Output = T>>(
    x: T,
    table: &[(T, u8, Kind, bool)],
    ones: T,
    zero: T,
    bits: u32,
) -> (Kind, bool) {
    let mut found = (Kind::Global, true);
    let mut best_len: i32 = -1;
    for &(p, len, kind, global) in table {
        let mask = if len == 0 { zero } else { ones << (bits - len as u32) };
        if x & mask == p && len as i32 > best_len {
            best_len = len as i32;
            found = (kind, global);
        }
    }
    found
}

/// Classify an IPv4 address.
pub fn classify_v4(a: Ipv4Addr) -> Info {
    let (kind, global) = best(u32::from(a), V4, u32::MAX, 0, 32);
    Info { kind, global, embedded: None }
}

/// Classify an IPv6 address, including the IPv4 address it embeds.
pub fn classify_v6(a: Ipv6Addr) -> Info {
    let x = u128::from(a);
    let (kind, global) = best(x, V6, u128::MAX, 0, 128);
    let low32 = Ipv4Addr::from(x as u32);
    let embedded = match kind {
        Kind::Ipv4Mapped | Kind::Ipv4Compatible | Kind::Nat64 => Some(low32),
        Kind::SixToFour => Some(Ipv4Addr::from((x >> 80) as u32)),
        Kind::Teredo => Some(Ipv4Addr::from(!(x as u32))),
        _ => None,
    };
    Info { kind, global, embedded }
}

/// Classify an address.
pub fn classify(ip: IpAddr) -> Info {
    match ip {
        IpAddr::V4(a) => classify_v4(a),
        IpAddr::V6(a) => classify_v6(a),
    }
}

/// The address a dual-stack `connect()` really reaches: the embedded IPv4 of
/// an IPv4-mapped address, else the address itself.
pub fn effective(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => ip,
        },
        v4 => v4,
    }
}

/// Teredo server IPv4 (bits 32..64) of a 2001::/32 address.
pub fn teredo_server(a: Ipv6Addr) -> Option<Ipv4Addr> {
    let x = u128::from(a);
    if classify_v6(a).kind == Kind::Teredo { Some(Ipv4Addr::from((x >> 64) as u32)) } else { None }
}
