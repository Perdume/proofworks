//! `resource.Quantity` from k8s.io/apimachinery v0.37.3, ported line for line.

use crate::dec::{Dec, Fault};
use crate::gomath::*;
use crate::nat::{Big, Nat};
use crate::{Format, GoPanic, MAX_DIGITS, ParseError};
use alloc::string::{String, ToString};
use core::cmp::Ordering;
use core::fmt;

/// The two internal representations of a Go `Quantity`.
#[derive(Clone, Debug)]
pub(crate) enum Amount {
    /// `int64Amount{value, scale}`: value · 10^scale.
    Int { value: i64, scale: i32 },
    /// `infDecAmount`: an `inf.Dec`.
    Dec(Dec),
}

/// A Kubernetes resource quantity with apimachinery's exact semantics.
///
/// Besides the numeric value, a `Quantity` carries everything Go's
/// `resource.Quantity` carries and that changes its output: the [`Format`]
/// (suffix family), whether it is stored as `int64Amount` or `inf.Dec`, and
/// the cached original string that `String()` and `MarshalJSON` echo back
/// for inputs the parser considers already canonical.
#[derive(Clone, Debug)]
pub struct Quantity {
    pub(crate) amount: Amount,
    pub(crate) format: Format,
    pub(crate) cached: Option<String>,
}

impl Default for Quantity {
    /// Go's zero value `resource.Quantity{}`: 0 with an empty Format.
    fn default() -> Quantity {
        Quantity { amount: Amount::Int { value: 0, scale: 0 }, format: Format::Empty, cached: None }
    }
}

// ---------------------------------------------------------------- parsing

struct Split<'a> {
    positive: bool,
    value: &'a [u8],
    num: &'a [u8],
    denom: &'a [u8],
    suffix: &'a [u8],
}

const SUFFIX_CHARS: &[u8] = b"eEinumkKMGTP";

/// `parseQuantityString`.
fn parse_quantity_string(s: &[u8]) -> Result<Split<'_>, ParseError> {
    let mut positive = true;
    let mut pos = 0usize;
    let end = s.len();

    if pos < end {
        match s[0] {
            b'-' => {
                positive = false;
                pos += 1;
            }
            b'+' => pos += 1,
            _ => {}
        }
    }

    // strip leading zeros
    let mut i = pos;
    loop {
        if i >= end {
            return Ok(Split { positive, value: b"0", num: b"0", denom: b"", suffix: b"" });
        }
        if s[i] == b'0' {
            pos += 1;
            i += 1;
        } else {
            break;
        }
    }

    // extract the numerator
    let mut i = pos;
    let num: &[u8];
    loop {
        if i >= end {
            return Ok(Split { positive, value: &s[..end], num: &s[pos..end], denom: b"", suffix: b"" });
        }
        if s[i].is_ascii_digit() {
            i += 1;
        } else {
            num = &s[pos..i];
            pos = i;
            break;
        }
    }
    let num: &[u8] = if num.is_empty() { b"0" } else { num };

    // handle a denominator
    let mut denom: &[u8] = b"";
    if pos < end && s[pos] == b'.' {
        pos += 1;
        let mut i = pos;
        loop {
            if i >= end {
                return Ok(Split { positive, value: &s[..end], num, denom: &s[pos..end], suffix: b"" });
            }
            if s[i].is_ascii_digit() {
                i += 1;
            } else {
                denom = &s[pos..i];
                pos = i;
                break;
            }
        }
    }
    let value = &s[..pos];

    // grab the elements of the suffix
    let suffix_start = pos;
    let mut i = pos;
    loop {
        if i >= end {
            return Ok(Split { positive, value, num, denom, suffix: &s[suffix_start..end] });
        }
        if !SUFFIX_CHARS.contains(&s[i]) {
            pos = i;
            break;
        }
        i += 1;
    }
    if pos < end && (s[pos] == b'-' || s[pos] == b'+') {
        pos += 1;
    }
    let mut i = pos;
    loop {
        if i >= end {
            return Ok(Split { positive, value, num, denom, suffix: &s[suffix_start..end] });
        }
        if s[i].is_ascii_digit() {
            i += 1;
        } else {
            break;
        }
    }
    Err(ParseError::FormatWrong)
}

/// Go `strconv.ParseInt(s, 10, 64)`.
pub(crate) fn go_parse_int64(s: &[u8]) -> Option<i64> {
    let (neg, digits) = match s.first() {
        Some(b'+') => (false, &s[1..]),
        Some(b'-') => (true, &s[1..]),
        _ => (false, s),
    };
    if digits.is_empty() {
        return None;
    }
    let mut v: u64 = 0;
    for &d in digits {
        if !d.is_ascii_digit() {
            return None;
        }
        v = v.checked_mul(10)?.checked_add(u64::from(d - b'0'))?;
    }
    if neg {
        if v > 1u64 << 63 {
            return None;
        }
        Some((v as i64).wrapping_neg())
    } else {
        i64::try_from(v).ok()
    }
}

