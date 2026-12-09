# P18: PDF 암호(표준 보안 처리기 R3 RC4-128, R4 AES-128, R6 AES-256)의 오라클 확인 — pypdf로 걸고 poppler로 열기, 틀린 암호 거부, pypdf로 풀기.
import subprocess, io, sys
from pypdf import PdfReader, PdfWriter
src = sys.argv[1]  # 아무 PDF(5회차 p14.pdf 등)
for alg in ["RC4-128", "AES-128", "AES-256"]:
    w = PdfWriter(clone_from=src); w.encrypt(user_password="900101", owner_password="owner-only", algorithm=alg)
    out = f"enc_{alg}.pdf"; w.write(out); raw = open(out, "rb").read()
    v = raw[raw.find(b"/V "):raw.find(b"/V ") + 5].decode(errors="replace"); r = raw[raw.find(b"/R "):raw.find(b"/R ") + 5].decode(errors="replace")
    ok = subprocess.run(["pdfinfo", "-upw", "900101", out], capture_output=True, text=True); bad = subprocess.run(["pdfinfo", "-upw", "000000", out], capture_output=True, text=True)
    nopw = subprocess.run(["pdfinfo", out], capture_output=True, text=True)
    rd = PdfReader(out); res = rd.decrypt("900101")
    pages = [l for l in ok.stdout.splitlines() if l.startswith("Pages") or l.startswith("Encrypted")]
    print(f"{alg:8s} {v.strip()} {r.strip()} | poppler 맞는 암호: {'열림' if ok.returncode == 0 else '실패'} {pages} | 틀린 암호: {'거부' if bad.returncode else '열림'} | 암호 없이: {'거부' if nopw.returncode else '열림'} | pypdf 풀기: {res.name}, {len(rd.pages)}쪽")
