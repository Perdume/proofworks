# ipresolve

Read IP and host strings exactly the way the C library under `connect()`
reads them, so an SSRF filter judges the address that will really be dialed.

Language validators reject the legacy IPv4 forms that the C resolver accepts.
`0177.0.0.1`, `0x7f.1`, `2130706433` and `127.1` are "not an IP address" to
Python's `ipaddress`, Go's `net.ParseIP`, Node's `net.isIP` and Rust's
`str::parse::<IpAddr>`, while `getaddrinfo`, and therefore
`TcpStream::connect`, `requests`, `curl` and every other client built on it,
dials 127.0.0.1 for all four. A filter that reasons "not an IP, so a
hostname, so allowed" lets them through (the CVE-2021-29921 family).

```rust
use ipresolve::{check, Policy, Reason, Verdict};

assert!("0177.0.0.1".parse::<std::net::IpAddr>().is_err());   // Rust's parser: not an IP
match check(b"0177.0.0.1", &Policy::default()) {               // what connect() dials
    Verdict::Block(Reason::NotPublic { dials, .. }) => assert_eq!(dials.to_string(), "127.0.0.1"),
    v => panic!("{v:?}"),
}
```

- **Exact libc models.** `glibc` (2.39) and `musl` (1.2, 64-bit and 32-bit)
  modules transliterate `inet_aton`, `inet_addr`, `__inet_aton_exact`,
  `inet_pton`, the numeric part of `getaddrinfo` (all hint families,
  `AI_NUMERICHOST`, `AI_V4MAPPED`, `AI_CANONNAME`, IPv6 scope ids) and glibc's
  `gethostbyname` digits-and-dots shortcut. They are checked against the real
  libraries on millions of strings (see Verification).
- **Address classes.** The IANA IPv4 and IPv6 Special-Purpose Address
  Registries, multicast, deprecated ranges, and the IPv4 inside IPv4-mapped,
  NAT64, 6to4, Teredo and IPv4-compatible addresses.
- **One-call verdict.** `check(host, &policy)` says Allow (a public literal:
  connect to exactly this), Resolve (an ordinary name: resolve and check each
  address) or Block with a reason.
- **Resolve-then-connect** (`std` feature): `net::resolve` and `net::connect`
  return or use only vetted socket addresses, so the check and the connection
  see the same IPs (no DNS rebinding window).
- **CLI**: `ipresolve HOST...` shows every library's reading and the verdict.

`no_std`, `#![forbid(unsafe_code)]`, zero dependencies, builds for
`wasm32-unknown-unknown`.

## The gap, measured

Over the 339-string corpus in `tests/corpus/`, glibc's
`getaddrinfo(AF_UNSPEC)` dials a non-public address (loopback, private,
link-local, this-host, ...) for 141 strings. How many of those each validator
calls "not an IP address" (`research/ipresolve/LANGUAGES.txt`, from
`research/ipresolve/languages/run.sh`):

| validator | "not an IP" while glibc dials a non-public address |
|---|---|
| Python 3.13 `ipaddress.ip_address` | 78 / 141 |
| Go 1.24 `net.ParseIP` | 97 / 141 |
| Go 1.24 `netip.ParseAddr` | 78 / 141 |
| Node 22 `net.isIP` | 78 / 141 |
| Rust 1.97 `str::parse::<IpAddr>` | 97 / 141 |
| WHATWG URL host parser (Node `new URL`) | 19 / 141 (scoped IPv6 only) |
| **ipresolve `check`** | **0 / 141** (all blocked; the test also covers the musl and 32-bit musl readings) |

78 of them are rejected by all five non-URL validators, among them
`0177.0.0.1`, `0x7f000001`, `2130706433`, `127.1`, `0300.0250.0.1`
(192.168.0.1) and `0` (0.0.0.0, which reaches this host). Among the strings
these validators do accept, Python 3.13 calls 7 of them, such as `224.0.0.1`
and `ff02::1%lo`, `is_global`, and Go's `IsLoopback() || IsPrivate()` misses 26, such as
`0.0.0.0`, `::`, `::ffff:0:0` and the 6to4 address `2002:7f00:1::`.

The test suite reproduces the gap inside Rust itself:
`str::parse::<IpAddr>` rejects `0177.0.0.1`, `0x7f.1`, `2130706433`, `127.1`,
`017700000001`, `0xa9fea9fe` and `010.010.010.010`, and
`("0177.0.0.1", 80).to_socket_addrs()` yields 127.0.0.1:80. The model gives
the same address for all seven.

