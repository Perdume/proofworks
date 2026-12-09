#!/usr/bin/env python3
"""SMT queries for .NET's UInt128/Int128 <-> double conversions.

.NET does not use compiler-builtins' bit-only code: its conversions are a C#
port of m-ou-se/floatconv's `u128_to_f64_round`, `f64_to_u128` and
`f64_to_i128`, which use double additions. This script transcribes the C# of
dotnet/runtime main at commit 361e9e92f69e2755fba3409c0a0d665f4229a5d5
(src/libraries/System.Private.CoreLib/src/System/UInt128.cs, sha256
9475ad805b8cc5d931d01f4129b789e46a5ef69af3e99e02c8002b0151333a27, and Int128.cs,
sha256 5504624754512ad450028788b0bb68f368f56346a9beb5595911e83a11784b5d) into SMT-LIB with the
floating-point theory (double operations as fp.add/fp.sub RNE) and asks z3
whether any argument gives a result other than the correctly rounded one
(integer -> double) or Rust-style truncation with saturation (double ->
integer, which is what the C# operators document).

    python3 -I dotnet_conv.py OUTDIR      write the four queries
    python3 -I dotnet_conv.py OUTDIR run  write them and run z3 (each must be unsat)

`(double)(ulong)` (the `_upper == 0` branch) is taken to be correctly rounded
(an x64 instruction or the JIT helper); it is not modelled.
"""
import os
import subprocess
import sys

D = "(_ FloatingPoint 11 53)"


def fp(bits):
    return "((_ to_fp 11 53) #x%016x)" % bits


def u128_to_f64(x):
    # explicit operator double(UInt128 value)
    upper = "((_ extract 127 64) %s)" % x
    lower = "((_ extract 63 0) %s)" % x
    two52, two76, two104, two128 = fp(0x4330000000000000), fp(0x44B0000000000000), fp(0x4670000000000000), fp(0x47F0000000000000)
    # (value._upper >> 40) == 0
    small = "(= (bvlshr %s #x%016x) #x0000000000000000)" % (upper, 40)
    # lower = UInt64BitsToDouble(TwoPow52Bits | ((value._lower << 12) >> 12)) - TwoPow52
    l2 = "(fp.sub RNE ((_ to_fp 11 53) (bvor #x4330000000000000 (bvlshr (bvshl %s #x%016x) #x%016x))) %s)" % (lower, 12, 12, two52)
    # upper = UInt64BitsToDouble(TwoPow104Bits | (ulong)(value >> 52)) - TwoPow104
    u2 = "(fp.sub RNE ((_ to_fp 11 53) (bvor #x4670000000000000 ((_ extract 63 0) (bvlshr %s #x%032x)))) %s)" % (x, 52, two104)
    # lower = UInt64BitsToDouble(TwoPow76Bits | ((ulong)(value >> 12) >> 12) | (value._lower & 0xFFFFFF)) - TwoPow76
    l3 = ("(fp.sub RNE ((_ to_fp 11 53) (bvor #x44b0000000000000 (bvor (bvlshr ((_ extract 63 0) (bvlshr %s #x%032x)) #x%016x) "
          "(bvand %s #x0000000000ffffff)))) %s)") % (x, 12, 12, lower, two76)
    # upper = UInt64BitsToDouble(TwoPow128Bits | (value._upper >> 12)) - TwoPow128
    u3 = "(fp.sub RNE ((_ to_fp 11 53) (bvor #x47f0000000000000 (bvlshr %s #x%016x))) %s)" % (upper, 12, two128)
    hw = "((_ to_fp_unsigned 11 53) RNE %s)" % lower
    return "(ite (= %s #x0000000000000000) %s (ite %s (fp.add RNE %s %s) (fp.add RNE %s %s)))" % (upper, hw, small, l2, u2, l3, u3)


def query_u128_f64():
    return "\n".join([
        "; .NET explicit operator double(UInt128): result != correctly rounded value",
        "(set-logic QF_FPBV)",
        "(declare-const x (_ BitVec 128))",
        "(define-fun got () %s %s)" % (D, u128_to_f64("x")),
        "(assert (not (= got ((_ to_fp_unsigned 11 53) RNE x))))",
        "(check-sat)", ""])


def query_i128_f64():
    # if (IsNegative(value)) { value = -value; return -(double)(UInt128)(value); } return (double)(UInt128)(value);
    return "\n".join([
        "; .NET explicit operator double(Int128): result != correctly rounded value",
        "(set-logic QF_FPBV)",
        "(declare-const x (_ BitVec 128))",
        "(define-fun neg () Bool (bvslt x #x00000000000000000000000000000000))",
        "(define-fun mag () (_ BitVec 128) (ite neg (bvneg x) x))",
        "(define-fun u () %s %s)" % (D, u128_to_f64("mag")),
        "(define-fun got () %s (ite neg (fp.neg u) u))" % D,
        "(assert (not (= got ((_ to_fp 11 53) RNE x))))",
        "(check-sat)", ""])


