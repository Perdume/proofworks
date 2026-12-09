#!/usr/bin/env python3
"""Reference values for secretscan's checks, written to stdout as TSV.

    python3 -I research/secretscan/oracle.py > crates/secretscan/tests/data/oracle.tsv

`make verify-full` (crates/secretscan/Makefile, oracle-drift) re-runs this and
requires byte-identical output. Each section comes from an implementation that
is not secretscan's:

  crc62   CPython zlib.crc32 + base62, and a brute-force search over every
          one-character substitution (36 x 61 strings) for the repair set
  crc24   RFC 4880 section 6.1 reference routine, transcribed
  bech32  every string in the BIP-173 / BIP-350 test-vector lists, its
          checksum classified (after lowercasing) with the BIP reference
          polymod; age keys encoded with the BIP reference encoder
  big     CPython int (mul, divmod, pow, sub)
  b64     CPython base64 (standard and URL-safe alphabets, with and without =)
  mac     pymacaroons 0.13.0 (the library PyPI's token issuer uses), v2 binary

Nothing here is a usable credential. Token-shaped values are written without
their provider prefix (ghp_, npm_, pypi-, AGE-SECRET-KEY-1) so the file holds
no string a secret scanner would match; the tests put the prefix back.
"""

import base64
import random
import sys
import zlib

B62 = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"


def base62_6(n):
    s = ""
    while n:
        n, r = divmod(n, 62)
        s = B62[r] + s
    return s.rjust(6, "0")


def crc62_ok(s):
    return base62_6(zlib.crc32(s[:30].encode())) == s[30:]


def repairs(s):
    out = []
    for i in range(36):
        for c in B62:
            if c != s[i] and crc62_ok(s[:i] + c + s[i + 1:]):
                out.append(f"{i}:{c}")
    return out


def crc62(rng, w):
    def body():
        return "".join(rng.choice(B62) for _ in range(30))

    rows = []
    for _ in range(200):  # valid
        b = body()
        rows.append(b + base62_6(zlib.crc32(b.encode())))
    for _ in range(300):  # one substitution anywhere
        b = body()
        s = b + base62_6(zlib.crc32(b.encode()))
        i = rng.randrange(36)
        c = rng.choice([x for x in B62 if x != s[i]])
        rows.append(s[:i] + c + s[i + 1:])
    for _ in range(150):  # two substitutions
        b = body()
        s = list(b + base62_6(zlib.crc32(b.encode())))
        for i in rng.sample(range(36), 2):
            s[i] = rng.choice([x for x in B62 if x != s[i]])
        rows.append("".join(s))
    for _ in range(150):  # random
        rows.append("".join(rng.choice(B62) for _ in range(36)))
    for s in rows:
        if crc62_ok(s):
            w(f"crc62\t{s}\tok\t")
        else:
            r = repairs(s)
            w(f"crc62\t{s}\t{'edit' if r else 'bad'}\t{','.join(r)}")


def crc24_ref(data):
    # RFC 4880 6.1: CRC24_INIT 0xB704CE, CRC24_POLY 0x1864CFB
    crc = 0xB704CE
    for octet in data:
        crc ^= octet << 16
        for _ in range(8):
            crc <<= 1
            if crc & 0x1000000:
                crc ^= 0x1864CFB
    return crc & 0xFFFFFF


def crc24(rng, w):
    w(f"crc24\t\t{crc24_ref(b''):06x}")
    for n in list(range(1, 40)) + [rng.randrange(40, 600) for _ in range(60)]:
        d = bytes(rng.randrange(256) for _ in range(n))
        w(f"crc24\t{d.hex()}\t{crc24_ref(d):06x}")


# BIP-173 reference (sipa/bech32, python/segwit_addr.py), BIP-350 constant
CHARSET = "qpzry9x8gf2tvdw0s3jn54khce6mua7l"
BECH32M = 0x2BC830A3


def polymod(values):
    gen = [0x3B6A57B2, 0x26508E6D, 0x1EA119FA, 0x3D4233DD, 0x2A1462B3]
    chk = 1
    for v in values:
        b = chk >> 25
        chk = (chk & 0x1FFFFFF) << 5 ^ v
        for i in range(5):
            chk ^= gen[i] if ((b >> i) & 1) else 0
    return chk


def hrp_expand(hrp):
    return [ord(x) >> 5 for x in hrp] + [0] + [ord(x) & 31 for x in hrp]


def create_checksum(hrp, data):
    values = hrp_expand(hrp) + data
    pm = polymod(values + [0, 0, 0, 0, 0, 0]) ^ 1
    return [(pm >> 5 * (5 - i)) & 31 for i in range(6)]


