#!/usr/bin/env python3
"""Synthetic files for piscan (내 PC 개인정보 파일 찾기). Every number is made up.

  gen_cases.py cases --out DIR        the gate's cases and DIR/manifest.tsv
  gen_cases.py bulk --out DIR [--n N] the probe P28 folder again (600 files, 20%
                                      positive) and DIR/truth.tsv
  gen_cases.py check-bulk --bin PISCAN --dir DIR
                                      run the command line on that folder and
                                      count files found and false alarms

manifest.tsv columns: file, status (read/unread/skipped), why, sure and check
(distinct 주민등록번호 and 외국인등록번호 values planted at that tier), other
(distinct values of the other default kinds), incomplete (0/1). The numbers
come from what was planted, not from piscan.

Needs openpyxl, reportlab, pypdf (+ cryptography for AES), Pillow, Info-ZIP
`zip` (password ZIP) and LibreOffice `soffice` (.xls, .doc, .odt copies).
"""
import argparse
import datetime
import io
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
HWPX_DIR = os.path.join(ROOT, "crates/doctext/tests/data/hx-00.hwpx")
W = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5]
STAMP = (2026, 3, 2, 9, 0, 0)
R = random.Random(2026)
USED = set()


def check_digit(d12, foreign=False):
    s = sum(int(a) * b for a, b in zip(d12, W))
    return str(((13 if foreign else 11) - s % 11) % 10)


def rrn(sep=True, foreign=False, new=False, lo=1950, hi=2015):
    """A registration number: valid date and check digit (new: issued since
    2020-10, last six digits random and the check digit wrong on purpose)."""
    while True:
        y = R.randint(lo, hi)
        m, d = R.randint(1, 12), R.randint(1, 28)
        g = (1 if R.random() < .5 else 2) + (2 if y >= 2000 else 0) + (4 if foreign else 0)
        head = f"{y % 100:02d}{m:02d}{d:02d}{g}" + "".join(str(R.randint(0, 9)) for _ in range(5))
        c = check_digit(head, foreign)
        if new:
            c = str((int(c) + R.randint(1, 9)) % 10)
        v = head + c
        if v not in USED:
            USED.add(v)
            return v[:6] + "-" + v[6:] if sep else v


def rrn_ok(v):
    """Would a bare 13-digit number pass as a registration number's check digit?"""
    return v[12] == check_digit(v[:12], False) or v[12] == check_digit(v[:12], True)


def luhn_ok(v):
    s = 0
    for i, ch in enumerate(reversed(v)):
        x = int(ch) * (2 if i % 2 else 1)
        s += x - 9 if x > 9 else x
    return s % 10 == 0


def born(v):
    """Does a 13-digit number start with a date and a sex digit, as registration numbers do?"""
    g = int(v[6])
    try:
        datetime.date((1900 if g in (1, 2, 5, 6) else 2000) + int(v[:2]), int(v[2:4]), int(v[4:6]))
    except ValueError:
        return False
    return 1 <= g <= 8


def decoy():
    """A 13-digit order number that no rule takes for personal data. The check digit alone
    does not tell: a registration number issued since 2020-10 need not pass it."""
    while True:
        v = str(R.randint(1, 3)) + "".join(str(R.randint(0, 9)) for _ in range(12))
        if not born(v) and not rrn_ok(v) and not luhn_ok(v) and v not in USED:
            USED.add(v)
            return v


def ean():
    b = "880" + "".join(str(R.randint(0, 9)) for _ in range(9))
    return b + str((10 - sum(int(c) * (3 if i % 2 else 1) for i, c in enumerate(b)) % 10) % 10)


def card():
    while True:
        v = "5412" + "".join(str(R.randint(0, 9)) for _ in range(12))
        if luhn_ok(v):
            return "-".join(v[i:i + 4] for i in range(0, 16, 4))


NAMES = ["김민준", "이서연", "박도윤", "최하은", "정지호", "강서준", "윤지우", "임수아"]


# ---- writers

def zput(z, name, data, method=zipfile.ZIP_DEFLATED):
    zi = zipfile.ZipInfo(name, STAMP)
    zi.compress_type = method
    z.writestr(zi, data)


