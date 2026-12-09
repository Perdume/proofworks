# 9회차 합성 PDF 만들기: LibreOffice(워드·엑셀 → PDF), reportlab(CID·TTF·표준 글꼴), 손으로 짠 PDF. 정답은 truth.json
import json, os, random, sys, zipfile, subprocess
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from openpyxl import Workbook
from openpyxl.styles import Border, Side
from reportlab.pdfgen import canvas
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.cidfonts import UnicodeCIDFont
from reportlab.pdfbase.ttfonts import TTFont
FX = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "../fx"); os.makedirs(FX, exist_ok=True)
R = random.Random(9)
W = "학생 보호자 안내 개인정보 수집 동의 일정 변경 신청서 제출 기한 담당자 연락처 회의 결과 예산 집행 계획 검토 승인 요청 첨부 서류 확인 바랍니다 2026년 12월 학교 교육청 공문".split()
def sent(): return " ".join(R.choice(W) for _ in range(R.randint(6, 12))) + "."
truth = {}
# 1) 워드 문서(.docx 최소 구성) → LibreOffice PDF
paras = [sent() for _ in range(40)]
rows = [["이름", "학년", "연락처"]] + [[R.choice("김이박최정강조윤장임") + R.choice(["민준", "서연", "도윤", "하은", "지호"]), f"{R.randint(1,6)}학년", f"010-{R.randint(1000,9999)}-{R.randint(1000,9999)}"] for _ in range(12)]
def wp(t): return f'<w:p><w:r><w:t xml:space="preserve">{t}</w:t></w:r></w:p>'
def wtbl(rows):
    b = '<w:tblBorders>' + "".join(f'<w:{s} w:val="single" w:sz="4"/>' for s in ("top", "left", "bottom", "right", "insideH", "insideV")) + '</w:tblBorders>'
    return f'<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/>{b}</w:tblPr>' + "".join("<w:tr>" + "".join(f'<w:tc>{wp(c)}</w:tc>' for c in r) + "</w:tr>" for r in rows) + "</w:tbl>"
from docxmini import docx
docx(f"{FX}/lo_doc.docx", "".join(wp(p) for p in paras[:20]) + wtbl(rows) + "".join(wp(p) for p in paras[20:]))
truth["lo_doc.pdf"] = {"text": paras + [c for r in rows for c in r]}
# 2) 엑셀 표(테두리 있음/없음, 병합 머리글) → LibreOffice PDF
def bank(n):
    bal = 1_500_000; out = [["거래일자", "적요", "출금", "입금", "잔액", "거래점"]]
    for i in range(n):
        o, d = (R.randint(1, 300) * 100, 0) if R.random() < .6 else (0, R.randint(1, 900) * 1000); bal += d - o
        out.append([f"2026-{R.randint(1,12):02d}-{R.randint(1,28):02d}", R.choice(["카드결제", "급여", "이체 홍길동", "관리비", "편의점", "통신요금 자동이체", "이자"]), f"{o:,}" if o else "", f"{d:,}" if d else "", f"{bal:,}", R.choice(["인터넷", "모바일", "강남지점", "ATM"])])
    return out
thin = Side(style="thin"); box = Border(left=thin, right=thin, top=thin, bottom=thin)
for name, border in (("lo_tbl_border", True), ("lo_tbl_plain", False)):
    t = bank(80); wb = Workbook(); ws = wb.active
    for r in t:
        ws.append(r)
    if border:
        for row in ws.iter_rows():
            for c in row: c.border = box
    for col, w in zip("ABCDEF", (12, 18, 11, 11, 12, 10)): ws.column_dimensions[col].width = w
    wb.save(f"{FX}/{name}.xlsx"); truth[f"{name}.pdf"] = {"table": t}
