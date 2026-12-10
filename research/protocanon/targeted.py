"""Grammar-based edge cases for the protocanon differential.

cases() returns "TYPE HEX" lines, one per input, covering every rule of
crates/protocanon/src/rules.rs on every field shape of the torture schema
(research/protocanon/schema): varint widths and overflows, tags, lengths,
wire-type mismatches, duplicates and merging, oneof interleavings, packing,
map entries, UTF-8, groups, required fields, nesting depth, unknown fields.
"""

M64 = (1 << 64) - 1


def varint(v):
    v &= M64
    out = bytearray()
    while v >= 0x80:
        out.append((v & 0x7F) | 0x80)
        v >>= 7
    out.append(v)
    return bytes(out)


def overlong(v, extra):
    """v's varint padded with `extra` continuation bytes (value unchanged)."""
    b = bytearray(varint(v))
    for _ in range(extra):
        b[-1] |= 0x80
        b.append(0)
    return bytes(b)


def raw_varint(groups):
    """A varint from explicit 7-bit groups (low first)."""
    out = bytearray()
    for i, g in enumerate(groups):
        out.append(g | (0x80 if i < len(groups) - 1 else 0))
    return bytes(out)


def tag(n, wt):
    return varint(n << 3 | wt)


def V(n, v):
    return tag(n, 0) + varint(v)


def L(n, b):
    return tag(n, 2) + varint(len(b)) + b


def F32(n, x):
    return tag(n, 5) + (x & 0xFFFFFFFF).to_bytes(4, "little")


def F64(n, x):
    return tag(n, 1) + (x & M64).to_bytes(8, "little")


def G(n, body):
    return tag(n, 3) + body + tag(n, 4)


def zz(v):
    return ((v << 1) ^ (v >> 63)) & M64


