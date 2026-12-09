# Office oracle for lockkit, independent of the Rust code: an MS-CFB reader and
# MS-OFFCRYPTO Standard/Agile decryption written from the specs in Python
# (from research/nondev/probes6/p16_officecrypt.py), with `cryptography` for AES.
#   office_oracle.py facts DIR            one line per fixture in DIR/facts.tsv: recompute
#                                          scheme and plaintext SHA-256, compare
#   office_oracle.py open FILE PW OUT      decrypt FILE (any engine's output) to OUT
#   office_oracle.py lo FILE PW PLAIN      LibreOffice opens FILE with PW: cell values == PLAIN.xlsx,
#                                          and a wrong password is refused
import base64, csv, hashlib, hmac, io, os, re, struct, subprocess, sys, tempfile
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

def cfb_streams(b):
    ssz = 1 << struct.unpack_from("<H", b, 30)[0]; mss = 1 << struct.unpack_from("<H", b, 32)[0]
    nfat = struct.unpack_from("<I", b, 44)[0]; dir0 = struct.unpack_from("<I", b, 48)[0]; mcut = struct.unpack_from("<I", b, 56)[0]
    mfat0 = struct.unpack_from("<I", b, 60)[0]; dif0 = struct.unpack_from("<I", b, 68)[0]
    sec = lambda i: b[(i + 1) * ssz:(i + 2) * ssz]
    difat = list(struct.unpack_from("<109I", b, 76)); d = dif0
    while d < 0xFFFFFFFA: s = sec(d); difat += struct.unpack_from(f"<{ssz//4-1}I", s); d = struct.unpack_from("<I", s, ssz - 4)[0]
    fat = []
    for f in difat[:nfat]: fat += struct.unpack(f"<{ssz//4}I", sec(f))
    def chain(i, t, sz):
        out = bytearray(); seen = 0
        while i < 0xFFFFFFFA and seen <= len(t): out += sz(i); i = t[i]; seen += 1
        return bytes(out)
    dirs = chain(dir0, fat, sec); ents = []
    for o in range(0, len(dirs), 128):
        nl = struct.unpack_from("<H", dirs, o + 64)[0]; name = dirs[o:o + max(nl - 2, 0)].decode("utf-16-le")
        ents.append((name, dirs[o + 66], struct.unpack_from("<I", dirs, o + 116)[0], struct.unpack_from("<Q", dirs, o + 120)[0]))
    root = ents[0]; ministream = chain(root[2], fat, sec)
    mfat = list(struct.unpack(f"<{len(chain(mfat0, fat, sec))//4}I", chain(mfat0, fat, sec))) if mfat0 < 0xFFFFFFFA else []
    out = {}
    for name, typ, start, size in ents[1:]:
        if typ != 2: continue
        data = chain(start, mfat, lambda i: ministream[i * mss:(i + 1) * mss]) if size < mcut else chain(start, fat, sec)
        out[name] = data[:size]
    return out

def aes_dec(key, iv, data, mode="cbc"):
    m = modes.CBC(iv) if mode == "cbc" else modes.ECB(); d = Cipher(algorithms.AES(key), m).decryptor(); return d.update(data) + d.finalize()