def xlsx(path, sheets):
    """sheets: [(title, rows, hidden)]"""
    from openpyxl import Workbook
    wb = Workbook()
    wb.properties.created = wb.properties.modified = datetime.datetime(*STAMP)
    first = True
    for title, rows, hidden in sheets:
        ws = wb.active if first else wb.create_sheet()
        first = False
        ws.title = title
        for r in rows:
            ws.append(r)
        if hidden:
            ws.sheet_state = "hidden"
    wb.save(path)


WNS = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'


def docx(path, body):
    with zipfile.ZipFile(path, "w") as z:
        zput(z, "[Content_Types].xml", '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>')
        zput(z, "_rels/.rels", '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>')
        zput(z, "word/document.xml", f'<?xml version="1.0" encoding="UTF-8"?><w:document {WNS}><w:body>{body}<w:sectPr/></w:body></w:document>')


def wp(text):
    return f"<w:p><w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r></w:p>"


def wtable(rows):
    cells = lambda r: "".join(f"<w:tc>{wp(c)}</w:tc>" for c in r)
    return "<w:tbl>" + "".join(f"<w:tr>{cells(r)}</w:tr>" for r in rows) + "</w:tbl>"


def hwpx(path, paras, preview):
    """An HWPX from the doctext sample hx-00: its section gets `paras`."""
    with zipfile.ZipFile(path, "w") as z:
        zput(z, "mimetype", "application/hwp+zip", zipfile.ZIP_STORED)
        for base, _, files in sorted(os.walk(HWPX_DIR)):
            for f in sorted(files):
                full = os.path.join(base, f)
                rel = os.path.relpath(full, HWPX_DIR).replace(os.sep, "/")
                data = open(full, "rb").read()
                if rel == "Contents/section0.xml":
                    body = "".join(f'<hp:p id="{900 + i}" paraPrIDRef="0" styleIDRef="0" pageBreak="0" columnBreak="0" merged="0"><hp:run charPrIDRef="0"><hp:t>{t}</hp:t></hp:run></hp:p>' for i, t in enumerate(paras))
                    data = data.replace(b"</hs:sec>", body.encode() + b"</hs:sec>")
                zput(z, rel, data)
        zput(z, "Preview/PrvText.txt", (preview + "\r\n").encode("utf-8"))


def pdf(path, lines):
    from reportlab.pdfbase import pdfmetrics
    from reportlab.pdfbase.cidfonts import UnicodeCIDFont
    from reportlab.pdfgen import canvas
    pdfmetrics.registerFont(UnicodeCIDFont("HYSMyeongJo-Medium"))
    c = canvas.Canvas(path, invariant=1)
    y = 800
    for t in lines:
        c.setFont("HYSMyeongJo-Medium", 10)
        c.drawString(50, y, t)
        y -= 16
    c.save()


def png(text="photo", size=(160, 60)):
    from PIL import Image, ImageDraw
    im = Image.new("RGB", size, (250, 250, 240))
    ImageDraw.Draw(im).text((8, 20), text, fill=(20, 20, 20))
    b = io.BytesIO()
    im.save(b, "PNG")
    return b.getvalue()


def scanned_pdf(path):
    from reportlab.lib.utils import ImageReader
    from reportlab.pdfgen import canvas
    c = canvas.Canvas(path, invariant=1)
    c.drawImage(ImageReader(io.BytesIO(png("900101-1234568 (scan)", (400, 80)))), 50, 600, 400, 80)
    c.save()


def encrypt_pdf(src, dst, user, algorithm):
    from pypdf import PdfWriter
    w = PdfWriter(clone_from=src)
    w.encrypt(user_password=user, owner_password="owner-only-9", algorithm=algorithm)
    with open(dst, "wb") as f:
        w.write(f)