/// `quantitySuffixer.interpret`: (base, exponent, format).
fn interpret(suffix: &[u8]) -> Option<(i32, i32, Format)> {
    let dsi = Format::DecimalSI;
    Some(match suffix {
        b"" => (10, 0, dsi),
        b"n" => (10, -9, dsi),
        b"u" => (10, -6, dsi),
        b"m" => (10, -3, dsi),
        b"k" => (10, 3, dsi),
        b"M" => (10, 6, dsi),
        b"G" => (10, 9, dsi),
        b"T" => (10, 12, dsi),
        b"P" => (10, 15, dsi),
        b"E" => (10, 18, dsi),
        b"Ki" => (2, 10, Format::BinarySI),
        b"Mi" => (2, 20, Format::BinarySI),
        b"Gi" => (2, 30, Format::BinarySI),
        b"Ti" => (2, 40, Format::BinarySI),
        b"Pi" => (2, 50, Format::BinarySI),
        b"Ei" => (2, 60, Format::BinarySI),
        _ => {
            if suffix.len() > 1 && (suffix[0] == b'E' || suffix[0] == b'e') {
                let parsed = go_parse_int64(&suffix[1..])?;
                // int32(parsed): Go truncates to the low 32 bits.
                (10, parsed as i32, Format::DecimalExponent)
            } else {
                return None;
            }
        }
    })
}

/// inf `Dec.SetString` / `scan`: optional leading sign, digits with at most
/// one '.', at least one digit, nothing left over.
fn inf_set_string(s: &[u8]) -> Option<Dec> {
    let mut neg = false;
    let mut digits: alloc::vec::Vec<u8> = alloc::vec::Vec::with_capacity(s.len());
    let mut chars_seen = 0usize; // len(unscaled) in inf, which includes the sign
    let mut dp: Option<usize> = None;
    let mut any_digit = false;
    let mut i = 0;
    while i < s.len() {
        let ch = s[i];
        match ch {
            b'+' | b'-' => {
                if chars_seen > 0 || dp.is_some() {
                    break;
                }
                neg = ch == b'-';
                chars_seen += 1;
            }
            b'.' => {
                if dp.is_some() {
                    break;
                }
                dp = Some(chars_seen);
            }
            b'0'..=b'9' => {
                any_digit = true;
                digits.push(ch);
                chars_seen += 1;
            }
            _ => break,
        }
        i += 1;
    }
    if !any_digit || i != s.len() {
        return None;
    }
    // Scale(len(unscaled) - dp): int -> int32 truncation.
    let scale = match dp {
        Some(dp) => (chars_seen - dp) as i32,
        None => 0,
    };
    let coef = Nat::from_ascii_digits(&digits);
    Some(Dec::new(Big::from_nat(neg, coef), scale))
}

fn max_int64_dec() -> Dec {
    Dec::new(Big::from_i64(i64::MAX), 0)
}

impl Quantity {
    /// `resource.ParseQuantity`.
    pub fn parse(s: &str) -> Result<Quantity, ParseError> {
        Quantity::parse_bytes(s.as_bytes())
    }

