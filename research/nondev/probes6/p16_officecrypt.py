# P16: 암호 걸린 엑셀 — LibreOffice가 건 파일을 명세(MS-CFB, MS-OFFCRYPTO)만 보고 짠 독립 구현으로 연다(암호는 아는 것). 병목: 키 늘이기 해시 반복.
import sys, io, time, base64, hashlib, struct, re, openpyxl
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
def cfb_streams(b):  # MS-CFB 최소 판독기: 섹터 체인, 디렉터리, 미니 스트림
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
    size = struct.unpack("<Q", pkg[:8])[0]; t0 = time.perf_counter()
    if ver[1] == 4:  # Agile(XML 기술자)
        xml = info[8:].decode("utf-8"); a = lambda s, k: re.search(k + r'="([^"]*)"', s).group(1)
        kd = re.search(r"<keyData ([^>]*)/>", xml).group(1); pk = re.search(r"<p:encryptedKey ([^>]*)/>", xml).group(1)
        H = getattr(hashlib, a(pk, "hashAlgorithm").lower().replace("-", "")); spin = int(a(pk, "spinCount")); salt = base64.b64decode(a(pk, "saltValue")); kb = int(a(pk, "keyBits")) // 8
        h = H(salt + pw.encode("utf-16-le")).digest()
        for i in range(spin): h = H(struct.pack("<I", i) + h).digest()
        kek = H(h + bytes.fromhex("146e0be7abacd0d6")).digest()[:kb]
        secret = aes_dec(kek, salt, base64.b64decode(a(pk, "encryptedKeyValue")))[:kb]
        dsalt = base64.b64decode(a(kd, "saltValue")); HD = getattr(hashlib, a(kd, "hashAlgorithm").lower().replace("-", "")); out = bytearray()
        for n, off in enumerate(range(8, len(pkg), 4096)): out += aes_dec(secret, HD(dsalt + struct.pack("<I", n)).digest()[:16], pkg[off:off + 4096])
        kind = f"Agile {a(kd,'cipherAlgorithm')}-{int(a(kd,'keyBits'))} {a(pk,'hashAlgorithm')} spin={spin}"
    else:  # Standard(이진 기술자, AES-ECB, SHA-1 5만 회)
        hl = struct.unpack_from("<I", info, 8)[0]; hdr = info[12:12 + hl]; kb = struct.unpack_from("<I", hdr, 16)[0] // 8; v = info[12 + hl:]
        salt = v[4:20]; h = hashlib.sha1(salt + pw.encode("utf-16-le")).digest(); spin = 50000
        for i in range(spin): h = hashlib.sha1(struct.pack("<I", i) + h).digest()
        h = hashlib.sha1(h + struct.pack("<I", 0)).digest()
        x1 = hashlib.sha1(bytes((h[i] if i < 20 else 0) ^ 0x36 for i in range(64))).digest()
        x2 = hashlib.sha1(bytes((h[i] if i < 20 else 0) ^ 0x5c for i in range(64))).digest(); key = (x1 + x2)[:kb]
        out = aes_dec(key, None, pkg[8:8 + ((len(pkg) - 8) // 16) * 16], "ecb"); kind = f"Standard AES-{kb*8} SHA-1 spin={spin}"
    return bytes(out[:size]), kind, time.perf_counter() - t0
blob = open("locked.xlsx", "rb").read()
plain, kind, dt = decrypt(blob, "900101")
print(f"암호 방식: {kind}; 키 만들기+해제 {dt*1e3:.0f} ms (CPython hashlib)")
ws = openpyxl.load_workbook(io.BytesIO(plain)).active; ref = openpyxl.load_workbook("plain.xlsx").active
same = [[c.value for c in r] for r in ws.iter_rows()] == [[c.value for c in r] for r in ref.iter_rows()]
print(f"독립 구현으로 푼 파일 → openpyxl로 열림, 시트 '{ws.title}', 셀 {ws.max_row}x{ws.max_column}, 원본 값과 같음: {same}")
bad, _, _ = decrypt(blob, "000000"); print("틀린 암호로 푼 머리 바이트가 zip(PK)인가:", bad[:2] == b"PK")