def pptx(path, slide, note):
    run = lambda t: f'<a:p><a:r><a:t>{t}</a:t></a:r></a:p>'
    ns = 'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"'
    with zipfile.ZipFile(path, "w") as z:
        zput(z, "[Content_Types].xml", '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/></Types>')
        zput(z, "ppt/presentation.xml", f'<?xml version="1.0" encoding="UTF-8"?><p:presentation {ns}/>')
        zput(z, "ppt/slides/slide1.xml", f'<?xml version="1.0" encoding="UTF-8"?><p:sld {ns}><p:cSld><p:spTree><p:sp><p:txBody>{"".join(run(t) for t in slide)}</p:txBody></p:sp></p:spTree></p:cSld></p:sld>')
        zput(z, "ppt/notesSlides/notesSlide1.xml", f'<?xml version="1.0" encoding="UTF-8"?><p:notes {ns}><p:cSld><p:spTree><p:sp><p:txBody>{run(note)}</p:txBody></p:sp></p:spTree></p:cSld></p:notes>')


def soffice(src, fmt, outdir):
    prof = tempfile.mkdtemp(prefix="piscan-lo-")
    try:
        subprocess.run(["soffice", f"-env:UserInstallation=file://{prof}", "--headless", "--convert-to", fmt, "--outdir", outdir, src],
                       check=True, capture_output=True, timeout=180)
    finally:
        shutil.rmtree(prof, ignore_errors=True)
    out = os.path.join(outdir, os.path.splitext(os.path.basename(src))[0] + "." + fmt.split(":")[0])
    if not os.path.exists(out):
        sys.exit(f"soffice did not write {out}")
    return out


# ---- the gate's cases

