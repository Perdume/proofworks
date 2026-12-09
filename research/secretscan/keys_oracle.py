#!/usr/bin/env python3
"""Live private-key oracle for secretscan (part of `make verify-full`).

    python3 -I research/secretscan/keys_oracle.py target/release/secretscan

Fresh keys are made with pyca/cryptography (OpenSSL) in a temporary directory,
written in every PEM / OpenSSH container it can produce, and given to
`secretscan scan`. Nothing is committed: the keys exist only for the run.

Expected verdicts come from the library, not from secretscan's own rules:

  * an RSA or DSA key that cryptography writes is consistent, so the math
    checks (n = p*q, CRT exponents, y = g^x mod p) must say valid;
  * an RSA key with one CRT field changed is one that cryptography refuses to
    load (OpenSSL's RSA key check), and secretscan must say invalid;
  * a DSA key with x changed has y != g^x mod p (CPython pow), so invalid;
  * EC, Ed25519/Ed448, X25519/X448 keys cannot be tied to their public half
    without curve arithmetic, and encrypted keys cannot be opened: those
    must be found and reported unverifiable, never valid or invalid;
  * a key with its END line cut off is unverifiable (truncated).
"""

import base64
import os
import subprocess
import sys
import tempfile

try:
    import cryptography
    from cryptography.exceptions import UnsupportedAlgorithm
    from cryptography.hazmat.primitives import serialization as ser
    from cryptography.hazmat.primitives.asymmetric import dsa, ec, ed448, ed25519, rsa, x448, x25519
except ImportError:
    print("UNVERIFIED: python package cryptography is not installed", file=sys.stderr)
    sys.exit(2)

PEM = ser.Encoding.PEM
TRAD, PKCS8, SSH = ser.PrivateFormat.TraditionalOpenSSL, ser.PrivateFormat.PKCS8, ser.PrivateFormat.OpenSSH
NONE = ser.NoEncryption()
PASS = ser.BestAvailableEncryption(b"correct horse battery staple")


