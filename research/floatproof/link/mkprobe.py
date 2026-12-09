#!/usr/bin/env python3
"""Build `zmij-probe`, the pinned zmij 1.0.23 source plus a test module.

The crate is fetched as crates.io published it (the cargo cache, or
static.crates.io) and must hash to PIN_SHA256. Every source file is copied
unchanged. One module, `probe`, is appended to the end of src/lib.rs; as a
child of the crate root it can call zmij's private items without changing
any of them. It exposes:

  * `to_decimal_f64/f32`: zmij's own `to_decimal`, called as `write` calls it;
  * `digits_f64/f32`: zmij's own `to_digits`, stored the way `write` stores it;
  * `render_f64/f32`: `probe_write`, a copy of zmij's `write` whose text is
    the original with exactly the EDITS below (each must match once), so the
    writer can be fed any `to_decimal` result;
  * `format_f64/f32`: zmij's unmodified `write`;
  * the exponent-shift and power-of-ten tables, `compute_dec_exp`,
    `compute_exp_shift`, and which SIMD/size configuration was compiled.

usage: mkprobe.py OUT_DIR       (prints the source SHA-256 and the edit list)
"""
import glob, hashlib, io, os, re, shutil, subprocess, sys, tarfile

NAME, VERSION = "zmij", "1.0.23"
PIN_SHA256 = "29666d0abbfad1e3dc4dcf6144730dd3a3ab225bbbdac83319345b1b44ccfc1b"
URL = f"https://static.crates.io/crates/{NAME}/{NAME}-{VERSION}.crate"

# (original text, replacement, why the replacement does not change what the
# writer does with a to_decimal result)
EDITS = [
    ("unsafe fn write<Float>(value: Float, mut buffer: *mut u8) -> *mut u8",
     "unsafe fn probe_write<Float>(value: Float, probe_dec: ToDecimalResult, mut buffer: *mut u8) -> *mut u8",
     "new name; the to_decimal result becomes a parameter"),
    ("to_decimal::<Float, Float::SigType>(bin_sig, 1, true, d)",
     "probe_dec",
     "subnormal branch: the caller passes to_decimal(bin_sig, 1, true)"),
    ("to_decimal::<Float, Float::SigType>(\n"
     "            bin_sig | Float::IMPLICIT_BIT,\n"
     "            bin_exp,\n"
     "            bin_sig != Float::SigType::from(0),\n"
     "            d,\n"
     "        )",
     "probe_dec",
     "normal branch: the caller passes to_decimal(bin_sig | IMPLICIT_BIT, bin_exp, bin_sig != 0)"),
]