def cases(out):
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    tmp = tempfile.mkdtemp(prefix="piscan-gen-")
    rows = []

    def row(name, status="read", why="-", sure=0, check=0, other=0, incomplete=0):
        rows.append((name, status, why, sure, check, other, incomplete))

    p = lambda n: os.path.join(out, n)

    # 1 a roster: header names the column, values with a hyphen (two issued since 2020-10)
    t = [["이름", "주민등록번호", "연락처", "주소"]]
    for i in range(6):
        t.append([NAMES[i], rrn(new=i >= 4), f"010-{R.randint(1000, 9999)}-{R.randint(1000, 9999)}", "서울특별시 종로구"])
    xlsx(p("01-명단.xlsx"), [("명단", t, False)])
    row("01-명단.xlsx", sure=6)
    roster = t

    # 2 no hyphen, but the header says 주민번호
    t = [["성명", "주민번호", "비고"]] + [[NAMES[i], rrn(sep=False), "재직"] for i in range(5)]
    xlsx(p("02-하이픈없음.xlsx"), [("Sheet1", t, False)])
    row("02-하이픈없음.xlsx", sure=5)

    # 3 numbers stored as numbers: 13 digits, and 12 when a 2000s birth lost its 0
    t = [["이름", "주민등록번호"]]
    for i in range(2):
        t.append([NAMES[i], int(rrn(sep=False, lo=1960, hi=1999))])
    for i in range(2):
        t.append([NAMES[i + 2], int(rrn(sep=False, lo=2000, hi=2009))])
    xlsx(p("03-숫자셀.xlsx"), [("명단", t, False)])
    row("03-숫자셀.xlsx", sure=4)

    # 4 a hidden sheet holds the list
    t = [["이름", "주민등록번호"]] + [[NAMES[i], rrn()] for i in range(3)]
    xlsx(p("04-숨긴시트.xlsx"), [("요약", [["구분", "인원"], ["1학년", 3]], False), ("원본", t, True)])
    row("04-숨긴시트.xlsx", sure=3)

    # 5 order list: 13-digit order numbers and 880 barcodes, nothing personal
    t = [["주문번호", "상품바코드", "금액"]] + [[decoy(), ean(), R.randint(1, 90) * 1000] for _ in range(10)]
    xlsx(p("05-주문내역.xlsx"), [("주문", t, False)])
    row("05-주문내역.xlsx")

    # 6 CP949 CSV, three with hyphens and two without under the header
    t = [["이름", "주민등록번호", "전화"]] + [[NAMES[i], rrn(sep=i < 3), f"02-{R.randint(100, 999)}-{R.randint(1000, 9999)}"] for i in range(5)]
    open(p("06-명단-cp949.csv"), "wb").write(("\r\n".join(",".join(r) for r in t) + "\r\n").encode("cp949"))
    row("06-명단-cp949.csv", sure=5)

    # 7 notes: one with a hyphen (sure), one bare that passes the check digit (check),
    # one after the word 주문 and one order number that fails it (neither)
    lines = ["회의 메모 2026-03-02", f"홍길동 {rrn()} 서류 접수", f"참고 {rrn(sep=False, lo=1960, hi=1999)} 확인 바람",
             f"주문 {rrn(sep=False, lo=1960, hi=1999)} 배송", f"코드 {decoy()}"]
    open(p("07-메모.txt"), "w", encoding="utf-8").write("\n".join(lines) + "\n")
    row("07-메모.txt", sure=1, check=1)

    # 8 UTF-16 with a BOM
    text = "".join(f"주민등록번호: {rrn()}\r\n" for _ in range(2))
    open(p("08-utf16.txt"), "wb").write(b"\xff\xfe" + text.encode("utf-16-le"))
    row("08-utf16.txt", sure=2)

    # 9 foreigner registration numbers
    open(p("09-외국인.txt"), "w", encoding="utf-8").write("".join(f"외국인등록번호 {rrn(foreign=True)}\n" for _ in range(2)))
    row("09-외국인.txt", sure=2)

    # 10 the other default kinds, each after its word
    lines = ["여권번호: M48201937", "운전면허번호: 11-19-174523-61", f"카드번호: {card()}", "환불 계좌: 신한은행 110-482-917364"]
    open(p("10-기타.txt"), "w", encoding="utf-8").write("\n".join(lines) + "\n")
    row("10-기타.txt", other=4)

    # 11 Word: a paragraph, a table under 주민등록번호, a tracked deletion, an order number
    body = wp(f"신청인 홍길동 {rrn()}") + wtable([["성명", "주민등록번호"]] + [[NAMES[i], rrn(sep=False)] for i in range(2)])
    body += f'<w:p><w:del w:id="1" w:author="a" w:date="2026-01-01T00:00:00Z"><w:r><w:delText>{rrn()}</w:delText></w:r></w:del></w:p>'
    body += wp(f"주문번호 {decoy()}")
    docx(p("11-안내문.docx"), body)
    row("11-안내문.docx", sure=4)

    # 12 HWPX with the same first value in its preview text
    a, b = rrn(), rrn()
    hwpx(p("12-신청서.hwpx"), [f"주민등록번호 {a}", f"보호자 {b}"], f"주민등록번호 {a}")
    row("12-신청서.hwpx", sure=2)

    # 13 PDF text
    pdf(p("13-명단.pdf"), ["학생 명단"] + [f"{NAMES[i]}  {rrn()}" for i in range(4)] + [f"주문번호 {decoy()}"])
    row("13-명단.pdf", sure=4)

    # 14 PDF encrypted with an empty user password (opens without asking)
    src = os.path.join(tmp, "14.pdf")
    pdf(src, [f"{NAMES[i]}  {rrn()}" for i in range(2)])
    encrypt_pdf(src, p("14-빈암호.pdf"), "", "AES-128")
    row("14-빈암호.pdf", sure=2)

    # 15 PDF locked with 1234 (two values inside)
    src = os.path.join(tmp, "15.pdf")
    pdf(src, [f"{NAMES[i]}  {rrn()}" for i in range(2)])
    encrypt_pdf(src, p("15-잠긴.pdf"), "1234", "AES-256")
    row("15-잠긴.pdf", "unread", "locked", incomplete=1)

    # 16 a scan: one picture, no text
    scanned_pdf(p("16-스캔.pdf"))
    row("16-스캔.pdf", "unread", "scanned", incomplete=1)

    # 17 ZIP with a roster, a note and a picture
    inner = os.path.join(tmp, "inner.xlsx")
    xlsx(inner, [("명단", [["이름", "주민등록번호"]] + [[NAMES[i], rrn()] for i in range(3)], False)])
    with zipfile.ZipFile(p("17-묶음.zip"), "w") as z:
        zput(z, "2024/명단.xlsx", open(inner, "rb").read())
        zput(z, "2024/메모.txt", f"주민번호 {rrn()}\n".encode())
        zput(z, "사진.png", png())
    row("17-묶음.zip", sure=4)

    # 18 ZIP locked with 1234 (ZipCrypto, Info-ZIP): two values in a CSV
    d = os.path.join(tmp, "z18")
    os.makedirs(d)
    open(os.path.join(d, "명단.csv"), "w", encoding="utf-8").write("이름,주민등록번호\n" + "".join(f"{NAMES[i]},{rrn()}\n" for i in range(2)))
    open(os.path.join(d, "readme.txt"), "w").write("internal\n")
    subprocess.run(["zip", "-q", "-X", "-P", "1234", os.path.abspath(p("18-암호묶음.zip")), "명단.csv", "readme.txt"], cwd=d, check=True)
    row("18-암호묶음.zip", incomplete=1)

    # 19 a picture, 20 a damaged workbook, 26 an empty file, 27 a program,
    # 28 an HWP 3 file, 29 a 7z archive
    open(p("19-사진.png"), "wb").write(png())
    row("19-사진.png", "skipped", "image")
    open(p("20-손상.xlsx"), "wb").write(open(p("01-명단.xlsx"), "rb").read()[:300])
    row("20-손상.xlsx", "unread", "damaged", incomplete=1)

    # 21-24 LibreOffice copies: old Word, old Excel, OpenDocument; and a PowerPoint
    src = os.path.join(tmp, "21-옛문서.docx")
    docx(src, wp(f"주민등록번호 {rrn()}"))
    shutil.move(soffice(src, "doc", tmp), p("21-옛문서.doc"))
    row("21-옛문서.doc", "unread", "old-word", incomplete=1)
    src = os.path.join(tmp, "22-옛엑셀.xlsx")
    xlsx(src, [("명단", [["이름", "주민등록번호"]] + [[NAMES[i], rrn()] for i in range(4)], False)])
    shutil.move(soffice(src, "xls", tmp), p("22-옛엑셀.xls"))
    row("22-옛엑셀.xls", sure=4)
    pptx(p("23-발표.pptx"), ["참석자 명단", f"주민등록번호 {rrn()}"], f"메모 {rrn()}")
    row("23-발표.pptx", sure=2)
    src = os.path.join(tmp, "24-보고서.docx")
    docx(src, wp(f"보호자 {rrn()}") + wp(f"학생 {rrn()}"))
    shutil.move(soffice(src, "odt", tmp), p("24-보고서.odt"))
    row("24-보고서.odt", sure=2)

    # 25 business partners: 사업자번호 and phone numbers are not looked for by default
    t = [["상호", "사업자번호", "담당자 전화"], ["가나상사", "220-81-62517", "02-555-0101"], ["다라물산", "120-86-41035", "031-777-0202"]]
    open(p("25-거래처.csv"), "w", encoding="utf-8").write("\n".join(",".join(r) for r in t) + "\n")
    row("25-거래처.csv")
    open(p("26-빈파일.txt"), "wb").close()
    row("26-빈파일.txt")
    open(p("27-프로그램.exe"), "wb").write(b"MZ\x90\x00" + bytes(60) + b"This program cannot be run in DOS mode.\r\n")
    row("27-프로그램.exe", "skipped", "not-document")
    open(p("28-옛한글.hwp"), "wb").write(b"HWP Document File V3.00 \x1a\x01\x02\x03\x04\x05" + bytes(98))
    row("28-옛한글.hwp", "unread", "old-hwp", incomplete=1)
    open(p("29-압축.7z"), "wb").write(b"7z\xbc\xaf\x27\x1c\x00\x04" + bytes(R.randint(0, 255) for _ in range(56)))
    row("29-압축.7z", "unread", "archive", incomplete=1)

    shutil.rmtree(tmp, ignore_errors=True)
    with open(p("manifest.tsv"), "w", encoding="utf-8") as f:
        f.write("file\tstatus\twhy\tsure\tcheck\tother\tincomplete\n")
        for r in rows:
            f.write("\t".join(str(x) for x in r) + "\n")
    print(f"{len(rows)} cases in {out}")