def der_len(n):
    if n < 0x80:
        return bytes([n])
    b = n.to_bytes((n.bit_length() + 7) // 8, "big")
    return bytes([0x80 | len(b)]) + b


def der_int(x):
    b = x.to_bytes(x.bit_length() // 8 + 1, "big")
    while len(b) > 1 and b[0] == 0 and b[1] < 0x80:
        b = b[1:]
    return b"\x02" + der_len(len(b)) + b


def der_seq(items):
    c = b"".join(items)
    return b"\x30" + der_len(len(c)) + c


def pem(label, der):
    b = base64.b64encode(der).decode()
    lines = [b[i:i + 64] for i in range(0, len(b), 64)]
    return f"-----BEGIN {label}-----\n" + "\n".join(lines) + f"\n-----END {label}-----\n"


SKIPPED = []


def ssh_encrypted(out, name, k):
    # OpenSSH's bcrypt KDF needs the optional bcrypt package
    try:
        out.append((f"{name}-openssh-encrypted", k.private_bytes(PEM, SSH, PASS), "unverifiable"))
    except UnsupportedAlgorithm:
        SKIPPED.append(f"{name}-openssh-encrypted (no bcrypt module)")


def cases():
    out = []
    for bits in (1024, 2048, 3072):
        k = rsa.generate_private_key(public_exponent=65537, key_size=bits)
        out.append((f"rsa{bits}-pkcs1", k.private_bytes(PEM, TRAD, NONE), "valid"))
        out.append((f"rsa{bits}-pkcs8", k.private_bytes(PEM, PKCS8, NONE), "valid"))
        out.append((f"rsa{bits}-openssh", k.private_bytes(PEM, SSH, NONE), "valid"))
        out.append((f"rsa{bits}-pkcs8-encrypted", k.private_bytes(PEM, PKCS8, PASS), "unverifiable"))
        out.append((f"rsa{bits}-pkcs1-encrypted", k.private_bytes(PEM, TRAD, PASS), "unverifiable"))
        ssh_encrypted(out, f"rsa{bits}", k)
        n = k.private_numbers()
        fields = [n.public_numbers.n, n.public_numbers.e, n.d, n.p, n.q, n.dmp1, n.dmq1, n.iqmp]
        for i, name in ((2, "d"), (5, "dp"), (6, "dq"), (7, "qinv"), (3, "p")):
            f = list(fields)
            f[i] += 2
            der = der_seq([der_int(0)] + [der_int(x) for x in f])
            try:
                ser.load_der_private_key(der, None)
                want = "valid"
            except ValueError:
                want = "invalid"
            out.append((f"rsa{bits}-pkcs1-bad-{name}", pem("RSA PRIVATE KEY", der).encode(), want))
    for bits in (1024, 2048):
        k = dsa.generate_private_key(key_size=bits)
        out.append((f"dsa{bits}-trad", k.private_bytes(PEM, TRAD, NONE), "valid"))
        out.append((f"dsa{bits}-pkcs8", k.private_bytes(PEM, PKCS8, NONE), "unverifiable"))
        n = k.private_numbers()
        pn = n.public_numbers.parameter_numbers
        x = n.x + 1
        der = der_seq([der_int(0), der_int(pn.p), der_int(pn.q), der_int(pn.g), der_int(n.public_numbers.y), der_int(x)])
        want = "valid" if pow(pn.g, x, pn.p) == n.public_numbers.y else "invalid"
        out.append((f"dsa{bits}-trad-bad-x", pem("DSA PRIVATE KEY", der).encode(), want))
    for curve in (ec.SECP256R1(), ec.SECP384R1(), ec.SECP521R1()):
        k = ec.generate_private_key(curve)
        out.append((f"ec-{curve.name}-sec1", k.private_bytes(PEM, TRAD, NONE), "unverifiable"))
        out.append((f"ec-{curve.name}-pkcs8", k.private_bytes(PEM, PKCS8, NONE), "unverifiable"))
        out.append((f"ec-{curve.name}-openssh", k.private_bytes(PEM, SSH, NONE), "unverifiable"))
    for name, mod in (("ed25519", ed25519.Ed25519PrivateKey), ("ed448", ed448.Ed448PrivateKey),
                      ("x25519", x25519.X25519PrivateKey), ("x448", x448.X448PrivateKey)):
        k = mod.generate()
        out.append((f"{name}-pkcs8", k.private_bytes(PEM, PKCS8, NONE), "unverifiable"))
        if name == "ed25519":
            out.append((f"{name}-openssh", k.private_bytes(PEM, SSH, NONE), "unverifiable"))
            ssh_encrypted(out, name, k)
    k = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    cut = k.private_bytes(PEM, PKCS8, NONE).decode().split("-----END")[0]
    out.append(("rsa2048-pkcs8-no-end", cut.encode(), "unverifiable"))
    return out


def main():
    if len(sys.argv) != 2:
        print(__doc__.strip().splitlines()[2].strip(), file=sys.stderr)
        sys.exit(2)
    exe = os.path.abspath(sys.argv[1])
    bad = 0
    tally = {}
    cs = cases()
    with tempfile.TemporaryDirectory() as d:
        for name, data, want in cs:
            path = os.path.join(d, name + ".txt")
            with open(path, "wb") as f:
                f.write(b"log line before\nconfig:\n" + data + b"\nafter\n")
            r = subprocess.run([exe, "scan", path], capture_output=True, text=True)
            rows = [l.split("\t") for l in r.stdout.splitlines() if l]
            keys = [x for x in rows if x[2] == "private_key"]
            got = keys[0][3] if len(keys) == 1 else f"{len(keys)} findings"
            if data.decode() in r.stdout or (data.decode().splitlines()[1] in r.stdout):
                got = "printed key material"
            tally[want] = tally.get(want, 0) + 1
            if got != want:
                bad += 1
                print(f"MISMATCH {name}: want {want}, got {got} ({keys[0][4] if keys else ''})")
    summary = ", ".join(f"{v} {k}" for k, v in sorted(tally.items()))
    skipped = f"; skipped {', '.join(SKIPPED)}" if SKIPPED else ""
    print(f"keys oracle: {len(cs)} fresh keys from cryptography {cryptography.__version__} ({summary}): {bad} mismatches{skipped}")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
