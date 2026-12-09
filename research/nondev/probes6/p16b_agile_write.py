# P16b: 엑셀 2010+이 쓰는 Agile 방식(AES-256, SHA-512 10만 회, HMAC 무결성)으로 명세만 보고 암호를 걸고 CFB에 담아, LibreOffice가 암호로 여는지.
import os, io, time, base64, hashlib, hmac, struct, subprocess, csv
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
def enc(key, iv, data): e = Cipher(algorithms.AES(key), modes.CBC(iv)).encryptor(); return e.update(data) + e.finalize()
pad = lambda b, n=16: b + bytes(-len(b) % n)
def agile(plain, pw, spin=100000):
    ksalt, psalt, secret, hkey, vin = os.urandom(16), os.urandom(16), os.urandom(32), os.urandom(64), os.urandom(16)
    t0 = time.perf_counter(); h = hashlib.sha512(psalt + pw.encode("utf-16-le")).digest()
    for i in range(spin): h = hashlib.sha512(struct.pack("<I", i) + h).digest()
    dt = time.perf_counter() - t0; kk = lambda blk: hashlib.sha512(h + bytes.fromhex(blk)).digest()[:32]
    pkg = struct.pack("<Q", len(plain)) + b"".join(enc(secret, hashlib.sha512(ksalt + struct.pack("<I", n)).digest()[:16], pad(plain[o:o + 4096]))
                                                   for n, o in enumerate(range(0, len(plain), 4096)))
    iv = lambda blk: hashlib.sha512(ksalt + bytes.fromhex(blk)).digest()[:16]
    hv = hmac.new(hkey, pkg, hashlib.sha512).digest(); b64 = lambda x: base64.b64encode(x).decode()
    xml = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\r\n<encryption xmlns="http://schemas.microsoft.com/office/2006/encryption" '
           'xmlns:p="http://schemas.microsoft.com/office/2006/keyEncryptor/password"><keyData saltSize="16" blockSize="16" keyBits="256" hashSize="64" '
           f'cipherAlgorithm="AES" cipherChaining="ChainingModeCBC" hashAlgorithm="SHA512" saltValue="{b64(ksalt)}"/>'
           f'<dataIntegrity encryptedHmacKey="{b64(enc(secret, iv("5fb2ad010cb9e1f6"), hkey))}" encryptedHmacValue="{b64(enc(secret, iv("a0677f02b22c8433"), hv))}"/>'
           '<keyEncryptors><keyEncryptor uri="http://schemas.microsoft.com/office/2006/keyEncryptor/password"><p:encryptedKey '
           f'spinCount="{spin}" saltSize="16" blockSize="16" keyBits="256" hashSize="64" cipherAlgorithm="AES" cipherChaining="ChainingModeCBC" hashAlgorithm="SHA512" saltValue="{b64(psalt)}" '
           f'encryptedVerifierHashInput="{b64(enc(kk("fea7d2763b4b9e79"), psalt, vin))}" encryptedVerifierHashValue="{b64(enc(kk("d7aa0f6d3061344e"), psalt, hashlib.sha512(vin).digest()))}" '
           f'encryptedKeyValue="{b64(enc(kk("146e0be7abacd0d6"), psalt, secret))}"/></keyEncryptor></keyEncryptors></encryption>')
    return struct.pack("<HHI", 4, 4, 0x40) + xml.encode(), pkg, dt
def cfb(info, pkg):  # 최소 CFB v3 쓰기: [0]FAT [1]디렉터리 [2]미니FAT [3..]미니 스트림 [..]패키지
    S, END, FREE, FATS = 512, 0xFFFFFFFE, 0xFFFFFFFF, 0xFFFFFFFD
    mini = pad(info, 64); nm = len(mini) // 64; ms = pad(mini, S); nms = len(ms) // S; pk = pad(pkg, S); npk = len(pk) // S
    fat = [FATS, END, END] + [3 + i + 1 if i < nms - 1 else END for i in range(nms)] + [3 + nms + i + 1 if i < npk - 1 else END for i in range(npk)]
    assert len(fat) <= 128; fat += [FREE] * (128 - len(fat))
    minifat = [i + 1 if i < nm - 1 else END for i in range(nm)] + [FREE] * (128 - nm)
    def de(name, typ, child, right, start, size):
        n = (name + "\0").encode("utf-16-le") if name else b""
        return n.ljust(64, b"\0") + struct.pack("<HBBIII", len(n), typ, 1, FREE, right, child) + bytes(16 + 4 + 16) + struct.pack("<IQ", start, size)
    d = de("Root Entry", 5, 1, FREE, 3 if nms else END, len(mini)) + de("EncryptionInfo", 2, FREE, 2, 0, len(info)) + de("EncryptedPackage", 2, FREE, FREE, 3 + nms, len(pkg)) + bytes(128)
    hdr = bytes.fromhex("d0cf11e0a1b11ae1") + bytes(16) + struct.pack("<HHHHH6xIIIIIIIII", 0x3E, 3, 0xFFFE, 9, 6, 0, 1, 1, 0, 4096, 2, 1, END, 0)
    hdr += struct.pack("<I", 0) + struct.pack("<108I", *[FREE] * 108)
    return hdr + struct.pack("<128I", *fat) + d + struct.pack("<128I", *minifat) + ms + pk
plain = open("plain.xlsx", "rb").read(); info, pkg, dt = agile(plain, "900101")
open("agile.xlsx", "wb").write(cfb(info, pkg)); print(f"Agile 키 늘이기 SHA-512 x100000: {dt*1e3:.0f} ms (CPython hashlib), 파일 {os.path.getsize('agile.xlsx')} B")
r = subprocess.run(["timeout", "120", "python3", __import__("os").path.join(__import__("os").path.dirname(__import__("os").path.abspath(__file__)), "lo_encrypt.py"), "dec", "agile.xlsx", "agile.csv", "900101"], capture_output=True, text=True); print("LibreOffice 암호로 열기:", r.stdout.strip() or r.stderr.strip()[-300:])
import openpyxl; ref = [[("" if c.value is None else str(c.value)) for c in r] for r in openpyxl.load_workbook("plain.xlsx").active.iter_rows()]
got = list(csv.reader(open("agile.csv", encoding="utf-8"))) if os.path.exists("agile.csv") else []
print("LibreOffice가 읽은 값 == 원본:", got == ref, f"({len(got)}행)")
r = subprocess.run(["timeout", "120", "python3", __import__("os").path.join(__import__("os").path.dirname(__import__("os").path.abspath(__file__)), "lo_encrypt.py"), "dec", "agile.xlsx", "agile_bad.csv", "000000"], capture_output=True, text=True); print("틀린 암호:", "열림" if os.path.exists("agile_bad.csv") else "거부")