def query_f64_to(signed):
    w = []
    w.append("; .NET explicit operator %s(double): result != truncation with saturation" % ("Int128" if signed else "UInt128"))
    w.append("(set-logic QF_FPBV)")
    w.append("(declare-const b (_ BitVec 64))")
    w.append("(define-fun v () %s ((_ to_fp 11 53) b))" % D)
    # ToUInt128/ToInt128 on |value| (the Int128 path negates a negative value first; the UInt128 path
    # only reaches it with value >= 0): if (value >= 1.0) { result = new UInt128((bits << 12) >> 1 |
    # 0x8000_0000_0000_0000, 0); result >>= (1023 + 128 - 1 - (int)(bits >> 52)); } else 0
    w.append("(define-fun ab () (_ BitVec 64) (bvand b #x7fffffffffffffff))")
    w.append("(define-fun hi () (_ BitVec 64) (bvor (bvlshr (bvshl ab #x000000000000000c) #x0000000000000001) #x8000000000000000))")
    w.append("(define-fun sh () (_ BitVec 128) (bvsub #x0000000000000000000000000000047e ((_ zero_extend 64) (bvlshr ab #x0000000000000034))))")
    # C# UInt128 >> int masks the amount with 127
    w.append("(define-fun r () (_ BitVec 128) (ite (fp.geq (fp.abs v) %s) (bvlshr (concat hi #x0000000000000000) (bvand sh #x0000000000000000000000000000007f)) #x00000000000000000000000000000000))" % fp(0x3FF0000000000000))
    if not signed:
        # if (IsNegative(value) || IsNaN(value)) MinValue; else if (value >= 2^128) MaxValue; else ToUInt128(value)
        w.append("(define-fun got () (_ BitVec 128) (ite (or (fp.isNegative v) (fp.isNaN v)) #x00000000000000000000000000000000 "
                 "(ite (fp.geq v %s) #xffffffffffffffffffffffffffffffff r)))" % fp(0x47F0000000000000))
        w.append("(define-fun spec () (_ BitVec 128) (ite (fp.isNaN v) #x00000000000000000000000000000000 (ite (fp.leq v (fp.neg %s)) "
                 "#x00000000000000000000000000000000 (ite (fp.geq v %s) #xffffffffffffffffffffffffffffffff ((_ fp.to_ubv 128) RTZ v)))))"
                 % (fp(0x3FF0000000000000), fp(0x47F0000000000000)))
    else:
        # if (value <= -2^127) MinValue; else if NaN 0; else if (value >= 2^127) MaxValue; else ToInt128(value):
        # isNegative -> negate value, convert, negate result
        w.append("(define-fun got () (_ BitVec 128) (ite (fp.leq v (fp.neg %s)) #x80000000000000000000000000000000 (ite (fp.isNaN v) "
                 "#x00000000000000000000000000000000 (ite (fp.geq v %s) #x7fffffffffffffffffffffffffffffff (ite (fp.isNegative v) (bvneg r) r)))))"
                 % (fp(0x47E0000000000000), fp(0x47E0000000000000)))
        w.append("(define-fun spec () (_ BitVec 128) (ite (fp.isNaN v) #x00000000000000000000000000000000 (ite (fp.lt v (fp.neg %s)) "
                 "#x80000000000000000000000000000000 (ite (fp.geq v %s) #x7fffffffffffffffffffffffffffffff ((_ fp.to_sbv 128) RTZ v)))))"
                 % (fp(0x47E0000000000000), fp(0x47E0000000000000)))
    w.append("(assert (not (= got spec)))")
    w.append("(check-sat)")
    w.append("")
    return "\n".join(w)


QUERIES = {
    "dotnet_uint128_to_double.smt2": query_u128_f64,
    "dotnet_int128_to_double.smt2": query_i128_f64,
    "dotnet_double_to_uint128.smt2": lambda: query_f64_to(False),
    "dotnet_double_to_int128.smt2": lambda: query_f64_to(True),
}


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else "."
    os.makedirs(out, exist_ok=True)
    bad = 0
    for name, q in QUERIES.items():
        path = os.path.join(out, name)
        with open(path, "w") as fh:
            fh.write(q())
        if len(sys.argv) > 2 and sys.argv[2] == "run":
            r = subprocess.run(["z3", "-smt2", path], capture_output=True, text=True, timeout=3600).stdout.strip()
            bad += r != "unsat"
            print("  %-32s %s" % (name, r))
    if len(sys.argv) > 2 and sys.argv[2] == "run":
        print("dotnet_conv.py: %d queries, %d not unsat" % (len(QUERIES), bad))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