def cases():
    out = []

    def add(ty, b):
        out.append("%s %s" % (ty, bytes(b).hex()))

    A, S, T, SM = "pc3.All", "pc3.Sub", "pc3.Tiny", "pc3.Small"
    A2, S2, RQ, ED = "pc2.All2", "pc2.Sub2", "pc2.Req", "pce.Ed"
    REQ = V(13, 1)  # pce.Ed.required_i32, needed for every Ed input

    # --- varint widths, per varint field type -----------------------------
    vals = [0, 1, 2, 127, 128, 150, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFF, 0x100000000, 0x100000001,
            0x1FFFFFFFF, 0x7FFFFFFFFFFFFFFF, 0x8000000000000000, M64, M64 - 1, (-2) & M64, (-1) & M64,
            ((-1) & 0xFFFFFFFF), ((-2) & 0xFFFFFFFF), 0xFFFFFFFF00000001, 0x80000000FFFFFFFF]
    over = [raw_varint([0x7F] * 9 + [0x7F]), raw_varint([0x7F] * 9 + [0x03]), raw_varint([0x7F] * 9 + [0x02]),
            raw_varint([0x00] * 9 + [0x02]), raw_varint([0x01] + [0x00] * 8 + [0x7E]), raw_varint([0x00] * 10 + [0x01]),
            raw_varint([0x01] + [0x00] * 10), raw_varint([0x7F] * 5)[:-1] + b""]
    for ty, nums in [(A, [1, 2, 3, 4, 5, 6, 13, 16, 20, 21, 22, 25, 28, 51, 55]), (A2, [1, 2, 3, 4, 8, 11, 41, 43]),
                     (T, [1]), (SM, [1, 2, 7, 10])]:
        for n in nums:
            for v in vals:
                add(ty, V(n, v))
            for e in (1, 2, 4, 8):
                add(ty, tag(n, 0) + overlong(1, e))
                add(ty, tag(n, 0) + overlong(0, e))
            add(ty, tag(n, 0) + overlong(0, 9))
            add(ty, tag(n, 0) + overlong(5, 9 - len(varint(5)) + 1))
            for o in over:
                add(ty, tag(n, 0) + o)
    for v in [0, 1, 2, 7, 99, (-1) & M64, (-1) & 0xFFFFFFFF, 0x100000001, 0x100000063]:
        add(ED, REQ + V(7, v))
        add(ED, REQ + V(9, v))
        add(ED, REQ + V(2, v))
        add(ED, REQ + V(1, v))
    add(ED, b"")
    add(ED, V(13, 0))
    add(ED, V(13, (-1) & 0xFFFFFFFF))

    # --- tags -------------------------------------------------------------
    for ty, n in [(A, 1), (T, 1), (A, 14), (A2, 1)]:
        wt = 2 if n == 14 else 0
        val = (varint(1) + b"a") if n == 14 else varint(1)
        for e in range(1, 10):
            add(ty, overlong(n << 3 | wt, e) + val)
        add(ty, raw_varint([(n << 3 | wt) & 0x7F, 0, 0, 0, 0x10]) + val)  # tag + 2^32
        add(ty, raw_varint([(n << 3 | wt) & 0x7F, 0, 0, 0, 0x7F]) + val)
        add(ty, raw_varint([(n << 3 | wt) & 0x7F] + [0] * 8 + [0x02]) + val)
        add(ty, raw_varint([(n << 3 | wt) & 0x7F, 0, 0, 0, 0x01]) + val)  # + 2^28 -> field n + 2^25
    for wt in range(8):
        add(A, bytes([wt]) + b"\x01\x02\x03\x04\x05\x06\x07\x08")
        add(A, tag(1, wt) + b"\x01\x02\x03\x04\x05\x06\x07\x08")
        add(A, tag(99, wt) + b"\x01\x02\x03\x04\x05\x06\x07\x08")
        add(T, tag(1, 7) if wt == 0 else tag(2, wt) + b"\x00" * 8)
    for n in [18999, 19000, 19001, 19500, 19999, 20000, 20001, (1 << 29) - 1, 536870910, 100000]:
        add(A, V(n, 1))
        add(A2, V(n, 1))
    add(A, varint((1 << 29) << 3) + b"\x01")
    add(A, varint(((1 << 29) << 3) | 0) + b"\x01")
    add(A, varint(0xFFFFFFFF) + b"\x01")
    add(A, varint((1 << 32) | 8) + b"\x01")
    add(A, varint((1 << 35) | 8) + b"\x01")
    for n in [100, 150, 199, 200]:
        add(A2, V(n, 5))
        add(A2, L(n, b"xy"))

    # --- lengths ----------------------------------------------------------
    for ty, n in [(A, 14), (A, 15), (A, 17), (A, 31), (A, 61), (A2, 9), (A2, 12), (SM, 4)]:
        body = {17: V(1, 1), 31: b"\x01\x02", 61: V(1, 1) + L(2, b"a"), 12: V(1, 1)}.get(n, b"ab")
        for e in range(1, 10):
            add(ty, tag(n, 2) + overlong(len(body), e) + body)
        add(ty, tag(n, 2) + raw_varint([len(body), 0, 0, 0, 0x10]) + body)  # len + 2^32
        add(ty, tag(n, 2) + raw_varint([len(body), 0, 0, 0, 0x08]) + body)  # len + 2^31
        add(ty, tag(n, 2) + raw_varint([len(body)] + [0] * 8 + [0x02]) + body)
        add(ty, tag(n, 2) + varint(len(body) + 1) + body)
        add(ty, tag(n, 2) + varint(len(body) + 1 + (1 << 32)) + body)
        add(ty, tag(n, 2) + varint(0x7FFFFFFF) + body)
        add(ty, tag(n, 2) + varint(0x80000000) + body)
        add(ty, tag(n, 2) + varint(M64) + body)
        add(ty, tag(n, 2) + varint((-1) & 0xFFFFFFFF) + body)
        add(ty, tag(n, 2) + varint(len(body)) + body[:-1])
        add(ty, tag(n, 2))

    # --- fixed width, floats ------------------------------------------------
    nan32 = [0x7FC00000, 0x7F800001, 0x7FA00000, 0xFFC00000, 0xFF800001, 0x7FFFFFFF, 0x7F800000, 0x80000000, 0]
    nan64 = [0x7FF8000000000000, 0x7FF0000000000001, 0x7FF4000000000000, 0xFFF8000000000000,
             0xFFF0000000000001, 0x7FFFFFFFFFFFFFFF, 0x7FF0000000000000, 0x8000000000000000, 0]
    for x in nan32:
        add(A, F32(11, x))
        add(A, F32(26, x))
        add(A, L(37, x.to_bytes(4, "little")))
        add(A2, F32(7, x))
        add(A, F32(7, x))
        add(A, F32(9, x))
    for x in nan64:
        add(A, F64(12, x))
        add(A, F64(27, x))
        add(A, L(38, x.to_bytes(8, "little")))
        add(A, L(66, V(1, 1) + F64(2, x)))
        add(A2, F64(6, x))
        add(A, F64(8, x))
        add(A, F64(10, x))
    for n, w in [(7, 4), (8, 8), (9, 4), (10, 8), (11, 4), (12, 8)]:
        add(A, tag(n, 5 if w == 4 else 1) + b"\x01" * (w - 1))
    add(SM, F32(3, 0))
    add(SM, F32(3, 1))

    # --- wire-type mismatches -----------------------------------------------
    payloads = {0: varint(1), 1: b"\x01" * 8, 2: varint(2) + b"\x08\x01", 5: b"\x01" * 4, 3: b"\x08\x01" + b"\x0c"}

    def rec_wt(n, wt):
        if wt == 3:
            return tag(n, 3) + V(1, 1) + tag(n, 4)
        return tag(n, wt) + payloads[wt]

    for ty, nums in [(A, [1, 2, 7, 8, 11, 12, 13, 14, 15, 16, 17, 20, 23, 31, 35, 37, 41, 43, 44, 51, 52, 53, 55, 61, 62, 70]),
                     (A2, [1, 8, 9, 11, 12, 13, 16, 21, 22, 23, 24, 26, 31, 41, 42, 43, 50]),
                     (SM, [1, 3, 4, 5, 6, 7, 8, 9]), (RQ, [1, 2]), (S, [1, 2, 3, 4])]:
        for n in nums:
            for wt in (0, 1, 2, 3, 5):
                add(ty, rec_wt(n, wt))
                add(ty, V(1, 7) + rec_wt(n, wt) + V(1, 9))
            add(ty, rec_wt(n, 2) + rec_wt(n, 0))
    for n in (1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12):
        for wt in (0, 1, 2, 3, 5):
            add(ED, REQ + rec_wt(n, wt))
    add(RQ, V(1, 1) + V(2, 0))
    add(RQ, V(1, 1) + V(2, 3) + b"\x08\x05\x10")
    add(A2, V(42, 2) + b"\x08\x07")
    add(A, V(17, 2) + b"\x08\x07")
    add(A, V(53, 2) + b"\x08\x07")
    add(A, V(70, 2) + b"\x08\x07")
    add(A, V(62, 4) + V(1, 1) + b"\x12\x00")
    add(A, tag(17, 1) + V(1, 3) + V(2, 0) + b"\x08\x09\x0a")
    add(A, tag(17, 5) + V(1, 3) + b"\x00\x00")

    # --- duplicates, merging, oneof ---------------------------------------------
    sub1, sub2 = V(1, 1), L(2, b"x")
    for ty, n, a, b in [(A, 1, V(1, 1), V(1, 2)), (A, 14, L(14, b"a"), L(14, b"b")), (A, 15, L(15, b"a"), L(15, b"")),
                        (A, 17, L(17, sub1), L(17, sub2)), (A, 17, L(17, V(1, 1)), L(17, V(1, 2))),
                        (A, 17, L(17, L(3, V(1, 1))), L(17, L(3, L(2, b"y")))), (A, 17, L(17, L(4, b"\x01")), L(17, L(4, b"\x02"))),
                        (A, 17, L(17, V(4, 1)), L(17, L(4, b"\x02"))), (A, 20, V(20, 0), V(20, 5)), (A, 23, L(23, b"a"), L(23, b"")),
                        (A2, 1, V(1, 7), V(1, 8)), (A2, 12, L(12, V(1, 1)), L(12, L(2, b"x"))), (A2, 13, G(13, V(14, 1)), G(13, L(15, b"x"))),
                        (A2, 13, G(13, V(14, 1)), G(13, V(14, 2))), (A2, 50, L(50, V(1, 1)), L(50, L(2, V(1, 2)))),
                        (A2, 50, L(50, b""), L(50, V(1, 3))), (A2, 50, L(50, L(2, b"")), L(50, L(2, V(1, 2)))),
                        (A, 70, L(70, V(1, 1)), L(70, V(2, 2))), (ED, 3, G(3, V(1, 1)), G(3, V(1, 2))),
                        (ED, 12, L(12, V(1, 1)), L(12, V(1, 2)))]:
        pre = REQ if ty == ED else b""
        add(ty, pre + a + b)
        add(ty, pre + b + a)
        add(ty, pre + a + V(99, 1) + b)
        add(ty, pre + a + a)
    on = {51: V(51, 5), 52: L(52, b"s"), 53: L(53, V(1, 1)), 54: L(54, V(1, 2)), 55: V(55, 1),
          530: L(53, L(2, b"q")), 51.0: V(51, 0), 52.0: L(52, b""), 53.0: L(53, b"")}
    keys = list(on)
    for a in keys:
        for b in keys:
            add(A, on[a] + on[b])
            for c in (53, 530, 51):
                add(A, on[a] + on[b] + on[c])
    po = {41: V(41, 3), 42: L(42, V(1, 1)), 420: L(42, L(2, b"z")), 43: V(43, 5), 430: V(43, 99), 431: V(43, 0)}
    for a in po:
        for b in po:
            add(A2, po[a] + po[b])
            add(A2, po[a] + po[b] + po[a])
    for a in (V(7, 1), L(8, b"y"), L(8, b""), V(7, 0)):
        for b in (V(7, 2), L(8, b"z"), V(7, 0)):
            add(SM, a + b)
    add(A, on[51] + tag(52, 0) + varint(1))
    add(A, on[53] + tag(51, 2) + varint(1) + b"\x00")
    add(A, on[53] + V(54, 1) + on[530])

    # --- packing ---------------------------------------------------------------
    def packed(n, elems):
        return L(n, b"".join(elems))

    for ty, n, elems in [(A, 31, [varint(1), varint(2)]), (A, 31, [varint((-1) & M64)]), (A, 31, [varint(0xFFFFFFFF)]),
                         (A, 32, [varint(M64)]), (A, 33, [varint(1 << 32)]), (A, 34, [varint(zz(-3))]),
                         (A, 35, [(1).to_bytes(4, "little")]), (A, 36, [(5).to_bytes(8, "little")]),
                         (A, 37, [(0x7F800001).to_bytes(4, "little")]), (A, 38, [(1).to_bytes(8, "little")]),
                         (A, 39, [b"\x00", b"\x01", b"\x02"]), (A, 40, [varint(1), varint(99), varint((-1) & M64)]),
                         (A, 44, [varint(1)]), (A, 45, [varint(1)]), (A2, 21, [varint(1), varint(2)]),
                         (A2, 22, [varint(1)]), (A2, 23, [varint(1), varint(99), varint(5)]), (A2, 24, [varint(1), varint(99), varint(5)]),
                         (A2, 24, [varint(99)]), (A2, 27, [b"\x01", b"\x02"]), (A2, 28, [(1).to_bytes(8, "little")]),
                         (S, 4, [varint(3)]), (SM, 5, [varint(zz(-1)), varint(1 << 33)])]:
        wt = 0 if len(elems[0]) not in (4, 8) or n in (31, 32, 33, 34, 39, 40, 44, 45, 21, 22, 23, 24, 27, 4, 5) else (5 if len(elems[0]) == 4 else 1)
        single = [tag(n, wt) + e for e in elems]
        add(ty, packed(n, elems))
        add(ty, b"".join(single))
        add(ty, packed(n, elems) + b"".join(single))
        add(ty, b"".join(single) + packed(n, elems))
        add(ty, packed(n, elems) + packed(n, elems))
        add(ty, packed(n, []))
        add(ty, packed(n, []) + packed(n, elems))
        add(ty, packed(n, elems) + V(99, 1) + packed(n, elems))
        add(ty, packed(n, elems + [b"\x80"]))
        add(ty, packed(n, [overlong(1, 2)]))
    for ty, n, w in [(A, 35, 4), (A, 36, 8), (A, 37, 4), (A, 38, 8), (A2, 28, 8)]:
        for k in range(1, w + 2):
            add(ty, L(n, b"\x01" * k))
    add(ED, REQ + L(6, varint(1) + varint(2)))
    add(ED, REQ + V(5, 1) + V(5, 2))
    add(ED, REQ + L(8, varint(1) + varint(9) + varint(2)))
    add(ED, REQ + V(8, 9))
    add(A, L(1, varint(5) + varint(6)))
    add(A, L(13, b"\x01\x00"))
    add(A, L(16, varint(1)))
    add(A2, L(11, varint(99) + varint(1)))
    add(A2, L(1, varint(5)))

    # --- maps ------------------------------------------------------------------------
    def entry(*recs):
        return b"".join(recs)

    for n, k1, k2, v1, v2 in [
        (61, V(1, 1), V(1, 2), L(2, b"a"), L(2, b"b")),
        (62, L(1, b"a"), L(1, b"b"), L(2, V(1, 1)), L(2, L(2, b"x"))),
        (63, V(1, 0), V(1, 1), V(2, 5), V(2, 6)),
        (64, V(1, 1), V(1, M64), V(2, 1), V(2, 99)),
        (65, L(1, b"k"), L(1, b"\xc3\xa9"), L(2, b"v"), L(2, b"")),
        (66, V(1, zz(-1)), V(1, zz(1)), F64(2, 0x3FF0000000000000), F64(2, 0x7FF0000000000001)),
        (67, F64(1, 1), F64(1, M64), V(2, 1), V(2, 0xFFFFFFFF)),
    ]:
        e1, e2 = entry(k1, v1), entry(k2, v2)
        for b in [L(n, e1), L(n, e1) + L(n, e2), L(n, e2) + L(n, e1), L(n, e1) + L(n, entry(k1, v2)),
                  L(n, entry(k1, v1, v2)), L(n, entry(v1, k1)), L(n, entry(k1)), L(n, entry(v1)), L(n, b""),
                  L(n, entry(k1, k2, v1)), L(n, entry(k1, v1, V(3, 1))), L(n, entry(V(3, 1), k1, v1)),
                  L(n, entry(k1, v1, G(4, b""))), L(n, entry(k1, v1, tag(5, 4))),
                  L(n, entry(k1, v1)) + V(99, 1) + L(n, entry(k1, v2)), L(n, entry(k1, v1)) + L(n, b"")]:
            add(A, b)
        add(A, L(n, entry(tag(1, 5) + b"\x01\x00\x00\x00", v1)))
        add(A, L(n, entry(k1, tag(2, 5) + b"\x01\x00\x00\x00")))
        add(A, L(n, entry(tag(1, 0) + overlong(1, 2), v1)))
    add(A, L(62, entry(L(1, b"a"), L(2, V(1, 1)))) + L(62, entry(L(1, b"a"), L(2, L(2, b"x")))))
    add(A, L(62, entry(L(1, b"a"), L(2, V(1, 1)), L(2, L(2, b"x")))))
    add(A, L(62, entry(L(1, b"\xff"), L(2, V(1, 1)))))
    add(A, L(62, entry(L(1, b"\xed\xa0\x80"), L(2, b""))))
    add(A, L(65, entry(L(1, b"\xc0\x80"), L(2, b"x"))))
    add(A, L(61, entry(V(1, 1), L(2, b"\xff"))))
    add(A, L(61, entry(V(1, (-1) & 0xFFFFFFFF), L(2, b"a"))))
    add(A, L(61, entry(V(1, (-1) & M64), L(2, b"a"))) + L(61, entry(V(1, (-1) & 0xFFFFFFFF), L(2, b"b"))))
    add(A, L(63, entry(V(1, 2), V(2, 1))))
    add(A, L(63, entry(V(1, 1 << 32), V(2, 1))))
    add(A, L(64, entry(V(1, 1), V(2, (-1) & 0xFFFFFFFF))))
    add(A, L(62, entry(L(1, b"a"), L(2, V(99, 1)))))
    add(A, L(62, entry(L(1, b"a"), L(2, L(3, V(1, 1))))) + L(62, entry(L(1, b"a"), L(2, L(3, L(2, b"q"))))))
    for k in [V(1, 1), V(1, 2)]:
        for v in [V(2, 1), V(2, 99), V(2, (-2) & M64), V(2, 0), b"", V(2, 5)]:
            add(A2, L(31, entry(k, v)))
            add(A2, L(31, entry(k, V(2, 1))) + L(31, entry(k, v)))
            add(A2, L(31, entry(k, v)) + L(31, entry(k, V(2, 5))))
    add(A2, L(32, entry(L(1, b"\xff"), L(2, V(1, 1)))))
    add(A2, L(32, entry(L(1, b"a"), L(2, L(2, b"\xff")))))
    add(A2, L(32, entry(L(1, b"a"))))
    add(SM, L(9, entry(V(1, 1), V(2, 1))) + L(9, entry(V(1, 1), V(2, 0))))
    add(SM, L(9, entry(V(1, 2), V(2, 1))) + L(9, entry(V(1, 1), V(2, 1))))
    add(SM, L(9, entry(V(1, 1), V(2, 2))))

    # --- UTF-8 ----------------------------------------------------------------------------
    strs = [b"", b"a", "é".encode(), "\U0001F600".encode(), b"\x00", "￾".encode(), "￿".encode(),
            b"\xff", b"\xc0\x80", b"\xed\xa0\x80", b"\xed\xbf\xbf", b"\xf4\x90\x80\x80", b"\xe2\x82", b"\x80",
            b"\xf0\x9f\x98", b"a\xfeb", b"\xc3", b"\xe0\x80\x80", b"\xf8\x88\x80\x80\x80", b"\xef\xbb\xbf"]
    for s in strs:
        add(A, L(14, s))
        add(A, L(23, s))
        add(A, L(41, s))
        add(A, L(52, s))
        add(A, L(17, L(2, s)))
        add(A, L(62, entry(L(1, s), L(2, b""))))
        add(A, L(61, entry(V(1, 1), L(2, s))))
        add(A2, L(9, s))
        add(A2, L(25, s))
        add(A2, L(12, L(2, s)))
        add(A2, G(13, L(15, s)))
        add(A2, L(32, entry(L(1, s), L(2, b""))))
        add(ED, REQ + L(10, s))
        add(ED, REQ + L(11, s))
        add(SM, L(4, s))

    # --- groups -----------------------------------------------------------------------------
    for b in [G(13, b""), G(13, V(14, 1)), tag(13, 3) + V(14, 1) + tag(14, 4), tag(13, 3) + V(14, 1),
              tag(13, 3) + V(14, 1) + tag(13, 4) + tag(13, 4), tag(13, 4), G(13, G(99, V(1, 1))),
              G(13, tag(99, 3) + V(1, 1) + tag(98, 4)) + tag(13, 4), G(16, V(17, 1)) + G(16, V(17, 2)),
              G(16, b"") + G(16, b""), tag(13, 3) + V(14, 1) + overlong(13 << 3 | 4, 1), G(13, L(12, V(1, 1))),
              G(99, b""), G(99, V(1, 1) + G(98, b"")), tag(99, 3) + V(1, 1), tag(99, 3) + tag(98, 4),
              tag(99, 4), G(13, tag(13, 4)), tag(13, 3) + tag(14, 3) + tag(13, 4) + tag(14, 4),
              L(12, tag(1, 4)), L(12, G(1, b"")), L(12, tag(5, 3)), L(12, tag(5, 3)) + tag(5, 4),
              G(13, V(14, 1)) + G(13, V(15, 1)), G(13, tag(14, 2) + b"\x00")]:
        add(A2, b)
    add(A, tag(99, 3) + V(1, 1) + tag(99, 4))
    add(A, tag(17, 3) + V(1, 1) + tag(17, 4))
    add(A, L(17, tag(1, 4)))
    add(A, L(17, tag(3, 3) + tag(3, 4)))
    add(A, L(17, tag(1, 3)) + tag(1, 4))
    add(A, tag(0, 3) + tag(0, 4))
    add(A, tag(99, 3) + tag(0, 4))
    for b in [G(3, V(1, 1)), L(3, V(1, 1)), G(3, b""), tag(3, 3) + V(1, 1), G(4, V(1, 1)) + G(4, V(1, 2)),
              L(4, V(1, 1)), G(12, V(1, 1)), G(3, V(1, 1)) + L(3, V(1, 2))]:
        add(ED, REQ + b)

    # --- required ------------------------------------------------------------------------------
    for b in [b"", V(1, 0), V(1, 1), L(2, b""), V(1, 1) + L(2, b""), V(1, 1) + L(2, V(1, 2)),
              V(1, 1) + L(2, b"") + L(2, V(1, 2)), V(1, 1) + L(2, L(2, V(1, 3))), V(1, 1) + L(2, V(1, 2) + L(2, b"")),
              tag(1, 2) + b"\x00", tag(1, 5) + b"\x01\x00\x00\x00", V(1, 1) + V(1, 2), V(1, 1) + L(2, V(1, 3)) + L(2, b"")]:
        add(RQ, b)
    for b in [L(50, b""), L(50, V(1, 1)), L(50, L(2, b"")), L(50, b"") + L(50, V(1, 1))]:
        add(A2, b)
    add(ED, b"")
    add(ED, V(1, 1))
    add(ED, tag(13, 2) + b"\x00")

    # --- nesting depth ---------------------------------------------------------------------------
    def nest(n, field, leaf, length=True):
        b = leaf
        for _ in range(n):
            b = L(field, b) if length else G(field, b)
        return b

    for d in [1, 31, 32, 33, 63, 64, 65, 98, 99, 100, 101, 102, 127, 128, 200, 1000, 10000]:
        add(A, nest(d, 70, V(1, 1)))
        add(A, nest(d, 70, b""))
        add(S, nest(d, 3, V(1, 1)))
        add(A2, nest(d, 12, b"") if d < 2 else L(12, nest(d - 1, 3, V(1, 1))))
        add(A, nest(d, 99, V(1, 1), length=False))
        add(A2, G(13, nest(d, 99, b"", length=False)))
        add(A, L(62, entry(L(1, b"a"), L(2, nest(d, 3, b"")))))
        add(RQ, V(1, 1) + nest(d, 2, V(1, 1)))
        add(SM, nest(d, 6, V(1, 1)))
    for d in [98, 99, 100, 101]:
        b = V(1, 1)
        for i in range(d):
            b = L(62, entry(L(1, b"k"), L(2, b))) if i % 2 == 0 else L(3, b)
        add(A, b)

    # --- unknown fields ----------------------------------------------------------------------------
    unk = [V(99, 1), F32(98, 1), F64(97, 1), L(96, b"xyz"), G(95, V(1, 1)), V(19000, 1), V(536870910, 2)]
    for u in unk:
        add(A, u)
        add(A, V(1, 1) + u + V(2, 2))
        add(A, L(17, u))
        add(A, L(17, V(1, 1) + u) + L(17, u + V(1, 2)))
        add(A2, u)
        add(A2, G(13, u))
        add(S, u + u)
        add(ED, REQ + u)
        add(SM, L(6, u))
    add(A, unk[0] + V(99, 2) + unk[3] + unk[0])
    add(A, V(99, 1) + V(98, 2) + V(97, 3))
    add(A, V(97, 3) + V(99, 1) + V(98, 2))
    add(A, L(96, b"") + V(96, 1) + F32(96, 2))

    # --- implicit defaults, presence -------------------------------------------------------------------
    for n in [1, 2, 3, 4, 5, 6, 13, 16]:
        add(A, V(n, 0))
    for n, z in [(7, F32(7, 0)), (8, F64(8, 0)), (9, F32(9, 0)), (10, F64(10, 0)), (11, F32(11, 0)), (12, F64(12, 0)),
                 (14, L(14, b"")), (15, L(15, b"")), (11, F32(11, 0x80000000)), (12, F64(12, 0x8000000000000000))]:
        add(A, z)
        add(A, V(1, 5) + z)
    for n in [20, 21, 22, 25, 28]:
        add(A, V(n, 0))
    add(A, L(23, b"") + L(24, b"") + F32(26, 0) + F64(27, 0))
    add(A, L(17, b""))
    add(A, L(70, b""))
    add(A2, V(1, 7))
    add(A2, V(1, 0) + V(8, 1) + L(9, b"hi") + V(11, 5) + F64(6, 0x3FF8000000000000))
    add(A, V(1, 5) + V(1, 0))
    add(A, L(14, b"a") + L(14, b""))

    # --- truncation and trailing bytes ------------------------------------------------------------------
    base = V(1, 150) + L(14, b"hello") + L(17, V(1, 1) + L(2, b"x")) + L(31, b"\x01\x02") + L(61, V(1, 1) + L(2, b"a"))
    for k in range(len(base) + 1):
        add(A, base[:k])
    for x in [b"\x00", b"\x80", b"\x08", b"\x0a", b"\x0b", b"\x0c", b"\x0f", b"\xff", b"\x07"]:
        add(A, base + x)
        add(A, L(17, V(1, 1) + x))
    return out


if __name__ == "__main__":
    for line in cases():
        print(line)