## glibc, musl and 32-bit musl differ

| string | glibc 2.39 | musl 1.2 (64-bit) | musl 1.2 (32-bit) |
|---|---|---|---|
| `inet_aton("127.0.0.1 evil.com")` | 127.0.0.1 (stops at the space) | invalid | invalid |
| `getaddrinfo("::ffff:127.0.0.1", AF_INET)` | 127.0.0.1 | `EAI_NODATA` | `EAI_NODATA` |
| `getaddrinfo("0"*251 + "0177.0.0.1")` (260 bytes) | 127.0.0.1 | `EAI_NONAME` (names of 255+ bytes) | `EAI_NONAME` |
| `getaddrinfo("ff01::1%lo")` (node-local multicast) | ff01::1, scope lo | `EAI_NONAME` | `EAI_NONAME` |
| `inet_aton("4294967296")`, `"99999999999"`, `"0x100000000"` | invalid | invalid | **255.255.255.255** (`strtoul` saturates, `errno` unchecked) |
| `getaddrinfo("fe80::1%lo:aaaaaaaaaaaaa")` (16+ byte scope) | `EAI_NONAME` (`if_nametoindex` refuses 16+ bytes) | fe80::1, scope lo (cut to 15 bytes, then the kernel drops the `:alias`) | same as musl |
| wrong family, e.g. `"::1"` with `AF_INET` | `EAI_ADDRFAMILY` (-9) | `EAI_NODATA` (-5) | `EAI_NODATA` |
| `getaddrinfo("1.2.3.4.5", AF_INET)` | `EAI_NONAME`, no lookup (digits-and-dots) | DNS lookup | DNS lookup |

Two glibc quirks the models reproduce: with `AF_INET`,
`::ffff:254.128.0.1%lo` resolves (the scope check runs on bytes already
rewritten to `fe80:...`, which look link-local), while with `AF_UNSPEC` the
same string fails; and `gethostbyname("0x7f.1")` goes to DNS while
`getaddrinfo("0x7f.1")` dials 127.0.0.1.

By default `check` models all three libraries and blocks any string they read
differently (`Reason::LibcsDisagree`). `Policy::only(Libc::Glibc)` follows one.

## Using it

```rust
use ipresolve::{check, check_ip, Cidr, Policy, Verdict};

let policy = Policy::default();
match check(host.as_bytes(), &policy) {
    Verdict::Allow(ip) => { /* a public literal: connect to `ip` itself */ }
    Verdict::Resolve => { /* a name: resolve, then check_ip(addr, &policy) on every address */ }
    Verdict::Block(reason) => { /* refuse; `reason` says why */ }
}

// Or let the crate resolve and hand back only vetted addresses (std feature):
let addrs = ipresolve::net::resolve("example.com", 443, &policy)?;   // Vec<SocketAddr>
let stream = ipresolve::net::connect("example.com", 443, &policy, None)?;

// Allow specific internal ranges:
let nets = [Cidr::new("10.1.2.0".parse().unwrap(), 24)];
let internal = Policy::default().with_allow(&nets);
```

For a URL host as `url::Url::host_str` returns it (IPv6 in brackets), use
`check_url_host`. The libc models are public too:
`ipresolve::glibc::getaddrinfo(b"0x7f.1", Hints::family(Family::Inet), &NoInterfaces)`.

What the default policy blocks:

| reason | examples |
|---|---|
| `NotPublic` (address in a special-purpose range, judged by the address `connect()` reaches) | `0177.0.0.1`, `::ffff:7f00:1`, `0xa9fea9fe` (169.254.169.254), `64:ff9b::7f00:1` (NAT64 carrying loopback), `fd00:ec2::254`, `100.100.100.200`, `0` |
| `LegacyForm` (public address in a form only `inet_aton` reads; other components may disagree) | `010.010.010.010` (8.8.8.8); allow with `allow_legacy_forms` |
| `InetAtonPrefix` (`inet_aton`/`inet_addr` read an address and ignore the rest) | `127.0.0.1 evil.com`, `127.0.0.1\tx` |
| `NumericName` (ends in a number but is not a literal: URL parsers and resolvers disagree) | `127.0.0.1.`, `1.2.3.4.5`, `256.1.1.1` |
| `LocalName`, `SingleLabel` | `localhost`, `a.localhost`; `metadata` (GCP metadata via search domains) |
| `LibcsDisagree`, `Nul`, `NonAscii`, `InvalidHostname`, `Empty`, `Unresolvable` | `ff01::1%lo`, `127.0.0.1\0x`, `bücher.example`, `[::1]` passed to `check` |