# ---- probe P28 again: a folder of 600 files, 20% with registration numbers

def bulk(out, n):
    global R
    R = random.Random(28)
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    kinds = ["xlsx", "docx", "hwpx", "csv", "txt", "pdf"]
    truth = []
    for i in range(n):
        k = kinds[i % 6]
        pos = R.random() < .2
        t = [["이름", "주민등록번호" if pos else "상품바코드", "연락처", "주문번호", "비고"]]
        for _ in range(R.randint(5, 30)):
            t.append([R.choice(NAMES), rrn(new=R.random() < .5) if pos else ean(),
                      f"010-{R.randint(1000, 9999)}-{R.randint(1000, 9999)}" if pos else f"{R.randint(100, 999)}-{R.randint(10, 99)}-{R.randint(10000, 99999)}",
                      str(R.randint(10 ** 12, 10 ** 13 - 1)), f"2026-{R.randint(1, 12):02d}-{R.randint(1, 28):02d} 접수"])
        name = f"f{i:03d}.{k}"
        path = os.path.join(out, name)
        if k == "xlsx":
            xlsx(path, [("Sheet", t, False)])
        elif k == "csv":
            open(path, "wb").write("\n".join(",".join(r) for r in t).encode("cp949"))
        elif k == "txt":
            open(path, "w", encoding="utf-8").write("\n".join(f"{r[0]} 님 {r[1]} 연락 {r[2]} 주문 {r[3]}" for r in t))
        elif k == "docx":
            docx(path, "".join(wp(f"{r[0]} {r[1]} {r[2]} {r[3]}") for r in t))
        elif k == "hwpx":
            hwpx(path, [f"{r[0]} {r[1]} {r[2]}" for r in t], " ".join(t[1]))
        else:
            pdf(path, ["  ".join(r) for r in t])
        truth.append((name, len(t) - 1 if pos else 0))
    with open(os.path.join(out, "truth.tsv"), "w", encoding="utf-8") as f:
        f.write("file\tsure\n" + "".join(f"{a}\t{b}\n" for a, b in truth))
    print(f"{n} files in {out}: {sum(1 for _, s in truth if s)} with registration numbers")