# 3) reportlab: CID 글꼴(내장 안 함, ToUnicode 없음), TTF 내장(부분집합), 표준 14 글꼴
pdfmetrics.registerFont(UnicodeCIDFont("HYSMyeongJo-Medium"))
pdfmetrics.registerFont(TTFont("Zen", "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", subfontIndex=0))
for name, font in (("rl_cid", "HYSMyeongJo-Medium"), ("rl_ttf", "Zen")):
    c = canvas.Canvas(f"{FX}/{name}.pdf"); lines = [sent() for _ in range(60)]; y = 800
    for i, l in enumerate(lines):
        if y < 60: c.showPage(); y = 800
        c.setFont(font, 10); c.drawString(50, y, l); y -= 14
    t = bank(40); c.showPage(); y = 800; xs = (40, 110, 220, 290, 360, 450)  # 테두리 없는 거래내역(숫자 오른쪽 정렬)
    for r in t:
        c.setFont(font, 9)
        for j, (x, v) in enumerate(zip(xs, r)):
            (c.drawRightString(x + 60, y, v) if j in (2, 3, 4) else c.drawString(x, y, v))
        y -= 13
    c.save(); truth[f"{name}.pdf"] = {"text": lines + [v for r in t for v in r if v], "table": t}
c = canvas.Canvas(f"{FX}/rl_std.pdf"); txt = ["Invoice No. 2026-1209 café naïve résumé", "Total amount: 1,234,567 KRW (fiscal year)", "The office reviews official documents."]
y = 780
for f in ("Helvetica", "Times-Roman", "Courier"):
    for l in txt: c.setFont(f, 11); c.drawString(60, y, l); y -= 16
c.saveState(); c.translate(500, 300); c.rotate(90); c.setFont("Helvetica", 12); c.drawString(0, 0, "Rotated side note"); c.restoreState(); c.save()
truth["rl_std.pdf"] = {"text": txt * 3 + ["Rotated side note"]}
# 4) 손으로 짠 PDF: TJ 자간·단어 간격, T*, ', ", Tz, 폼 XObject, Differences 인코딩
def build(content, form, extra_font=b""):
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>", b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 5 0 R /F2 6 0 R >> /XObject << /X1 7 0 R >> >> /Contents 4 0 R >>",
            b"<< /Length %d >>\nstream\n" % len(content) + content + b"\nendstream",
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding << /Type /Encoding /BaseEncoding /WinAnsiEncoding /Differences [65 /B /A 128 /uniAC00 /Euro] >> >>",
            b"<< /Type /XObject /Subtype /Form /BBox [0 0 595 842] /Matrix [1 0 0 1 0 -200] /Resources << /Font << /F1 5 0 R >> >> /Length %d >>\nstream\n" % len(form) + form + b"\nendstream"]
    out = bytearray(b"%PDF-1.7\n"); offs = []
    for i, o in enumerate(objs, 1): offs.append(len(out)); out += b"%d 0 obj\n" % i + o + b"\nendobj\n"
    x = len(out); out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1) + b"".join(b"%010d 00000 n \n" % o for o in offs)
    return bytes(out + b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objs) + 1, x))
content = (b"BT /F1 12 Tf 14 TL 72 760 Td [(Ker) 30 (ning) -250 (works) -900 (here)] TJ T* (Second line by T-star) Tj (Third line by quote) ' 2 1 (Fourth with dquote) \" "
           b"100 Tz (Wide) Tj 50 Tz ( narrow) Tj 100 Tz ET BT /F2 12 Tf 72 640 Td (AB swapped) Tj ( \\200\\201) Tj ET "
           b"BT /F1 10 Tf 1 0 0 1 300 760 Tm (Right column \\(parens\\) \\\\ back) Tj ET /X1 Do")
form = b"BT /F1 11 Tf 72 700 Td (Text inside form xobject) Tj ET"
open(f"{FX}/raw_ops.pdf", "wb").write(build(content, form))
truth["raw_ops.pdf"] = {"text": ["Kerning works here", "Second line by T-star", "Third line by quote", "Fourth with dquote", "Wide narrow", "BA swapped 가€", "Right column (parens) \\ back", "Text inside form xobject"]}
json.dump(truth, open(f"{FX}/truth.json", "w"), ensure_ascii=False, indent=1)
here = os.path.dirname(os.path.abspath(__file__))
subprocess.run([sys.executable, f"{here}/lo_multi.py", f"{FX}/lo_doc.docx", f"{FX}/lo_doc.pdf", "writer_pdf_Export",
                f"{FX}/lo_tbl_border.xlsx", f"{FX}/lo_tbl_border.pdf", "calc_pdf_Export", f"{FX}/lo_tbl_plain.xlsx", f"{FX}/lo_tbl_plain.pdf", "calc_pdf_Export"], check=True)
print("fixtures:", sorted(f for f in os.listdir(FX) if f.endswith(".pdf")))