    /// `resource.ParseQuantity` on raw bytes (Go strings may hold any bytes).
    pub fn parse_bytes(s: &[u8]) -> Result<Quantity, ParseError> {
        if s.is_empty() {
            return Err(ParseError::FormatWrong);
        }
        if s == b"0" {
            return Ok(Quantity {
                amount: Amount::Int { value: 0, scale: 0 },
                format: Format::DecimalSI,
                cached: Some(String::from("0")),
            });
        }

        let sp = parse_quantity_string(s)?;
        let (base, exponent, mut format) = interpret(sp.suffix).ok_or(ParseError::Suffix)?;

        let precision: i32;
        let mut scale: i32;
        let mut mantissa: i64 = 1;
        match format {
            Format::DecimalExponent | Format::DecimalSI => {
                scale = exponent;
                precision = 18i32.wrapping_sub((sp.num.len().wrapping_add(sp.denom.len())) as i32);
            }
            Format::BinarySI => {
                scale = 0;
                if exponent >= 0 && sp.denom.is_empty() {
                    // only handle positive binary numbers with the fast path
                    mantissa <<= exponent as u32;
                    // int32(float32(exponent)*3/10), exact for 10..60
                    let approx = ((exponent as f32) * 3.0 / 10.0) as i32;
                    precision = 15i32.wrapping_sub(sp.num.len() as i32).wrapping_sub(approx).wrapping_sub(1);
                } else {
                    precision = -1;
                }
            }
            Format::Empty => unreachable!("interpret never yields an empty format"),
        }

        if precision >= 0 {
            // if we have a denominator, shift the entire value to the left by the number of places in the denominator
            scale = scale.wrapping_sub(sp.denom.len() as i32);
            if scale >= -9 {
                let mut shifted = alloc::vec::Vec::with_capacity(sp.num.len() + sp.denom.len());
                shifted.extend_from_slice(sp.num);
                shifted.extend_from_slice(sp.denom);
                let value = go_parse_int64(&shifted).ok_or(ParseError::Numeric)?;
                if let Some(mut result) = int64_multiply(value, mantissa) {
                    if !sp.positive {
                        result = result.wrapping_neg();
                    }
                    // if the number is in canonical form, reuse the string
                    let reuse = match format {
                        Format::BinarySI => exponent % 10 == 0 && (value & 0x07 != 0),
                        _ => scale % 3 == 0 && !shifted.ends_with(b"000") && shifted[0] != b'0',
                    };
                    let cached = if reuse { Some(go_string_from_bytes(s)) } else { None };
                    return Ok(Quantity { amount: Amount::Int { value: result, scale }, format, cached });
                }
            }
        }

        let mut amount = inf_set_string(sp.value).ok_or(ParseError::Numeric)?;

        // So that no one but us has to think about suffixes, remove it.
        if base == 10 {
            amount.scale = amount.scale.wrapping_add(exponent.wrapping_neg());
        } else if base == 2 {
            amount.unscaled.coef.mul_pow2(exponent as u32);
        }

        // Cap at min/max bounds.
        let sign = amount.sign();
        if sign == -1 {
            amount.unscaled = amount.unscaled.abs();
        }

        // Round non-zero values up to the nano scale.
        if !amount.unscaled.is_zero() {
            amount = amount.round_up(9).map_err(ParseError::Panic)?;
        }

        // The max is just a simple cap.
        let max = max_int64_dec();
        if format == Format::BinarySI && amount.go_cmp(&max).map_err(ParseError::Panic)? == Ordering::Greater {
            amount = max;
        }
        if format == Format::BinarySI {
            let one = Dec::new(Big::from_i64(1), 0);
            let zero = Dec::new(Big::zero(), 0);
            if amount.go_cmp(&one).map_err(ParseError::Panic)? == Ordering::Less
                && amount.go_cmp(&zero).map_err(ParseError::Panic)? == Ordering::Greater
            {
                // This avoids rounding and hopefully confusion, too.
                format = Format::DecimalSI;
            }
        }
        if sign == -1 {
            amount.unscaled = amount.unscaled.negated();
        }

        Ok(Quantity { amount: Amount::Dec(amount), format, cached: None })
    }
}

/// Go keeps the original bytes; this crate stores the cache as a `String`.
/// Invalid UTF-8 can only reach the cache through `parse_bytes`, and only
/// bytes from the quantity alphabet do (all ASCII), so this never loses data.
fn go_string_from_bytes(s: &[u8]) -> String {
    String::from_utf8_lossy(s).into_owned()
}

// ---------------------------------------------------------------- canonical form

impl Amount {
    fn is_zero(&self) -> bool {
        match self {
            Amount::Int { value, .. } => *value == 0,
            Amount::Dec(d) => d.unscaled.is_zero(),
        }
    }

    fn sign(&self) -> i32 {
        match self {
            Amount::Int { value, .. } => value.signum() as i32,
            Amount::Dec(d) => d.sign(),
        }
    }

    /// `AsDec()`.
    pub(crate) fn as_dec(&self) -> Dec {
        match self {
            Amount::Int { value, scale } => Dec::new(Big::from_i64(*value), scale.wrapping_neg()),
            Amount::Dec(d) => d.clone(),
        }
    }

    /// `Quantity.CmpInt64(y)`.
    fn cmp_int64(&self, y: i64) -> Result<Ordering, GoPanic> {
        match self {
            Amount::Dec(d) => d.go_cmp(&Dec::new(Big::from_i64(y), 0)),
            Amount::Int { value, scale } => int64_amount_cmp(*value, *scale, y, 0),
        }
    }

    /// `AsScale(scale)`: (rounded away from zero, exact).
    fn as_scale(&self, s: i32) -> Result<(Amount, bool), GoPanic> {
        match self {
            Amount::Int { value, scale } => {
                if *scale >= s {
                    return Ok((self.clone(), true));
                }
                let (result, exact) = negative_scale_int64(*value, s.wrapping_sub(*scale));
                Ok((Amount::Int { value: result, scale: s }, exact))
            }
            Amount::Dec(d) => {
                let tmp = d.round_up(s.wrapping_neg())?;
                let exact = tmp.go_cmp(d)? == Ordering::Equal;
                Ok((Amount::Dec(tmp), exact))
            }
        }
    }

