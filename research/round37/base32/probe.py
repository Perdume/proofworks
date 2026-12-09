#!/usr/bin/env python3
# Probe: is CPython base64.b32decode strict about non-canonical trailing bits?
# Run with: python3 -I probe.py
import base64, random, sys

def pytry(dec, s):
    try:
        return "OK:" + dec(s.encode()).hex()
    except Exception as e:
        return "ERR:" + type(e).__name__

def main():
    print("== RFC 4648 section 10 base32 test vectors ==")
    for raw, exp in [(b"", ""), (b"f", "MY======"), (b"fo", "MZXQ===="),
                     (b"foo", "MZXW6==="), (b"foob", "MZXW6YQ="),
                     (b"fooba", "MZXW6YTB"), (b"foobar", "MZXW6YTBOI======")]:
        got = base64.b32encode(raw).decode()
        print(f"  {raw!r:10} -> {got:18} {'OK' if got==exp else 'MISMATCH exp '+exp}")

    print("== non-canonical trailing-bit malleability (base32) ==")
    # 'f' canonical = 'MY======'. 'Y'(24)=11000, trailing 3 bits 000.
    # 'MZ======': Z(25)=11001 trailing 001 != 0 -> non-canonical for 1 byte.
    for s in ["MY======", "MZ======", "M=======", "MA======"]:
        print(f"  b32decode {s!r:12} -> {pytry(base64.b32decode, s)}")

    print("== how many random non-canonical tails does CPython accept? ==")
    rnd = random.Random(42)
    alpha = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
    accepted_noncanon = 0; total = 0
    for _ in range(200000):
        n = rnd.choice([2,4,5,7])           # chars before padding for 1,2,3,4 byte tails
        body = "".join(rnd.choice(alpha) for _ in range(n))
        pad = "=" * (8 - n)
        s = body + pad
        total += 1
        r = pytry(base64.b32decode, s)
        if r.startswith("OK:"):
            # re-encode and see if it round-trips (canonical <=> round-trips)
            re = base64.b32encode(bytes.fromhex(r[3:])).decode()
            if re != s:
                accepted_noncanon += 1
    print(f"  CPython accepted {accepted_noncanon}/{total} NON-canonical partial blocks (trailing bits ignored)")

if __name__ == "__main__":
    main()