## CLI

```text
$ ipresolve 0177.0.0.1 ::ffff:7f00:1 example.com
0177.0.0.1
  glibc inet_aton/inet_addr   127.0.0.1
  glibc getaddrinfo           127.0.0.1
  musl  getaddrinfo           127.0.0.1
  inet_pton / strict parsers  invalid
  verdict                     BLOCK not public: 127.0.0.1 is Loopback
::ffff:7f00:1
  ...
  verdict                     BLOCK not public: ::ffff:127.0.0.1 dials 127.0.0.1, Loopback
example.com
  ...
  verdict                     RESOLVE (a name: check every address it resolves to)
```

`--json` prints one object per host, `--resolve` also resolves names and
checks every address, `--escapes` reads `\x20`-style escapes, `-` reads hosts
from stdin. Exit status 0 when every host is allowed, 1 when any is blocked.

## Verification

`make verify.ipresolve` (about 40 s on 4 vCPU from a cold build) builds
`research/ipresolve/oracle.rs` three times, against this host's glibc and
against the musl `libc.a` files that ship with Rust's `x86_64` and `i686`
musl targets. The oracle calls the real functions; the tests compare 10 API
columns per string: `inet_aton`, `__inet_aton_exact`, `inet_pton(AF_INET)`,
`inet_pton(AF_INET6)`, `getaddrinfo(AI_NUMERICHOST)` with `AF_UNSPEC`,
`AF_INET`, `AF_INET6` and `AF_INET6|AI_V4MAPPED`, and glibc's
`__nss_hostname_digits_dots` for `AF_INET` and `AF_INET6`.

| gate | quick (`verify`) | full (`verify-full`) |
|---|---|---|
| live, bounded exhaustive IPv4 alphabet `0179ax.: \tgX8` | all 5.2 M strings of length <= 6, for each of the 3 libraries | all 68 M of length <= 7 |
| live, bounded exhaustive IPv6 alphabet `:0f1.%g` | all 0.96 M of length <= 7 | all 6.7 M of length <= 8 |
| live, structured random (legacy forms, boundaries, `::`, embedded IPv4, scopes, 250-260 byte names, mutations) | 400 k per library | 4 M |
| recorded corpus (339 curated strings x 3 libraries, no oracle needed) | model = recorded labels; `check` blocks all 439 (library, string) pairs that dial a non-public address | labels re-recorded, byte-identical |
| dword: 32-bit values as decimal / octal / hex / dotted | every 4099th + edge ranges, 3 models | all 2^32 x 4 forms x 3 models; real glibc, musl and 32-bit musl `inet_aton` on all 2^32 x 3 forms |
| bypass payloads | 111 blocked; public literals allowed; names resolve | |
| classification | 66 registry entries; 2 M random addresses agree with `std::net` predicates | |

All gates pass with 0 mismatches. The harness was mutation-tested: flipping
the part limit, the octal leading-zero rule, the hex-prefix rule, the
node-local scope rule or musl's 255-byte limit each produces mismatches (from
3 to 888). Two mutants survive because this host cannot observe them (a
16-byte interface name, and musl's 64-byte `%` split, which a valid IPv6
literal never reaches). The full run's random strings found one behavior the
first model missed: the kernel drops an interface alias after `:`
(`fe80::%ifb0:` is interface `ifb0`); the models now apply that step before
asking the interface table.

## Limits

- Models glibc 2.39 and musl 1.2 in the C locale. Other C libraries (BSD,
  macOS, Windows, Bionic) are not modeled.
- Stops where the name services start: the content of `/etc/hosts`, DNS
  answers, nscd, `AI_ADDRCONFIG` and `AI_IDN` are outside the model. A
  `Verdict::Resolve` host must be resolved and every address checked;
  `net::resolve` does this.
- Interface names in scope ids (`fe80::1%eth0`) depend on the host; `check`
  assumes the interface exists, and blocks link-local addresses anyway.
- The URL layer (how `http://2130706433/` becomes a host string) is
  `crates/urlguard`'s job: Go's `net/url` and Python's `urlsplit` hand the
  backend the host `2130706433`, and `ipresolve::check` says what the socket
  layer then dials (127.0.0.1). The WHATWG parser normalizes legacy IPv4
  forms itself.
