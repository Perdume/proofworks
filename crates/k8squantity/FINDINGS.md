# apimachinery `resource.Quantity` findings (v0.37.3)

Behaviors of `k8s.io/apimachinery/pkg/api/resource` that a reader of a
manifest, or a re-implementation, would not expect. Every reproducer below
is a record in `tests/data/*.tsv`, labeled by the Go library itself
(`research/k8squantity/oracle`), and `k8squantity` reproduces each one bit
for bit. None of them is "fixed" here: the point of the crate is to say what
the API server does.

The `tsv` columns for `parse` records are: input, `OK`, `String()`,
canonical form, `Format`, representation (`I` int64Amount / `D` inf.Dec),
`AsDec()` unscaled and scale, `Value()`, `MilliValue()`, `AsInt64()`,
`AsApproximateFloat64()` bits.

## F1. DecimalSI drops the suffix above `E`: `1000E` serializes as `1`

`1000E` is 10^21. `CanonicalizeBytes` normalizes it to mantissa 1, exponent
21, and asks the DecimalSI table for a suffix with exponent 21. There is
none (`E` = 18 is the largest), the lookup result is ignored, and the number
is printed with no suffix at all:

```
1000E    OK  1   1   DecimalSI  I  1000   -18  0  0  ...   (boundary.tsv)
12000E   OK  12  12  DecimalSI  I  12000  -18  0  0  ...
```

Any DecimalSI value whose normalized exponent is above 18 is affected, also
when it comes out of arithmetic (`999E` + `1E`). Since `MarshalJSON` uses the
same string, an object stored with `1000E` reads back as `1`: the value
changes by a factor of 10^21. `k8sq check` reports this as
`round-trip-changes-value`.

## F2. `String()` echoes non-canonical input verbatim

When the int64 fast path sees an input it considers canonical, it caches the
input string and `String()`/`MarshalJSON` return it unchanged. The test only
looks at the digits, not at the sign, leading zeros or the decimal point:

```
+1      OK  +1     1      DecimalSI   (exhaustive4.tsv)
001     OK  001    1      DecimalSI
1.500   OK  1.500  1500m  DecimalSI   (boundary.tsv)
1.G     OK  1.G    1G     DecimalSI
+3Ki    OK  +3Ki   3Ki    BinarySI
```

So equal quantities serialize differently (`1.500` vs `1500m`), and the
documented "no fractional digits" canonical form does not hold for `1.500`.
Tools that diff the API server's output against their own canonical form see
spurious changes. `k8sq check` reports `echoed-non-canonical`.

## F3. Exponents are truncated to int32

The `e`/`E` exponent is parsed as int64 and converted with `int32(...)`:

```
1e4294967296     OK  1e4294967296    1               DecimalExponent  I  1   0            (value 1)
1.5e-2147483648  OK  150e2147483646  150e2147483646  DecimalExponent  I  15  -2147483647  (value 1.5·10^2147483647)
1000e2147483647  OK  1e-2147483646   1e-2147483646   DecimalExponent  I  1000 -2147483647 (value 10^2147483650)
```

`1e4294967296` is 1 (and is echoed as `1e4294967296`, F2), a negative
exponent can produce a huge value, and `1000e2147483647` (10^2147483650)
serializes as `1e-2147483646`. The same int32 wrap-around inside the
scale arithmetic makes `1e2147483648` equal to 1n (hand-derived in
`tests/beyond_oracle.rs`; the oracle cannot finish that record, see F8).
`k8sq check` reports `exponent-truncated`.

## F4. `ParseQuantity` panics on some 30-byte inputs

```
1000000000000000000e2147483639   PANIC   (boundary.tsv)
```

19 significant digits force the inf.Dec path; the rounding shift
`9 − (0 − 2147483639)` wraps to −2^31, and inf's `exp10(−shift)` indexes its
cache with −2147483648: `runtime error: index out of range`. A parser
returning an error is expected; a parser panicking is not. `k8squantity`
returns `ParseError::Panic(GoPanic::IndexOutOfRange(-2147483648))`.

## F5. `Cmp` panics (integer divide by zero)

```
1e2147483647   1n             PANIC  ...   (pairs.tsv, Cmp column)
1.5e-2147483648  1m           PANIC  ...
```

`int64Amount.Cmp` subtracts the two scales in int32; the difference wraps
negative, and `divideByScaleInt64` divides by `pow10Int64(negative) = 0`.
`Quantity::cmp_value` gives the exact order; `Quantity::apimachinery_cmp`
reports the panic.

## F6. `Add`/`Sub` return wrong values without an error

Same wrap-around, in `int64Amount.Add`: `positiveScaleInt64` gets a negative
scale, multiplies by nothing, and reports success.

```
a                b    Add      Sub
1e2147483647     1n   2e-9     0       (pairs.tsv)
1.5e-2147483648  1m   16e-3    14e-3
```

10^2147483647 + 1n = 2n, and 10^2147483647 − 1n = 0.

## F7. `Value()` / `MilliValue()` rounding depends on the representation

`Value()` is documented as "rounded up to the nearest integer away from 0".
That holds for the int64 representation (`-1.5` → −2). For the inf.Dec
representation the fast path truncates toward zero and then adds 1, which
for negative numbers is neither away from zero nor a ceiling:

```
-1.5           OK  -1500m      ...  I  -15             1  -2    -1500     (boundary.tsv)
-1.1Ki         OK  -1126400m   ...  D  -1126400000000  9  -1125 -1126400
-0.0000000005  OK  -1n         ...  D  -1              9   1     1
-1.0000000001  OK  -1000000001n ... D  -1000000001     9   0    -999
```

A negative quantity can report a positive `Value()` (−1n → 1).

## F8. Overflow in `Value()` / `MilliValue()` / BinarySI is silent

- BinarySI values above 2^63−1 are capped without an error:
  `99103911906000029766Ti` is 9223372036854775807 (and its `MilliValue()` is
  −1000).
- `MilliValue()` of `9223372036854776` (a value from kueue's scheduler tests)
  is −9223372036854775616: the ×1000 fast path returns the wrapped product.
- `Value()` of `10000000000000000000` is −8446744073709551616 (low 64 bits),
  of `1000E` it is 0. Which garbage comes back depends on the path.

`k8sq check` reports `binarysi-capped` and `millivalue-overflows`.

## F9. Cost of extreme exponents

On the inf.Dec path apimachinery materializes 10^k; `String()` then strips
factors of ten one division at a time, so its cost grows with the square of
k. Slow decoding of quantities like `1e-2147483647` has been noted publicly
(gke-labs/kube-agents#6303 bounds exponents for that reason). The oracle
labels exclude records over a fixed cost bound (`gen_corpus.py`
`internal_scale`); `tests/beyond_oracle.rs` derives their results by hand
from the Go source. `k8squantity` keeps the power of ten symbolic, so every
input costs O(length): 330 ns for the extreme cases above.

## F10. Other clients disagree with the API server

Measured in round 4 (`research/round4/k8squantity/LOG.txt`) on 2,081 random
quantities: the Python client accepts 122 invalid and rejects 27 valid
strings, `@kubernetes/client-node` 30 and 612, the Rust `kube_quantity` crate
19 and 155. On real values the JS client rejects decimal SI fractions such as
`0.05G` and returns `1.05m` as 0.0010500000000000002. `k8squantity` has 0
mismatches on the same 2,081 (`random-r4.tsv`) and on every other corpus.
