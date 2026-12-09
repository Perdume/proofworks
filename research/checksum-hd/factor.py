"""Factor each CRC-64 polynomial over GF(2) and give the order of x (HD=3 length)."""
import sys
import gf2

POLYS = {
    "ECMA-182": 0x42F0E1EBA9EA3693,
    "ISO": 0x000000000000001B,
    "Jones": 0xAD93D23594C935A9,
    "NVMe": 0xAD93D23594C93659,
    "FOP-64": 0x0000000000000057,
    "6sub8x": 0x00000000000000F1,
    "MS": 0x259C84CBA6426349,
}

for name, p in POLYS.items():
    f = gf2.full(p)
    fs = gf2.factor(f)
    prod = 1
    for q, e in fs:
        for _ in range(e):
            prod = gf2.mul(prod, q)
    assert prod == f
    o = gf2.order(f)
    assert gf2.xpow(o, f) == 1
    desc = " * ".join(f"[deg {gf2.deg(q)}{'^'+str(e) if e > 1 else ''}]" for q, e in fs)
    print(f"{name:9s} 0x{p:016x} factors {desc}  order(x)={o}  HD3 len={o - 64}")
    sys.stdout.flush()