    /// `AsCanonicalBytes`: (mantissa digits, base-10 exponent).
    fn as_canonical_bytes(&self) -> (String, i32) {
        match self {
            Amount::Int { value, scale } => {
                let mut exponent = *scale;
                let (mut amount, times) = remove_int64_factors(*value, 10);
                exponent = exponent.wrapping_add(times);
                match exponent % 3 {
                    1 | -2 => match int64_multiply_scale(amount, 10) {
                        (a, true) => {
                            amount = a;
                            exponent = exponent.wrapping_sub(1);
                        }
                        _ => return dec_canonical_bytes(&self.as_dec()),
                    },
                    2 | -1 => match int64_multiply_scale(amount, 100) {
                        (a, true) => {
                            amount = a;
                            exponent = exponent.wrapping_sub(2);
                        }
                        _ => return dec_canonical_bytes(&self.as_dec()),
                    },
                    _ => {}
                }
                (itoa(amount), exponent)
            }
            Amount::Dec(d) => dec_canonical_bytes(d),
        }
    }

    /// `AsCanonicalBase1024Bytes`.
    fn as_canonical_base1024_bytes(&self) -> Result<(String, i32), Fault> {
        if let Amount::Int { value, scale } = self {
            if let (v, true) = int64_as_scaled_int64(*value, *scale, 0) {
                let (amount, exponent) = remove_int64_factors(v, 1024);
                return Ok((itoa(amount), exponent));
            }
        }
        let d = self.as_dec().round_up(0)?;
        let mut u = d.unscaled.materialize(MAX_DIGITS)?;
        let mut times: i32 = 0;
        while !u.is_zero() && u.coef.rem_small(1024) == 0 {
            u.coef.divrem_small(1024);
            times = times.wrapping_add(1);
        }
        let mut s = String::new();
        u.write_decimal(&mut s);
        Ok((s, times))
    }
}

/// `infDecAmount.AsCanonicalBytes`.
fn dec_canonical_bytes(d: &Dec) -> (String, i32) {
    let mut exponent = d.scale.wrapping_neg();
    let (mut amount, times) = d.unscaled.strip10();
    // removeBigIntFactors counts in an int32.
    exponent = exponent.wrapping_add(times as u32 as i32);
    while exponent % 3 != 0 {
        amount.mul_small(10);
        exponent = exponent.wrapping_sub(1);
    }
    let mut s = String::new();
    amount.write_decimal(&mut s);
    (s, exponent)
}

/// `int64Amount.AsScaledInt64`: Go's (value, ok).
fn int64_as_scaled_int64(value: i64, a_scale: i32, scale: i32) -> (i64, bool) {
    if a_scale < scale {
        let (result, _) = negative_scale_int64(value, scale.wrapping_sub(a_scale));
        return (result, true);
    }
    positive_scale_int64(value, a_scale.wrapping_sub(scale))
}

/// `int64Amount.Cmp`.
pub(crate) fn int64_amount_cmp(av: i64, ascale: i32, bv: i64, bscale: i32) -> Result<Ordering, GoPanic> {
    let mut a_value = av;
    let mut b_value = bv;
    if ascale == bscale {
        // compare only the unscaled portion
    } else if ascale > bscale {
        let (result, remainder, exact) = divide_by_scale_int64(bv, ascale.wrapping_sub(bscale))?;
        if !exact {
            let a = Dec::new(Big::from_i64(av), ascale.wrapping_neg());
            let b = Dec::new(Big::from_i64(bv), bscale.wrapping_neg());
            return a.go_cmp(&b);
        }
        if result == a_value {
            return Ok(match remainder.cmp(&0) {
                Ordering::Equal => Ordering::Equal,
                Ordering::Greater => Ordering::Less,
                Ordering::Less => Ordering::Greater,
            });
        }
        b_value = result;
    } else {
        let (result, remainder, exact) = divide_by_scale_int64(av, bscale.wrapping_sub(ascale))?;
        if !exact {
            let a = Dec::new(Big::from_i64(av), ascale.wrapping_neg());
            let b = Dec::new(Big::from_i64(bv), bscale.wrapping_neg());
            return a.go_cmp(&b);
        }
        if result == b_value {
            return Ok(remainder.cmp(&0));
        }
        a_value = result;
    }
    Ok(a_value.cmp(&b_value))
}

pub(crate) fn itoa(v: i64) -> String {
    let mut s = String::new();
    Big::from_i64(v).write_decimal(&mut s);
    s
}

/// `constructBytes(base, exponent, format)`; `None` is Go's `ok == false`,
/// which `CanonicalizeBytes` ignores (the suffix is then empty).
fn construct_suffix(base: i32, exponent: i32, format: Format) -> Option<String> {
    let s = match (format, base) {
        (Format::DecimalSI, 10) => match exponent {
            -9 => "n",
            -6 => "u",
            -3 => "m",
            0 => "",
            3 => "k",
            6 => "M",
            9 => "G",
            12 => "T",
            15 => "P",
            18 => "E",
            _ => return None,
        },
        (Format::DecimalSI, 2) => {
            if exponent == 0 {
                ""
            } else {
                return None;
            }
        }
        (Format::BinarySI, 2) => match exponent {
            10 => "Ki",
            20 => "Mi",
            30 => "Gi",
            40 => "Ti",
            50 => "Pi",
            60 => "Ei",
            _ => return None,
        },
        (Format::DecimalExponent, 10) => {
            if exponent == 0 {
                ""
            } else {
                let mut s = String::from("e");
                s.push_str(&itoa(i64::from(exponent)));
                return Some(s);
            }
        }
        _ => return None,
    };
    Some(String::from(s))
}