PROBE = r'''
// ---------------------------------------------------------------------------
// Appended by research/floatproof/link/mkprobe.py; not part of zmij. Everything
// above this line is zmij 1.0.23's src/lib.rs byte for byte.
#[doc(hidden)]
#[allow(missing_docs, unused, clippy::all)]
pub mod probe {
    use super::*;

    /// zmij's `ToDecimalResult` with public fields.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Dec {
        pub sig: i64,
        pub exp: i32,
        pub last_digit: u8,
        pub has_last_digit: bool,
    }

    fn dec(r: ToDecimalResult) -> Dec {
        Dec { sig: r.sig, exp: r.exp, last_digit: r.last_digit, has_last_digit: r.has_last_digit }
    }

    fn result(d: Dec) -> ToDecimalResult {
        ToDecimalResult { sig: d.sig, exp: d.exp, last_digit: d.last_digit, has_last_digit: d.has_last_digit }
    }

    pub fn to_decimal_f64(bin_sig: u64, raw_exp: i64, regular: bool) -> Dec {
        dec(to_decimal::<f64, u64>(bin_sig, raw_exp, regular, &STATIC_DATA))
    }

    pub fn to_decimal_f32(bin_sig: u32, raw_exp: i64, regular: bool) -> Dec {
        dec(to_decimal::<f32, u32>(bin_sig, raw_exp, regular, &STATIC_DATA))
    }

    /// `to_digits` for f64, stored as `write` stores it.
    pub fn digits_f64(value: u64) -> ([u8; 16], usize) {
        let dig = <f64 as FloatTraits>::to_digits(value, &STATIC_DATA);
        let mut out = [0u8; 16];
        unsafe { out.as_mut_ptr().cast::<<f64 as FloatTraits>::DecDigitsType>().write_unaligned(dig.digits) };
        (out, dig.num_digits)
    }

    /// `to_digits` for f32, stored as `write` stores it.
    pub fn digits_f32(value: u64) -> ([u8; 8], usize) {
        let dig = <f32 as FloatTraits>::to_digits(value, &STATIC_DATA);
        let mut out = [0u8; 8];
        unsafe { out.as_mut_ptr().cast::<<f32 as FloatTraits>::DecDigitsType>().write_unaligned(dig.digits) };
        (out, dig.num_digits)
    }

    /// The writer fed a given to_decimal result; `bits` supplies the sign and
    /// the subnormal/zero tests. Writes into `out` (64 bytes, so a write past
    /// zmij's 24-byte buffer is visible) and returns the length.
    pub fn render_f64(bits: u64, d: Dec, out: &mut [u8; 64]) -> usize {
        unsafe {
            let p = out.as_mut_ptr();
            probe_write::<f64>(f64::from_bits(bits), result(d), p).offset_from(p) as usize
        }
    }

    pub fn render_f32(bits: u32, d: Dec, out: &mut [u8; 64]) -> usize {
        unsafe {
            let p = out.as_mut_ptr();
            probe_write::<f32>(f32::from_bits(bits), result(d), p).offset_from(p) as usize
        }
    }

    /// zmij's unmodified `write`.
    pub fn format_f64(x: f64, out: &mut [u8; 64]) -> usize {
        unsafe {
            let p = out.as_mut_ptr();
            write::<f64>(x, p).offset_from(p) as usize
        }
    }

    pub fn format_f32(x: f32, out: &mut [u8; 64]) -> usize {
        unsafe {
            let p = out.as_mut_ptr();
            write::<f32>(x, p).offset_from(p) as usize
        }
    }

    pub fn exp_shift_table(index: usize) -> Option<u8> {
        if ExpShiftTable::ENABLE { Some(STATIC_DATA.exp_shifts.data[index]) } else { None }
    }

    pub const EXTRA_SHIFT: usize = ExpShiftTable::EXTRA_SHIFT;

    /// `pow10_significands.get_unchecked(dec_exp)` (table or compressed).
    pub fn pow10(dec_exp: i32) -> (u64, u64) {
        let p = unsafe { STATIC_DATA.pow10_significands.get_unchecked(dec_exp) };
        (p.hi, p.lo)
    }

    pub fn dec_exp(bin_exp: i32, regular: bool) -> i32 {
        compute_dec_exp(bin_exp, regular)
    }

    pub fn exp_shift(bin_exp: i32, dec_exp: i32) -> u8 {
        compute_exp_shift(bin_exp, dec_exp)
    }

    /// The configuration this copy was compiled in.
    pub fn config() -> &'static str {
        if cfg!(all(target_arch = "x86_64", target_feature = "sse4.1", not(miri))) {
            if cfg!(opt_level = "s") { "x86_64 sse4.1, opt-level s" } else { "x86_64 sse4.1" }
        } else if cfg!(all(target_arch = "x86_64", target_feature = "sse2", not(miri))) {
            if cfg!(opt_level = "s") { "x86_64 sse2, opt-level s" } else { "x86_64 sse2" }
        } else if cfg!(all(target_arch = "aarch64", target_feature = "neon", not(miri))) {
            "aarch64 neon"
        } else if cfg!(opt_level = "s") {
            "portable, opt-level s"
        } else {
            "portable"
        }
    }

    /// The writer, edited from zmij's `write` by mkprobe.py (see EDITS there).
@@WRITE@@
}
'''

