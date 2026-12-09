#!/usr/bin/env python3
"""Independent oracle for the amount reading (verify-full).

Spells amounts the way 시행규칙 제2조제2항 does (금113,560원(금일십일만삼천오백육십원):
every non-zero digit written, 일 kept before 십·백·천·만·억·조·경, no spaces) and
compares a seeded random sample against `gongmun amount`.

    python3 -I research/gongmun/amount_oracle.py BINARY [COUNT]
"""
import random
import subprocess
import sys

DIGIT = "영일이삼사오육칠팔구"
SMALL = ["", "십", "백", "천"]
BIG = ["", "만", "억", "조", "경"]


def words(n):
    if n == 0:
        return "영"
    out = []
    group = 0
    while n:
        part = n % 10000
        if part:
            s = "".join(DIGIT[int(d)] + SMALL[3 - k] for k, d in enumerate(f"{part:04d}") if d != "0")
            out.append(s + BIG[group])
        n //= 10000
        group += 1
    return "".join(reversed(out))


def main():
    binary = sys.argv[1]
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 200_000
    rng = random.Random(20261209)
    nums = [0, 1, 10, 113560, 2**64 - 1] + [10**k + d for k in range(20) for d in (-1, 0, 1) if 0 <= 10**k + d < 2**64]
    while len(nums) < count:
        digits = rng.randint(1, 20)
        n = int("".join(rng.choice("0001234567890") for _ in range(digits)))
        if n < 2**64:
            nums.append(n)
    bad = 0
    for i in range(0, len(nums), 5000):
        chunk = nums[i : i + 5000]
        out = subprocess.run([binary, "amount", *map(str, chunk)], capture_output=True, check=True, text=True).stdout
        for n, line in zip(chunk, out.splitlines()):
            text, w = line.split("\t")
            want = f"금{n:,}원(금{words(n)}원)"
            if w != words(n) or text != want:
                bad += 1
                if bad < 10:
                    print(f"amount oracle: {n}: got {line!r}, want {want!r}")
    if bad:
        sys.exit(f"amount oracle: {bad} of {len(nums)} differ")
    print(f"amount oracle: {len(nums)} amounts agree with the Python reading (금…원(금…원), commas, 일 before every unit)")


if __name__ == "__main__":
    main()