def convertbits(data, frombits, tobits):
    acc = bits = 0
    ret = []
    maxv = (1 << tobits) - 1
    for value in data:
        acc = (acc << frombits) | value
        bits += frombits
        while bits >= tobits:
            bits -= tobits
            ret.append((acc >> bits) & maxv)
    if bits:
        ret.append((acc << (tobits - bits)) & maxv)
    return ret


BIP173 = [  # every <tt> string in bip-173.mediawiki's test vectors (bitcoin/bips)
    "A12UEL5L",
    "a12uel5l",
    "an83characterlonghumanreadablepartthatcontainsthenumber1andtheexcludedcharactersbio1tt5tgs",
    "abcdef1qpzry9x8gf2tvdw0s3jn54khce6mua7lmqqqxw",
    "11qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqc8247j",
    "split1checkupstagehandshakeupstreamerranterredcaperred2y9e3w",
    "?1ezyfcl",
    "an84characterslonghumanreadablepartthatcontainsthenumber1andtheexcludedcharactersbio1569pvx",
    "pzry9x0s0muk",
    "1pzry9x0s0muk",
    "x1b4n0q5v",
    "li1dgmt3",
    "A1G7SGD8",
    "10a06t8",
    "1qzzfhee",
    "BC1QW508D6QEJXTDG4Y5R3ZARVARY0C5XW7KV8F3T4",
    "tb1qrp33g0q5c5txsp9arysrx4k6zdkfs4nce4xj0gdcccefvpysxf3q0sl5k7",
    "bc1pw508d6qejxtdg4y5r3zarvary0c5xw7kw508d6qejxtdg4y5r3zarvary0c5xw7k7grplx",
    "BC1SW50QA3JX3S",
    "bc1zw508d6qejxtdg4y5r3zarvaryvg6kdaj",
    "tb1qqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesrxh6hy",
    "tc1qw508d6qejxtdg4y5r3zarvary0c5xw7kg3g4ty",
    "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t5",
    "BC13W508D6QEJXTDG4Y5R3ZARVARY0C5XW7KN40WF2",
    "bc1rw5uspcuh",
    "bc10w508d6qejxtdg4y5r3zarvary0c5xw7kw508d6qejxtdg4y5r3zarvary0c5xw7kw5rljs90",
    "BC1QR508D6QEJXTDG4Y5R3ZARVARYV98GJ9P",
    "tb1qrp33g0q5c5txsp9arysrx4k6zdkfs4nce4xj0gdcccefvpysxf3q0sL5k7",
    "bc1zw508d6qejxtdg4y5r3zarvaryvqyzf3du",
    "tb1qrp33g0q5c5txsp9arysrx4k6zdkfs4nce4xj0gdcccefvpysxf3pjxtptv",
    "bc1gmk9yu",
]
BIP350 = [  # every <tt> string in bip-350.mediawiki's test vectors (bitcoin/bips)
    "A1LQFN3A",
    "a1lqfn3a",
    "an83characterlonghumanreadablepartthatcontainsthetheexcludedcharactersbioandnumber11sg7hg6",
    "abcdef1l7aum6echk45nj3s0wdvt2fg8x9yrzpqzd3ryx",
    "11llllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllludsr8",
    "split1checkupstagehandshakeupstreamerranterredcaperredlc445v",
    "?1v759aa",
    "an84characterslonghumanreadablepartthatcontainsthetheexcludedcharactersbioandnumber11d6pts4",
    "qyrz8wqd2c9m",
    "1qyrz8wqd2c9m",
    "y1b0jsk6g",
    "lt1igcx5c0",
    "in1muywd",
    "mm1crxm3i",
    "au1s5cgom",
    "M1VUXWEZ",
    "16plkw9",
    "1p2gdwpf",
    "BC1QW508D6QEJXTDG4Y5R3ZARVARY0C5XW7KV8F3T4",
    "tb1qrp33g0q5c5txsp9arysrx4k6zdkfs4nce4xj0gdcccefvpysxf3q0sl5k7",
    "bc1pw508d6qejxtdg4y5r3zarvary0c5xw7kw508d6qejxtdg4y5r3zarvary0c5xw7kt5nd6y",
    "BC1SW50QGDZ25J",
    "bc1zw508d6qejxtdg4y5r3zarvaryvaxxpcs",
    "tb1qqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesrxh6hy",
    "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c",
    "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqzk5jj0",
    "tc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vq5zuyut",
    "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqh2y7hd",
    "tb1z0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqglt7rf",
    "BC1S0XLXVLHEMJA6C4DQV22UAPCTQUPFHLXM9H8Z3K2E72Q4K9HCZ7VQ54WELL",
    "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kemeawh",
    "tb1q0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vq24jc47",
    "bc1p38j9r5y49hruaue7wxjce0updqjuyyx0kh56v8s25huc6995vvpql3jow4",
    "BC130XLXVLHEMJA6C4DQV22UAPCTQUPFHLXM9H8Z3K2E72Q4K9HCZ7VQ7ZWS8R",
    "bc1pw5dgrnzv",
    "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7v8n0nx0muaewav253zgeav",
    "BC1QR508D6QEJXTDG4Y5R3ZARVARYV98GJ9P",
    "tb1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vq47Zagq",
    "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7v07qwwzcrf",
    "tb1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vpggkg4j",
    "bc1gmk9yu",
]