CARGO_TOML = f'''# Generated by research/floatproof/link/mkprobe.py from {NAME}-{VERSION}.crate
# (sha256 {PIN_SHA256}). Do not edit.
[package]
name = "zmij-probe"
version = "{VERSION}"
edition = "2021"
publish = false
license = "MIT"
build = "build.rs"

[lib]
name = "zmij_probe"
path = "src/lib.rs"

[features]
no-panic = []

[workspace]
'''


def fetch():
    home = os.environ.get("CARGO_HOME", os.path.expanduser("~/.cargo"))
    for p in glob.glob(os.path.join(home, "registry", "cache", "*", f"{NAME}-{VERSION}.crate")):
        data = open(p, "rb").read()
        if hashlib.sha256(data).hexdigest() == PIN_SHA256:
            return data, p
    try:
        data = subprocess.run(["curl", "-sSfL", URL], capture_output=True, check=True).stdout
    except (OSError, subprocess.CalledProcessError) as e:
        sys.exit(f"UNVERIFIED: {NAME}-{VERSION}.crate is not in the cargo cache and {URL} failed ({e})")
    return data, URL


def matching_brace(text, start):
    """Index just past the brace block that opens at text[start] == '{'."""
    depth, i = 0, start
    while i < len(text):
        c = text[i]
        if text.startswith("//", i):
            i = text.index("\n", i)
            continue
        if c == "'" and re.match(r"'(\\.|[^\\'])'", text[i:i + 4]):
            i += text.index("'", i + 2 if text[i + 1] == "\\" else i + 1) - i + 1
            continue
        if c == '"':
            j = i + 1
            while text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            i = j + 1
            continue
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    raise ValueError("unbalanced braces")


def main():
    out = sys.argv[1]
    data, src = fetch()
    digest = hashlib.sha256(data).hexdigest()
    if digest != PIN_SHA256:
        sys.exit(f"DRIFT: {src} has sha256 {digest}, pinned {PIN_SHA256}")
    files = {}
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
        for m in tar.getmembers():
            if m.isfile():
                files[m.name.split("/", 1)[1]] = tar.extractfile(m).read()
    lib = files["src/lib.rs"].decode()
    sig = "unsafe fn write<Float>(value: Float, mut buffer: *mut u8) -> *mut u8"
    if lib.count(sig) != 1:
        sys.exit("DRIFT: write() signature not found exactly once")
    a = lib.rindex("\n#[cfg_attr(feature = \"no-panic\", no_panic)]\n", 0, lib.index(sig)) + 1
    b = matching_brace(lib, lib.index("{", lib.index(sig)))
    body = lib[a:b]
    for old, new, why in EDITS:
        n = body.count(old)
        if n != 1:
            sys.exit(f"DRIFT: edit target occurs {n} times: {old!r}")
        body = body.replace(old, new)
    indented = "\n".join(("    " + l if l else l) for l in body.split("\n"))
    shutil.rmtree(out, ignore_errors=True)
    for name, content in files.items():
        if name.startswith(("src/", "build.rs", "LICENSE")):
            path = os.path.join(out, name)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            open(path, "wb").write(content)
    with open(os.path.join(out, "src", "lib.rs"), "a") as f:
        f.write(PROBE.replace("@@WRITE@@", indented))
    open(os.path.join(out, "Cargo.toml"), "w").write(CARGO_TOML)
    print(f"zmij-probe: {NAME}-{VERSION}.crate sha256 {digest} ({src}); src/lib.rs unchanged "
          f"({len(files['src/lib.rs'])} bytes) + probe module; write() -> probe_write() with {len(EDITS)} edits:")
    for old, new, why in EDITS:
        print(f"  {old.split(chr(10))[0]}{' ...' if chr(10) in old else ''}  ->  {new.split('(')[0] if new.startswith('unsafe') else new}   ({why})")


if __name__ == "__main__":
    main()