def decrypt(blob, pw):
    st = cfb_streams(blob); info, pkg = st["EncryptionInfo"], st["EncryptedPackage"]; ver = struct.unpack("<HH", info[:4])
    size = struct.unpack("<Q", pkg[:8])[0]
    fix = lambda b, n: (b + b"\x36" * n)[:n]
    if ver == (4, 4):
        xml = info[8:].decode("utf-8"); a = lambda s, k: re.search(k + r'="([^"]*)"', s).group(1)
        kd = re.search(r"<keyData ([^>]*)/>", xml).group(1); pk = re.search(r"<p:encryptedKey ([^>]*)/>", xml).group(1)
        hn = lambda s: a(s, "hashAlgorithm").lower().replace("-", "")
        H = lambda n, x: hashlib.new(n, x).digest()
        spin = int(a(pk, "spinCount")); salt = base64.b64decode(a(pk, "saltValue")); kb = int(a(pk, "keyBits")) // 8
        h = H(hn(pk), salt + pw.encode("utf-16-le"))
        for i in range(spin): h = H(hn(pk), struct.pack("<I", i) + h)
        k = lambda blk: fix(H(hn(pk), h + bytes.fromhex(blk)), kb)
        vin = aes_dec(k("fea7d2763b4b9e79"), fix(salt, 16), base64.b64decode(a(pk, "encryptedVerifierHashInput")))[:len(salt)]
        vh = aes_dec(k("d7aa0f6d3061344e"), fix(salt, 16), base64.b64decode(a(pk, "encryptedVerifierHashValue")))
        if H(hn(pk), vin) != vh[:len(H(hn(pk), b""))]: return None, "Agile"
        dkb = int(a(kd, "keyBits")) // 8
        secret = aes_dec(k("146e0be7abacd0d6"), fix(salt, 16), base64.b64decode(a(pk, "encryptedKeyValue")))[:dkb]
        dsalt = base64.b64decode(a(kd, "saltValue")); out = bytearray()
        for n, off in enumerate(range(8, len(pkg), 4096)):
            seg = pkg[off:off + 4096]; seg = seg[:len(seg) // 16 * 16]
            out += aes_dec(secret, fix(H(hn(kd), dsalt + struct.pack("<I", n)), 16), seg)
        di = re.search(r"<dataIntegrity ([^>]*)/>", xml)
        if di:
            n = len(H(hn(kd), b""))
            hk = aes_dec(secret, fix(H(hn(kd), dsalt + bytes.fromhex("5fb2ad010cb9e1f6")), 16), base64.b64decode(a(di.group(1), "encryptedHmacKey")))[:n]
            hv = aes_dec(secret, fix(H(hn(kd), dsalt + bytes.fromhex("a0677f02b22c8433")), 16), base64.b64decode(a(di.group(1), "encryptedHmacValue")))[:n]
            if hmac.new(hk, pkg, hn(kd)).digest() != hv: return None, "Agile-hmac-mismatch"
        return bytes(out[:size]), f"Agile-{dkb*8}-{a(pk,'hashAlgorithm')}-{spin}"
    hl = struct.unpack_from("<I", info, 8)[0]; hdr = info[12:12 + hl]; kb = struct.unpack_from("<I", hdr, 16)[0] // 8; v = info[12 + hl:]
    salt = v[4:20]; h = hashlib.sha1(salt + pw.encode("utf-16-le")).digest()
    for i in range(50000): h = hashlib.sha1(struct.pack("<I", i) + h).digest()
    h = hashlib.sha1(h + struct.pack("<I", 0)).digest()
    x1 = hashlib.sha1(bytes((h[i] if i < 20 else 0) ^ 0x36 for i in range(64))).digest()
    x2 = hashlib.sha1(bytes((h[i] if i < 20 else 0) ^ 0x5c for i in range(64))).digest(); key = (x1 + x2)[:kb]
    ver_ = aes_dec(key, None, v[20:36], "ecb"); vh = aes_dec(key, None, v[40:72], "ecb")
    if hashlib.sha1(ver_).digest() != vh[:20]: return None, "Standard"
    out = aes_dec(key, None, pkg[8:8 + ((len(pkg) - 8) // 16) * 16], "ecb")
    return bytes(out[:size]), f"Standard-{kb*8}-SHA1-50000"

def lo_open(path, pw, csv_out):
    lo = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "nondev", "probes6", "lo_encrypt.py")
    if os.path.exists(csv_out): os.remove(csv_out)
    subprocess.run(["timeout", "180", sys.executable, lo, "dec", path, csv_out, pw], capture_output=True, text=True)
    return list(csv.reader(open(csv_out, encoding="utf-8"))) if os.path.exists(csv_out) else None

cmd = sys.argv[1]
if cmd == "facts":
    d = sys.argv[2]; bad = 0
    for line in open(os.path.join(d, "facts.tsv"), encoding="utf-8"):
        if line.startswith("#") or not line.strip(): continue
        name, pw, scheme, sha = line.rstrip("\n").split("\t")[:4]
        plain, got = decrypt(open(os.path.join(d, name), "rb").read(), pw)
        wrong, _ = decrypt(open(os.path.join(d, name), "rb").read(), pw + "x")
        ok = plain is not None and got == scheme and hashlib.sha256(plain).hexdigest() == sha and wrong is None
        bad += not ok
        print(f"office oracle: {name}: {'ok' if ok else 'MISMATCH'} ({got})")
    sys.exit(1 if bad else 0)
elif cmd == "open":
    plain, scheme = decrypt(open(sys.argv[2], "rb").read(), sys.argv[3])
    if plain is None: sys.exit(f"office oracle: {sys.argv[2]}: wrong password or HMAC mismatch ({scheme})")
    open(sys.argv[4], "wb").write(plain); print(f"office oracle: {sys.argv[2]}: {scheme}, {len(plain)} bytes")
elif cmd == "lo":
    import openpyxl
    path, pw, ref_path = sys.argv[2:5]
    ref = [[("" if c.value is None else str(c.value)) for c in r] for r in openpyxl.load_workbook(ref_path).active.iter_rows()]
    with tempfile.TemporaryDirectory() as t:
        good = lo_open(path, pw, os.path.join(t, "a.csv")); bad = lo_open(path, pw + "x", os.path.join(t, "b.csv"))
    ok = good == ref and bad is None
    print(f"office oracle: LibreOffice opens {os.path.basename(path)} with the password: {good == ref} ({len(good or [])} rows), wrong password refused: {bad is None}")
    sys.exit(0 if ok else 1)