impl Quantity {
    /// `CanonicalizeBytes`: the canonical (number, suffix), ignoring the
    /// cached input string.
    pub fn try_canonicalize(&self) -> Result<(String, String), Fault> {
        if self.amount.is_zero() {
            return Ok((String::from("0"), String::new()));
        }
        let mut rounded: Option<Amount> = None;
        let mut format = self.format;
        match format {
            Format::DecimalExponent | Format::DecimalSI => {}
            Format::BinarySI => {
                if self.amount.cmp_int64(-1024)? == Ordering::Greater && self.amount.cmp_int64(1024)? == Ordering::Less
                {
                    format = Format::DecimalSI;
                } else {
                    let (r, exact) = self.amount.as_scale(0)?;
                    if !exact {
                        format = Format::DecimalSI;
                    } else {
                        rounded = Some(r);
                    }
                }
            }
            Format::Empty => format = Format::DecimalExponent,
        }
        match (format, rounded) {
            (Format::BinarySI, Some(r)) => {
                let (number, exponent) = r.as_canonical_base1024_bytes()?;
                let suffix = construct_suffix(2, exponent.wrapping_mul(10), format).unwrap_or_default();
                Ok((number, suffix))
            }
            _ => {
                let (number, exponent) = self.amount.as_canonical_bytes();
                let suffix = construct_suffix(10, exponent, format).unwrap_or_default();
                Ok((number, suffix))
            }
        }
    }

    /// The canonical form apimachinery computes (`CanonicalizeBytes`), never
    /// the cached input. Equal to [`Quantity::to_string`] unless the input was
    /// echoed back verbatim (see [`Quantity::is_cached`]).
    pub fn try_canonical(&self) -> Result<String, Fault> {
        let (mut n, s) = self.try_canonicalize()?;
        n.push_str(&s);
        Ok(n)
    }

    /// Infallible [`Quantity::try_canonical`] for values that came from
    /// [`Quantity::parse`] (it can only fail for values built through the
    /// arithmetic API with extreme scales).
    pub fn canonical(&self) -> String {
        self.try_canonical().unwrap_or_else(fault_text)
    }

    /// Go's `q.String()`: the cached input if the parser kept it, otherwise
    /// [`Quantity::canonical`].
    pub fn try_string(&self) -> Result<String, Fault> {
        match &self.cached {
            Some(s) => Ok(s.clone()),
            None => self.try_canonical(),
        }
    }

    /// True if `String()` echoes the original input instead of computing it.
    pub fn is_cached(&self) -> bool {
        self.cached.is_some()
    }

    /// `MarshalJSON`: the `String()` form in double quotes.
    pub fn to_json(&self) -> String {
        let mut out = String::from("\"");
        out.push_str(&self.to_string());
        out.push('"');
        out
    }
}

fn fault_text(f: Fault) -> String {
    match f {
        Fault::Panic(p) => {
            let mut s = String::from("<panic: ");
            s.push_str(&alloc::format!("{p}"));
            s.push('>');
            s
        }
        Fault::TooLarge => String::from("<value too large to format>"),
    }
}

impl fmt::Display for Quantity {
    /// `q.String()`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.try_string() {
            Ok(s) => f.write_str(&s),
            Err(e) => f.write_str(&fault_text(e)),
        }
    }
}

// ---------------------------------------------------------------- accessors

/// Internal representation, for tests and diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repr {
    /// `int64Amount`
    Int64,
    /// `inf.Dec`
    InfDec,
}

impl Quantity {
    /// The format (suffix family) the quantity remembers.
    pub fn format(&self) -> Format {
        self.format
    }

    /// Whether Go stores this value as `int64Amount` or `inf.Dec`.
    pub fn repr(&self) -> Repr {
        match self.amount {
            Amount::Int { .. } => Repr::Int64,
            Amount::Dec(_) => Repr::InfDec,
        }
    }

    /// `IsZero()`.
    pub fn is_zero(&self) -> bool {
        self.amount.is_zero()
    }

    /// -1, 0 or 1.
    pub fn sign(&self) -> i32 {
        self.amount.sign()
    }

    /// `q.AsDec().String()`, the exact decimal value at Go's internal scale
    /// (e.g. `0.100` for `100m`). Fails only if it needs more than
    /// [`crate::MAX_DIGITS`] characters.
    pub fn try_dec_string(&self) -> Result<String, Fault> {
        Ok(self.amount.as_dec().go_string(MAX_DIGITS)?)
    }

