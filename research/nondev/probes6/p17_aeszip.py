# P17: AES 암호 zip(WinZip AE-1/AE-2) — 윈도우 탐색기·맥 기본 압축 풀기·파이썬 zipfile이 못 여는 형식. libarchive 시험 파일(7-Zip·WinZip이 만든 것)을
# 명세만 보고 짠 구현으로 푼다(암호는 시험 코드에 적힌 "password"). 사용: p17_aeszip.py fx폴더
import sys, os, io, struct, zlib, hashlib, hmac, binascii, zipfile, time
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
def uudecode(path):
    out = bytearray()
    for ln in open(path, "rb").read().splitlines()[1:]:
        if ln.startswith(b"end") or not ln.strip(): continue
        try: out += binascii.a2b_uu(ln)
        except binascii.Error: n = (ln[0] - 32) & 63; out += binascii.a2b_uu(ln[:1 + (n * 4 + 2) // 3])
    return bytes(out)
def ctr_le(key, data):  # WinZip AES: 카운터는 1부터, 리틀 엔디언 16바이트
    ecb = Cipher(algorithms.AES(key), modes.ECB()).encryptor(); ks = ecb.update(b"".join(struct.pack("<QQ", i + 1, 0) for i in range((len(data) + 15) // 16)))
    return bytes(a ^ b for a, b in zip(data, ks))
def entries(z, pw):
    o = 0
    while z[o:o + 4] == b"PK\x03\x04":
        ver, flag, meth, t, d, crc, csz, usz, nl, xl = struct.unpack_from("<HHHHHIIIHH", z, o + 4)
        name = z[o + 30:o + 30 + nl].decode(); ex = z[o + 30 + nl:o + 30 + nl + xl]; data0 = o + 30 + nl + xl
        if flag & 8:  # 크기가 뒤에(데이터 설명자) → 중앙 디렉터리에서 찾는다
            c = z.rfind(b"PK\x01\x02" + z[o + 4:o + 6]); csz = struct.unpack_from("<I", z, z.find(b"PK\x01\x02") + 20)[0]; usz = struct.unpack_from("<I", z, z.find(b"PK\x01\x02") + 24)[0]
        body = z[data0:data0 + csz]; info = {"name": name, "method": meth}
        if meth == 99:
            e = 0
            while e < len(ex):
                hid, hl = struct.unpack_from("<HH", ex, e)
                if hid == 0x9901: aever, vend, strength, real = struct.unpack_from("<H2sBH", ex, e + 4)
                e += 4 + hl
            kl = {1: 16, 2: 24, 3: 32}[strength]; sl = kl // 2; salt, pv, enc, mac = body[:sl], body[sl:sl + 2], body[sl + 2:-10], body[-10:]
            t0 = time.perf_counter(); dk = hashlib.pbkdf2_hmac("sha1", pw.encode(), salt, 1000, 2 * kl + 2); dt = time.perf_counter() - t0
            ok_pv = dk[2 * kl:] == pv; ok_mac = hmac.new(dk[kl:2 * kl], enc, hashlib.sha1).digest()[:10] == mac
            if not ok_pv: info.update(verifier_ok=False, hmac_ok=ok_mac); yield info; break  # 2바이트 검증값이 틀리면 풀지 않는다
            raw = ctr_le(dk[:kl], enc); plain = zlib.decompress(raw, -15) if real == 8 else raw
            info.update(ae=f"AE-{aever}", aes=kl * 8, verifier_ok=ok_pv, hmac_ok=ok_mac, size=len(plain), size_ok=len(plain) == usz,
                        crc_ok=(crc == 0 and aever == 2) or zlib.crc32(plain) == crc, kdf_ms=round(dt * 1e3, 2), head=plain[:24])
        yield info; o = data0 + csz + (16 if flag & 8 and z[data0 + csz:data0 + csz + 4] == b"PK\x07\x08" else 12 if flag & 8 else 0)
fx = sys.argv[1]
for f in sorted(os.listdir(fx)):
    z = uudecode(os.path.join(fx, f))
    try: zipfile.ZipFile(io.BytesIO(z)).read(zipfile.ZipFile(io.BytesIO(z)).namelist()[0], pwd=b"password"); std = "열림"
    except Exception as e: std = f"못 엶({type(e).__name__}: {str(e)[:40]})"
    print(f"{f}: 파이썬 zipfile {std}")
    for i in entries(z, "password"): print("   ", i)
    for i in entries(z, "wrong"): print("    틀린 암호 → 검증값", i.get("verifier_ok"), "HMAC", i.get("hmac_ok")); break
