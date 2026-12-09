#!/usr/bin/env python3
"""Join the language results with glibc/musl labels and print the summary table.

compare.py CORPUS_DIR PY.jsonl GO.jsonl NODE.jsonl RUST.jsonl
"""
import ipaddress
import json
import sys

corpus = sys.argv[1]
rows = {}
order = []
for lib in ("glibc", "musl"):
    for line in open(f"{corpus}/{lib}.tsv", encoding="utf-8"):
        c = line.rstrip("\n").split("\t")
        if c[0] not in rows:
            rows[c[0]] = {}
            order.append(c[0])
        rows[c[0]][lib] = c[1:]
for path in sys.argv[2:]:
    for line in open(path, encoding="utf-8"):
        r = json.loads(line)
        rows[r["hex"]].update(r)


def dial(cols):
    """Address getaddrinfo(AF_UNSPEC) dials, IPv4-mapped unwrapped, or None."""
    g = cols[4]
    if g.startswith("4:"):
        return ipaddress.ip_address(g[2:])
    if g.startswith("6:"):
        a = ipaddress.IPv6Address(bytes.fromhex(g[2:34]))
        return a.ipv4_mapped or a
    return None


def nonpublic(a):
    # Same rule as ipresolve's classifier for the common cases.
    return not a.is_global or a.is_multicast


dialed = [h for h in order if dial(rows[h]["glibc"]) is not None]
np = [h for h in dialed if nonpublic(dial(rows[h]["glibc"]))]
print(f"corpus: {len(order)} strings; glibc getaddrinfo(AF_UNSPEC) dials an address for {len(dialed)}, "
      f"{len(np)} of them non-public (loopback, private, link-local, ...)")
print()
print("| validator | says 'not an IP' while glibc dials a non-public address | accepts, but returns a different address than glibc dials |")
print("|---|---|---|")
for key, name in (("py", "Python 3.13 `ipaddress.ip_address`"), ("go", "Go 1.24 `net.ParseIP`"), ("netip", "Go 1.24 `netip.ParseAddr`"),
                  ("node_isip", "Node 22 `net.isIP`"), ("rust", "Rust 1.97 `str::parse::<IpAddr>`"), ("whatwg", "WHATWG URL host (Node `new URL`)")):
    miss = [h for h in np if rows[h].get(key) is None]
    wrong = 0
    for h in np:
        v = rows[h].get(key)
        if v is None:
            continue
        try:
            got = ipaddress.ip_address(v.strip("[]").split("%")[0])
        except ValueError:
            wrong += 1
            continue
        want = dial(rows[h]["glibc"])
        if (getattr(got, "ipv4_mapped", None) or got) != want:
            wrong += 1
    print(f"| {name} | {len(miss)} / {len(np)} | {wrong} |")
print()
examples = [h for h in np if all(rows[h].get(k) is None for k in ("py", "go", "netip", "node_isip", "rust"))]
print(f"{len(examples)} non-public strings are rejected by all five non-URL validators, e.g.:")
for h in examples[:12]:
    print(f"  {bytes.fromhex(h).decode('latin1')!r:28} glibc dials {dial(rows[h]['glibc'])}")
# Python is_private/is_global on what it does accept
mis = [h for h in np if rows[h].get("py") is not None and rows[h].get("py_global")]
print(f"\nPython accepts and calls is_global=True while the dialed address is non-public: {len(mis)}")
for h in mis[:8]:
    print(f"  {bytes.fromhex(h).decode('latin1')!r:28} dials {dial(rows[h]['glibc'])}")
go_lo = [h for h in np if rows[h].get("go") is not None and not rows[h].get("go_loopback") and not rows[h].get("go_private")]
print(f"Go accepts, IsLoopback()=false and IsPrivate()=false, while glibc dials a non-public address: {len(go_lo)}")
for h in go_lo[:8]:
    print(f"  {bytes.fromhex(h).decode('latin1')!r:28} dials {dial(rows[h]['glibc'])}")