def bech32_class(s):
    s = s.lower()
    pos = s.rfind("1")
    if pos < 0:
        return "nosep", "", s
    hrp, data = s[:pos], s[pos + 1:]
    if any(c not in CHARSET for c in data):
        return "nochar", hrp, data
    pm = polymod(hrp_expand(hrp) + [CHARSET.find(c) for c in data])
    return {1: "bech32", BECH32M: "bech32m"}.get(pm, "bad"), hrp, data


def bech32(rng, w):
    for s in BIP173 + BIP350:
        cls, hrp, data = bech32_class(s)
        if cls != "nosep":
            w(f"bech32\t{hrp}\t{data}\t{cls}")
    # age X25519 identities: hrp "age-secret-key-", 32 bytes, Bech32, upper case
    for _ in range(60):
        key = bytes(rng.randrange(256) for _ in range(32))
        d = convertbits(key, 8, 5)
        part = "".join(CHARSET[x] for x in d + create_checksum("age-secret-key-", d)).upper()
        w(f"age\t{part}\t{key.hex()}")


def big(rng, w):
    def num(bits):
        return rng.getrandbits(bits) | (1 << (bits - 1))

    sizes = [1, 31, 32, 33, 63, 64, 65, 96, 128, 255, 256, 512, 1024]
    for _ in range(50):
        a, b = num(rng.choice(sizes)), num(rng.choice(sizes))
        w(f"mul\t{a:x}\t{b:x}\t{a * b:x}")
    for _ in range(80):
        b = num(rng.choice(sizes))
        a = num(rng.choice(sizes + [2048]))
        if rng.random() < 0.3:  # Knuth D's rare add-back step lives here
            a = b * num(rng.choice(sizes)) + rng.randrange(b)
        q, r = divmod(a, b)
        w(f"divrem\t{a:x}\t{b:x}\t{q:x}\t{r:x}")
    for _ in range(40):
        m = num(rng.choice([2, 31, 64, 65, 128, 255, 256, 512]))
        a, e = rng.getrandbits(m.bit_length() + 8), num(rng.choice([1, 17, 64, 256, 512]))
        w(f"modpow\t{a:x}\t{e:x}\t{m:x}\t{pow(a, e, m):x}")
    for _ in range(20):
        a, b = num(rng.choice(sizes)), num(rng.choice(sizes))
        a, b = max(a, b), min(a, b)
        w(f"sub\t{a:x}\t{b:x}\t{a - b:x}")


def b64(rng, w):
    for n in list(range(0, 12)) + [rng.randrange(12, 120) for _ in range(40)]:
        d = bytes(rng.randrange(256) for _ in range(n))
        for enc in (base64.b64encode(d), base64.urlsafe_b64encode(d)):
            e = enc.decode()
            w(f"b64\t{e}\t{d.hex()}")
            if e.endswith("="):
                w(f"b64\t{e.rstrip('=')}\t{d.hex()}")


def mac(rng, w):
    try:
        import pymacaroons
    except ImportError:
        print("oracle: pymacaroons 0.13.0 is required for the mac section", file=sys.stderr)
        sys.exit(2)
    if getattr(pymacaroons, "__version__", "") != "0.13.0":
        print(f"oracle: want pymacaroons 0.13.0, have {getattr(pymacaroons, '__version__', '?')}", file=sys.stderr)
        sys.exit(2)
    for i in range(40):
        loc = rng.choice(["pypi.org", "test.pypi.org", "example.org"])
        ident = '{"version": 1, "uuid": "%08x-%04x"}' % (rng.getrandbits(32), rng.getrandbits(16))
        key = bytes(rng.randrange(256) for _ in range(32))
        m = pymacaroons.Macaroon(location=loc, identifier=ident, key=key, version=pymacaroons.MACAROON_V2)
        n = rng.randrange(0, 4)
        for k in range(n):
            m.add_first_party_caveat('{"version": 1, "permissions": {"projects": ["p%d"]}}' % (i * 4 + k))
        w(f"mac\t{m.serialize()}\t{loc}\t{n}")


def main():
    out = []
    w = out.append
    w("# secretscan oracle: generated by research/secretscan/oracle.py; do not edit")
    rng = random.Random(20261209)
    crc62(rng, w)
    crc24(rng, w)
    bech32(rng, w)
    big(rng, w)
    b64(rng, w)
    mac(rng, w)
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