def check_bulk(binary, d):
    truth = dict(l.rstrip("\n").split("\t") for l in open(os.path.join(d, "truth.tsv"), encoding="utf-8").readlines()[1:])
    files = [os.path.join(d, f) for f in sorted(truth)]
    size = sum(os.path.getsize(f) for f in files)
    t0 = time.perf_counter()
    r = subprocess.run([binary, "scan", "--json", "--fail-on", "never", "--year", "2026"] + files, capture_output=True)
    dt = time.perf_counter() - t0
    if r.returncode != 0:
        sys.exit(f"piscan exit {r.returncode}: {r.stderr.decode()[:500]}")
    by = {}
    bad = []
    for line in r.stdout.decode().splitlines():
        j = json.loads(line)
        name = os.path.basename(j["input"])
        want = int(truth[name])
        k = name.rsplit(".", 1)[1]
        b = by.setdefault(k, [0, 0, 0, 0, 0])  # positives, exact, negatives, sure false, any false
        if want:
            b[0] += 1
            b[1] += j["sure"] == want and j["status"] == "read"
            if j["sure"] != want:
                bad.append(f"{name}: sure {j['sure']}, planted {want}")
        else:
            b[2] += 1
            b[3] += j["sure"] > 0
            b[4] += j["sure"] + j["check"] > 0
            if j["sure"]:
                bad.append(f"{name}: sure {j['sure']} in a file without any")
    print(f"bulk: {len(files)} files ({size / 1e6:.1f} MB) in {dt:.2f} s ({len(files) / dt:.0f} files/s)")
    for k, (P, TP, N, FS, FA) in sorted(by.items()):
        print(f"bulk {k:5}: every value found in {TP}/{P} files; sure false alarms {FS}/{N}; to-check false alarms {FA}/{N}")
    if bad:
        print("\n".join(bad[:20]))
        sys.exit(1)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("cases")
    a.add_argument("--out", required=True)
    a = sub.add_parser("bulk")
    a.add_argument("--out", required=True)
    a.add_argument("--n", type=int, default=600)
    a = sub.add_parser("check-bulk")
    a.add_argument("--bin", required=True)
    a.add_argument("--dir", required=True)
    args = ap.parse_args()
    if args.cmd == "cases":
        cases(args.out)
    elif args.cmd == "bulk":
        bulk(args.out, args.n)
    else:
        check_bulk(args.bin, args.dir)
