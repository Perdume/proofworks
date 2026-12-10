# Office "Agile" encryption (AES-256-CBC, SHA-512 x spin, HMAC-SHA512), as in MS-OFFCRYPTO 2.3.4.10-15:
# the probe P16b's function (research/nondev/probes6/p16b_agile_write.py) made importable,
# plus a minimal .xlsx writer. Used by gate.py to make encrypted workbooks whose compound
# file cfbkit writes ("R6-02 병합 전엔 P16b 방식").
import base64, hashlib, hmac, io, os, struct, zipfile
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes


def _enc(key, iv, data):
    e = Cipher(algorithms.AES(key), modes.CBC(iv)).encryptor(); return e.update(data) + e.finalize()


def _pad(b, n=16):
    return b + bytes(-len(b) % n)


def agile(plain, pw, spin=100000):
    """Returns (EncryptionInfo, EncryptedPackage) stream bytes."""
    ksalt, psalt, secret, hkey, vin = os.urandom(16), os.urandom(16), os.urandom(32), os.urandom(64), os.urandom(16)
    h = hashlib.sha512(psalt + pw.encode("utf-16-le")).digest()
    for i in range(spin):
        h = hashlib.sha512(struct.pack("<I", i) + h).digest()
    kk = lambda blk: hashlib.sha512(h + bytes.fromhex(blk)).digest()[:32]
    pkg = struct.pack("<Q", len(plain)) + b"".join(
        _enc(secret, hashlib.sha512(ksalt + struct.pack("<I", n)).digest()[:16], _pad(plain[o:o + 4096]))
        for n, o in enumerate(range(0, len(plain), 4096)))
    iv = lambda blk: hashlib.sha512(ksalt + bytes.fromhex(blk)).digest()[:16]
    hv = hmac.new(hkey, pkg, hashlib.sha512).digest(); b64 = lambda x: base64.b64encode(x).decode()
    xml = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\r\n<encryption xmlns="http://schemas.microsoft.com/office/2006/encryption" '
           'xmlns:p="http://schemas.microsoft.com/office/2006/keyEncryptor/password"><keyData saltSize="16" blockSize="16" keyBits="256" hashSize="64" '
           f'cipherAlgorithm="AES" cipherChaining="ChainingModeCBC" hashAlgorithm="SHA512" saltValue="{b64(ksalt)}"/>'
           f'<dataIntegrity encryptedHmacKey="{b64(_enc(secret, iv("5fb2ad010cb9e1f6"), hkey))}" encryptedHmacValue="{b64(_enc(secret, iv("a0677f02b22c8433"), hv))}"/>'
           '<keyEncryptors><keyEncryptor uri="http://schemas.microsoft.com/office/2006/keyEncryptor/password"><p:encryptedKey '
           f'spinCount="{spin}" saltSize="16" blockSize="16" keyBits="256" hashSize="64" cipherAlgorithm="AES" cipherChaining="ChainingModeCBC" hashAlgorithm="SHA512" saltValue="{b64(psalt)}" '
           f'encryptedVerifierHashInput="{b64(_enc(kk("fea7d2763b4b9e79"), psalt, vin))}" encryptedVerifierHashValue="{b64(_enc(kk("d7aa0f6d3061344e"), psalt, hashlib.sha512(vin).digest()))}" '
           f'encryptedKeyValue="{b64(_enc(kk("146e0be7abacd0d6"), psalt, secret))}"/></keyEncryptor></keyEncryptors></encryption>')
    return struct.pack("<HHI", 4, 4, 0x40) + xml.encode(), pkg


def tiny_xlsx(rows, filler=0):
    """A minimal workbook (inline strings, numbers); `filler` random bytes in an unreferenced,
    stored part make the package as large as needed."""
    esc = lambda s: s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    cells = []
    for r, row in enumerate(rows, 1):
        cs = "".join(f'<c r="{chr(65 + c)}{r}"><v>{v}</v></c>' if isinstance(v, (int, float)) else
                     f'<c r="{chr(65 + c)}{r}" t="inlineStr"><is><t>{esc(v)}</t></is></c>' for c, v in enumerate(row))
        cells.append(f'<row r="{r}">{cs}</row>')
    parts = {
        "[Content_Types].xml": '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
        '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>',
        "_rels/.rels": '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": '<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" '
        'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>',
        "xl/_rels/workbook.xml.rels": '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
        "xl/worksheets/sheet1.xml": '<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
        f'<sheetData>{"".join(cells)}</sheetData></worksheet>',
    }
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        for name, text in parts.items():
            z.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), text.encode("utf-8"), compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
        if filler:
            z.writestr(zipfile.ZipInfo("filler.bin", (2026, 1, 1, 0, 0, 0)), os.urandom(filler), compress_type=zipfile.ZIP_STORED)
    return buf.getvalue()
