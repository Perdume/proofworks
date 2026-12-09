# Zip oracle for lockkit, independent of the Rust code: WinZip AES (AE-1/AE-2) from
# the spec in Python (research/nondev/probes6/p17_aeszip.py) with hashlib's PBKDF2,
# hmac and `cryptography`'s AES; ZipCrypto through Python's zipfile.
#   zip_oracle.py facts DIR    recompute DIR/facts.tsv (entry sizes, SHA-256) and compare
#   zip_oracle.py check DIR    every *.zip in DIR (written by `cargo test`, LOCKKIT_DUMP):
#                              open each AES entry with the password in <zip>.pw, check the
#                              verifier, HMAC, size and that it equals <zip>.<entry>.plain;
#                              a wrong password must fail at the verifier or the HMAC
import hashlib, hmac, os, struct, sys, zipfile, zlib
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

def ctr_le(key, data):
    ecb = Cipher(algorithms.AES(key), modes.ECB()).encryptor()
    ks = ecb.update(b"".join(struct.pack("<QQ", i + 1, 0) for i in range((len(data) + 15) // 16)))
    return bytes(a ^ b for a, b in zip(data, ks))

def central(z):
    e = z.rfind(b"PK\x05\x06"); n, size, off = struct.unpack_from("<HII", z, e + 10)
    o = off
    for _ in range(n):
        f = struct.unpack_from("<IHHHHHHIIIHHHHHII", z, o)
        flag, meth, crc, csz, usz, nl, xl, cl, lho = f[3], f[4], f[7], f[8], f[9], f[10], f[11], f[12], f[16]
        name = z[o + 46:o + 46 + nl]; extra = z[o + 46 + nl:o + 46 + nl + xl]
        lnl, lxl = struct.unpack_from("<HH", z, lho + 26)
        data = z[lho + 30 + lnl + lxl:lho + 30 + lnl + lxl + csz]
        yield name.decode("utf-8", "replace"), flag, meth, crc, usz, extra, data
        o += 46 + nl + xl + cl

def aes_open(extra, data, pw):
    e = 0
    while e < len(extra):
        hid, hl = struct.unpack_from("<HH", extra, e)
        if hid == 0x9901: aever, vend, strength, real = struct.unpack_from("<H2sBH", extra, e + 4)
        e += 4 + hl
    kl = {1: 16, 2: 24, 3: 32}[strength]; sl = kl // 2
    salt, pv, enc, mac = data[:sl], data[sl:sl + 2], data[sl + 2:-10], data[-10:]
    dk = hashlib.pbkdf2_hmac("sha1", pw, salt, 1000, 2 * kl + 2)
    if dk[2 * kl:] != pv: return None, "verifier"
    if hmac.new(dk[kl:2 * kl], enc, hashlib.sha1).digest()[:10] != mac: return None, "hmac"
    raw = ctr_le(dk[:kl], enc)
    return (zlib.decompress(raw, -15) if real == 8 else raw), f"AE-{aever} AES-{kl*8} method {real}"

def open_entry(z, name, pw):
    for n, flag, meth, crc, usz, extra, data in central(z):
        if n != name: continue
        if meth == 99:
            plain, how = aes_open(extra, data, pw)
        else:
            plain = zipfile.ZipFile(__import__("io").BytesIO(z)).read(name, pwd=pw); how = f"ZipCrypto method {meth}"
        if plain is not None and (len(plain) != usz or (crc and zlib.crc32(plain) != crc)): return None, "size or CRC"
        return plain, how

cmd, d = sys.argv[1], sys.argv[2]
bad = 0
if cmd == "facts":
    for line in open(os.path.join(d, "facts.tsv"), encoding="utf-8"):
        if line.startswith("#") or not line.strip(): continue
        f, name, pw, size, sha = line.rstrip("\n").split("\t")[:5]
        z = open(os.path.join(d, f), "rb").read()
        plain, how = open_entry(z, name, pw.encode())
        ok = plain is not None and len(plain) == int(size) and hashlib.sha256(plain).hexdigest() == sha
        if "ZipCrypto" not in how:
            ok = ok and open_entry(z, name, b"wrong")[0] is None
        bad += not ok
        print(f"zip oracle: {f} {name}: {'ok' if ok else 'MISMATCH'} ({how}, {len(plain or b'')} bytes)")
elif cmd == "check":
    n = 0
    for f in sorted(os.listdir(d)):
        if not f.endswith(".zip"): continue
        z = open(os.path.join(d, f), "rb").read(); pw = open(os.path.join(d, f + ".pw"), "rb").read()
        for name, flag, meth, crc, usz, extra, data in central(z):
            plain, how = aes_open(extra, data, pw)
            want = open(os.path.join(d, f"{f}." + name.replace("/", "%2F") + ".plain"), "rb").read()
            wrong, why = aes_open(extra, data, pw + b"x")
            ok = plain == want and wrong is None and flag & 1 and crc == 0
            bad += not ok; n += 1
            if not ok: print(f"zip oracle: {f} {name}: MISMATCH ({how}; wrong password -> {why})")
    print(f"zip oracle: {n} AES entries written by lockkit opened by the Python implementation (verifier, HMAC-SHA1, AES-CTR, inflate), wrong password refused: {'ok' if not bad else 'FAILED'}")
sys.exit(1 if bad else 0)