    /// The exact value as (negative, digits without trailing zeros, power of ten).
    /// `value = ±digits · 10^exp10`. Zero is `(false, "0", 0)`.
    pub fn decimal_parts(&self) -> (bool, String, i64) {
        let d = self.amount.as_dec();
        if d.unscaled.is_zero() {
            return (false, String::from("0"), 0);
        }
        let (core, tz) = d.unscaled.strip10();
        let mut s = String::new();
        core.abs().write_decimal(&mut s);
        let exp = tz as i128 - i128::from(d.scale);
        (d.unscaled.neg, s, exp.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64)
    }

    /// `AsInt64()`: the value as an int64 if the fast representation holds it
    /// exactly at scale 0.
    pub fn as_int64(&self) -> Option<i64> {
        match self.amount {
            Amount::Dec(_) => None,
            Amount::Int { value, scale } => {
                if scale == 0 {
                    return Some(value);
                }
                if scale < 0 {
                    return None;
                }
                match positive_scale_int64(value, scale) {
                    (v, true) => Some(v),
                    _ => None,
                }
            }
        }
    }

    /// `ScaledValue(scale)`: ceil(q / 10^scale) as Go computes it, including
    /// its int64 wrap-around on overflow (amd64 float conversion semantics).
    pub fn scaled_value(&self, scale: i32) -> i64 {
        match &self.amount {
            // Go ignores ok and returns whatever value came back.
            Amount::Int { value, scale: a_scale } => int64_as_scaled_int64(*value, *a_scale, scale).0,
            Amount::Dec(d) => {
                let new_scale = i64::from(scale.wrapping_neg());
                scaled_value(&d.unscaled, i64::from(d.scale), new_scale)
            }
        }
    }

    /// `Value()`: the value rounded up to an integer (see [`Quantity::scaled_value`]).
    pub fn value(&self) -> i64 {
        self.scaled_value(0)
    }

    /// `MilliValue()`: ceil(q · 1000) (see [`Quantity::scaled_value`]).
    pub fn milli_value(&self) -> i64 {
        self.scaled_value(-3)
    }

    /// `AsApproximateFloat64()`, bit for bit.
    pub fn as_approximate_f64(&self) -> f64 {
        let (base, exponent) = match &self.amount {
            Amount::Dec(d) => (big_to_f64(&d.unscaled), i64::from(d.scale.wrapping_neg())),
            Amount::Int { value, scale } => (*value as f64, i64::from(*scale)),
        };
        if exponent == 0 {
            return base;
        }
        base * go_pow10(exponent)
    }
}

/// `scaledValue(unscaled, scale, newScale)` from scale_int.go.
fn scaled_value(unscaled: &Big, scale: i64, new_scale: i64) -> i64 {
    let dif = scale - new_scale;
    if dif == 0 {
        return unscaled.go_int64();
    }
    if dif < 0 {
        return unscaled.go_int64().wrapping_mul(go_f64_to_i64_amd64(go_pow10(-dif)));
    }
    const LOG10_MAX_INT64: i64 = 19;
    let max = Big::from_i64(i64::MAX);
    if unscaled.cmp_big(&max) == Ordering::Less && dif < LOG10_MAX_INT64 {
        let divide = go_f64_to_i64_amd64(go_pow10(dif));
        let u = unscaled.go_int64();
        let result = u.wrapping_div(divide);
        let m = u.wrapping_rem(divide);
        if m != 0 {
            return result.wrapping_add(1);
        }
        return result;
    }
    let (q, inexact) = unscaled.div_pow10_floor(dif as u64);
    let r = q.go_int64();
    if inexact { r.wrapping_add(1) } else { r }
}

/// `big.NewFloat(0).SetInt(x).Float64()`: correctly rounded (nearest even).
fn big_to_f64(x: &Big) -> f64 {
    if x.is_zero() {
        return 0.0;
    }
    let mag = if x.digit_count() > 400 {
        f64::INFINITY
    } else {
        match x.materialize(400) {
            Ok(m) => nat_to_f64(&m.coef),
            Err(_) => f64::INFINITY,
        }
    };
    if x.neg { -mag } else { mag }
}

fn nat_to_f64(n: &Nat) -> f64 {
    if let Some(v) = n.to_u64() {
        return v as f64;
    }
    let limbs = n.to_base2_32();
    let top = *limbs.last().expect("non-zero");
    let bitlen = (limbs.len() as u32 - 1) * 32 + (32 - top.leading_zeros());
    // Top 64 bits plus a sticky bit for everything below them.
    let shift = bitlen - 64;
    let mut hi: u64 = 0;
    for i in 0..64u32 {
        let bit = shift + 63 - i;
        let b = (limbs[(bit / 32) as usize] >> (bit % 32)) & 1;
        hi = (hi << 1) | u64::from(b);
    }
    let mut sticky = false;
    for bit in 0..shift {
        if (limbs[(bit / 32) as usize] >> (bit % 32)) & 1 == 1 {
            sticky = true;
            break;
        }
    }
    let v = (hi | u64::from(sticky)) as f64;
    let mut out = v;
    let mut e = shift;
    while e > 0 {
        let step = e.min(512);
        out *= f64::from_bits(((1023 + step) as u64) << 52);
        e -= step;
    }
    out
}

