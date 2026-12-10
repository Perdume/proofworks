# ipresolve log (2026-12-09)

Implementation of candidates/CANDIDATES-9.md ① on top of the round-9 probe
(`research/round9/ip/`).

## 1. Sources and oracles

- glibc 2.39 sources (sourceware tag `glibc-2.39`): `inet_aton_end` and its three
  wrappers (`inet_aton` and `inet_addr` ignore everything after a space,
  `__inet_aton_exact` does not), `inet_pton4`/`inet_pton6`,
  `text_to_binary_address` and `try_simple_gethostbyname` in
  `nss/getaddrinfo.c`, `__nss_hostname_digits_dots`, `__inet6_scopeid_pton`.
- musl: the source tarball and mirrors were unreachable from the sandbox, so the
  musl model was written from memory of musl 1.2 and validated black-box.
- `oracle.rs` calls the real functions through FFI. Built for
  `x86_64-unknown-linux-gnu` it uses the host glibc 2.39 (Ubuntu 2.39-0ubuntu8.12);
  built for `x86_64-unknown-linux-musl` and `i686-unknown-linux-musl` it links the
  musl `libc.a` that ships with those Rust targets. The i686 binary runs here, so
  32-bit musl is measured, not inferred.
- glibc's private `__inet_aton_exact` and `__nss_hostname_digits_dots` are
  exported (GLIBC_PRIVATE / GLIBC_2.2.5) and called directly, so the
  digits-and-dots decision is observed without any DNS traffic.

## 2. First differential run

Model vs real library, 10 columns per string, quick-gate sizes: 5,229,042
exhaustive IPv4-alphabet strings, 960,799 exhaustive IPv6-alphabet strings,
400,000 structured random strings, for glibc and musl. 0 mismatches on the
first run for both, including the musl model written from memory.

Because a first-run zero is suspicious, the harness was mutation-tested
(8 mutants, one at a time):

| mutant | result |
|---|---|
| glibc: dotted part limit `> 0xff` to `> 0x100` | 806 mismatches |
| glibc: drop inet_pton4 leading-zero rule | 236 |
| glibc: node-local multicast may not name an interface | 3 |
| strtoul: `0x` without a following hex digit selects hex | 888 (glibc) + 116 (musl) |
| musl: drop inet_pton4 leading-zero rule | 51 |
| musl: name limit `>= 255` to `> 255` | survived, so 250-260 byte inputs were added to the generator, then 60 |
| glibc: IFNAMSIZ `<` to `<=` | survives: needs a 16-byte interface name on the host |
| musl: drop the 64-byte `%` split limit | survives: a valid IPv6 literal is at most 45 bytes |

## 3. Findings

1. Validators vs `getaddrinfo` (`LANGUAGES.txt`): over the 339-string corpus,
   glibc dials a non-public address for 141 strings; Python `ipaddress`, Go
   `netip`, Node `net.isIP` call 78 of them "not an IP", Go `net.ParseIP` and
   Rust `str::parse` 97. Rust's own `ToSocketAddrs` dials all seven legacy
   strings that Rust's parser rejects.
2. glibc `inet_aton`/`inet_addr` stop at the first C-locale space and ignore the
   rest (`127.0.0.1 evil.com` is 127.0.0.1); musl does not.
3. glibc `getaddrinfo(AF_INET)` turns `::ffff:a.b.c.d` into plain IPv4; musl
   returns `EAI_NODATA`. glibc's wrong-family error is `EAI_ADDRFAMILY`.
4. musl refuses names of 255+ bytes before parsing, so long zero-padded numerics
   (`"0"*251 + "0177.0.0.1"`) dial 127.0.0.1 on glibc only.
5. 32-bit musl: `strtoul` saturates to `0xffffffff` and musl never checks
   `errno`, so `4294967296`, `99999999999`, `0x100000000` and any longer number
   read as 255.255.255.255. Confirmed on the real i686 musl, then modeled
   (`musl::Word::Ilp32`).
6. Scope ids: glibc lets node-local multicast (`ff01::1%lo`) name an interface,
   musl does not. glibc refuses 16+ byte interface names; musl cuts them to 15.
7. Found by the full run's random strings (missed by the quick gate): the Linux
   `SIOCGIFINDEX` handler cuts an alias suffix at `:`, so `fe80::%ifb0:` is
   interface ifb0 on both libraries. Combined with 6, `fe80::1%lo:aaaaaaaaaaaaa`
   fails on glibc and is `lo` on musl. Both models now apply the kernel step.
8. glibc quirk reproduced: with `AF_INET`, `::ffff:254.128.0.1%lo` resolves,
   because the scope check runs after the bytes were rewritten to `fe80:...`.

## 4. Gates

Quick (`make verify.ipresolve`): 30 tests, about 22 s warm and 40 s cold on
4 vCPU. Full (`make verify-full.ipresolve`): see section 5.

## 5. Full run

`make verify-full.ipresolve`, 20 min on 4 vCPU, PASS:

| step | result |
|---|---|
| live exhaustive IPv4 alphabet, length <= 7 | 67,977,559 strings x 3 libraries, 0 mismatches |
| live exhaustive IPv6 alphabet, length <= 8 | 6,725,600 strings x 3 libraries, 0 mismatches |
| live structured random | 4,000,000 strings x 3 libraries, 0 mismatches |
| model dword | 17,180,459,008 strings (all 2^32 values x decimal/octal/hex/dotted, 3 models) read back exactly |
| short forms | 117,899,264 `a.b` / `a.b.0xC` strings |
| corpus re-recorded | 339 rows x 3 libraries byte-identical |
| real `inet_aton` dword | glibc, musl and 32-bit musl: 12,884,901,888 calls each, 0 mismatches against arithmetic |

The first full run (before finding 7) failed on exactly one random string,
`fe80::%ifb0:`, for glibc and musl; everything else passed.