// ---------------------------------------------------------------- comparison

impl Quantity {
    /// `Cmp(y)` exactly as apimachinery computes it, including the cases where
    /// Go panics (int32 scale wrap-around in `int64Amount.Cmp`) or truncates
    /// (wrap-around inside inf's `rescale`). Those need scales about 2^31 apart.
    pub fn apimachinery_cmp(&self, y: &Quantity) -> Result<Ordering, GoPanic> {
        match (&self.amount, &y.amount) {
            (Amount::Int { value: av, scale: asc }, Amount::Int { value: bv, scale: bsc }) => {
                int64_amount_cmp(*av, *asc, *bv, *bsc)
            }
            _ => self.amount.as_dec().go_cmp(&y.amount.as_dec()),
        }
    }

    /// Mathematically exact comparison of the values. Equals
    /// [`Quantity::apimachinery_cmp`] whenever the latter does not fail and
    /// the two scales are less than 2^31 apart.
    pub fn cmp_value(&self, y: &Quantity) -> Ordering {
        self.amount.as_dec().exact_cmp(&y.amount.as_dec())
    }

    /// `CmpInt64(y)`.
    pub fn cmp_int64(&self, y: i64) -> Result<Ordering, GoPanic> {
        self.amount.cmp_int64(y)
    }
}

impl PartialEq for Quantity {
    /// Value equality, like Go's `Equal` (format and cache are ignored).
    fn eq(&self, other: &Quantity) -> bool {
        self.cmp_value(other) == Ordering::Equal
    }
}

impl Eq for Quantity {}

impl PartialOrd for Quantity {
    fn partial_cmp(&self, other: &Quantity) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Quantity {
    fn cmp(&self, other: &Quantity) -> Ordering {
        self.cmp_value(other)
    }
}

// ---------------------------------------------------------------- arithmetic

fn ok((v, ok): (i64, bool)) -> Option<i64> {
    if ok { Some(v) } else { None }
}

/// `int64Amount.Add`: returns the new amount, or None (overflow, unchanged).
fn int64_amount_add(a: (i64, i32), b: (i64, i32)) -> Option<(i64, i32)> {
    let (av, asc) = a;
    let (bv, bsc) = b;
    if bv == 0 {
        return Some(a);
    }
    if av == 0 {
        return Some(b);
    }
    if asc == bsc {
        return Some((int64_add(av, bv)?, asc));
    }
    if asc > bsc {
        let c = ok(positive_scale_int64(av, asc.wrapping_sub(bsc)))?;
        let c = int64_add(c, bv)?;
        return Some((c, bsc));
    }
    let c = ok(positive_scale_int64(bv, bsc.wrapping_sub(asc)))?;
    let c = int64_add(av, c)?;
    Some((c, asc))
}

impl Quantity {
    fn to_dec_amount(&self) -> Dec {
        self.amount.as_dec()
    }

    /// `q.Add(y)`, returning the new value (Go mutates `q`).
    pub fn try_add(&self, y: &Quantity) -> Result<Quantity, Fault> {
        let mut q = self.clone();
        q.cached = None;
        if let (Amount::Int { value: qv, scale: qs }, Amount::Int { value: yv, scale: ys }) = (&q.amount, &y.amount) {
            if *qv == 0 {
                q.format = y.format;
            }
            if let Some((v, s)) = int64_amount_add((*qv, *qs), (*yv, *ys)) {
                q.amount = Amount::Int { value: v, scale: s };
                return Ok(q);
            }
        } else if q.is_zero() {
            q.format = y.format;
        }
        let d = q.to_dec_amount().add(&y.to_dec_amount(), false)?;
        q.amount = Amount::Dec(d);
        Ok(q)
    }

    /// `q.Sub(y)`, returning the new value.
    pub fn try_sub(&self, y: &Quantity) -> Result<Quantity, Fault> {
        let mut q = self.clone();
        q.cached = None;
        if q.is_zero() {
            q.format = y.format;
        }
        if let (Amount::Int { value: qv, scale: qs }, Amount::Int { value: yv, scale: ys }) = (&q.amount, &y.amount) {
            if let Some((v, s)) = int64_amount_add((*qv, *qs), (yv.wrapping_neg(), *ys)) {
                q.amount = Amount::Int { value: v, scale: s };
                return Ok(q);
            }
        }
        let d = q.to_dec_amount().add(&y.to_dec_amount(), true)?;
        q.amount = Amount::Dec(d);
        Ok(q)
    }

    /// `q.Mul(y)`: (new value, exact) where `exact` is Go's return value
    /// (the unscaled result fits in an int64).
    pub fn mul(&self, y: i64) -> (Quantity, bool) {
        let mut q = self.clone();
        q.cached = None;
        if let Amount::Int { value, scale } = q.amount {
            if let Some((v, s)) = int64_amount_mul(value, scale, y) {
                q.amount = Amount::Int { value: v, scale: s };
                return (q, true);
            }
        }
        let d = q.to_dec_amount();
        let u = d.unscaled.mul_i64(y);
        let fits = u.to_i64().is_some();
        q.amount = Amount::Dec(Dec::new(u, d.scale));
        (q, fits)
    }

    /// `q.Neg()`.
    pub fn neg(&self) -> Quantity {
        let mut q = self.clone();
        q.cached = None;
        q.amount = match &q.amount {
            Amount::Int { value, scale } => Amount::Int { value: value.wrapping_neg(), scale: *scale },
            Amount::Dec(d) => Amount::Dec(Dec::new(d.unscaled.clone().negated(), d.scale)),
        };
        q
    }

    /// `q.ToDec()`: same value and output, `inf.Dec` representation.
    pub fn to_dec(&self) -> Quantity {
        let mut q = self.clone();
        q.amount = Amount::Dec(self.amount.as_dec());
        q
    }

    /// `q.RoundUp(scale)`: (rounded value, exact).
    pub fn round_up(&self, scale: i32) -> Result<(Quantity, bool), GoPanic> {
        let mut q = self.clone();
        match &self.amount {
            Amount::Dec(_) => {
                q.cached = None;
                let (a, exact) = self.amount.as_scale(scale)?;
                q.amount = a;
                Ok((q, exact))
            }
            Amount::Int { scale: s, .. } => {
                if *s >= scale {
                    return Ok((q, true));
                }
                q.cached = None;
                let (a, exact) = self.amount.as_scale(scale)?;
                q.amount = a;
                Ok((q, exact))
            }
        }
    }
}

/// `int64Amount.Mul`.
fn int64_amount_mul(value: i64, scale: i32, b: i64) -> Option<(i64, i32)> {
    if value == 0 {
        return Some((value, scale));
    }
    if b == 0 {
        return Some((0, 0));
    }
    let c = int64_multiply(value, b)?;
    if scale > 0 {
        ok(positive_scale_int64(c, scale))?;
    } else if scale < 0 {
        // Go: `if _, ok = negativeScaleInt64(c, -a.scale); !ok { return false }`
        // where ok is the exactness flag.
        let (_, exact) = negative_scale_int64(c, scale.wrapping_neg());
        if !exact {
            return None;
        }
    }
    Some((c, scale))
}

// ---------------------------------------------------------------- constructors

impl Quantity {
    /// `NewQuantity(value, format)`.
    pub fn new(value: i64, format: Format) -> Quantity {
        Quantity { amount: Amount::Int { value, scale: 0 }, format, cached: None }
    }

    /// `NewMilliQuantity(value, format)`: value / 1000.
    pub fn new_milli(value: i64, format: Format) -> Quantity {
        Quantity { amount: Amount::Int { value, scale: -3 }, format, cached: None }
    }

    /// `NewScaledQuantity(value, scale)`: value · 10^scale, DecimalSI.
    pub fn new_scaled(value: i64, scale: i32) -> Quantity {
        Quantity { amount: Amount::Int { value, scale }, format: Format::DecimalSI, cached: None }
    }

    /// `SetScaled(value, scale)` keeping the format.
    pub fn set_scaled(&mut self, value: i64, scale: i32) {
        self.cached = None;
        self.amount = Amount::Int { value, scale };
    }

    /// Replace the format (Go lets callers assign `q.Format`).
    pub fn with_format(mut self, format: Format) -> Quantity {
        self.format = format;
        self
    }
}

// ---------------------------------------------------------------- JSON

impl Quantity {
    /// `UnmarshalJSON(raw)`: `raw` is the raw JSON token. `null` gives the zero
    /// quantity; one pair of surrounding double quotes is removed without
    /// unescaping; Unicode whitespace is trimmed (Go `strings.TrimSpace`).
    pub fn from_json(raw: &[u8]) -> Result<Quantity, ParseError> {
        if raw == b"null" {
            return Ok(Quantity::default());
        }
        let mut v = raw;
        let l = v.len();
        if l >= 2 && v[0] == b'"' && v[l - 1] == b'"' {
            v = &v[1..l - 1];
        }
        Quantity::parse_bytes(crate::trim::go_trim_space(v))
    }
}

impl core::str::FromStr for Quantity {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Quantity, ParseError> {
        Quantity::parse(s)
    }
}
