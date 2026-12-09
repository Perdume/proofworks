# Regenerates crates/lockkit/tests/data/pdf/: a small text PDF built here by hand
# (plain.pdf: 3 pages of Helvetica text, compressed content streams, an /Info title),
# then copies locked by pypdf 6.17 (with `cryptography`) in every standard-handler
# revision, an owner-only (restricted) copy, and LibreOffice 24.2's own encrypted
# export. Prints facts.tsv. Usage: make_pdf_fixtures.py OUTDIR
import hashlib, os, subprocess, sys, zlib
from pypdf import PdfReader, PdfWriter
from pypdf.constants import UserAccessPermissions as UAP
out = sys.argv[1]; os.makedirs(out, exist_ok=True)

def plain_pdf():
    objs = []
    pages = []
    for n in range(3):
        lines = [f"lockkit test page {n + 1} of 3", "Payroll 2026-03: Hong Gildong 3,000,000", f"line {n} (parens) and \\\\ backslash"]
        text = "BT /F1 14 Tf 72 720 Td 18 TL " + " ".join("(" + l.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)") + ") '" for l in lines) + " ET"
        pages.append(zlib.compress(text.encode("latin-1")))
    # 1 catalog, 2 pages, 3 font, 4 info, then page/content pairs
    kids = " ".join(f"{5 + 2 * i} 0 R" for i in range(3))
    objs.append(b"<< /Type /Catalog /Pages 2 0 R >>")
    objs.append(f"<< /Type /Pages /Kids [{kids}] /Count 3 >>".encode())
    objs.append(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
    objs.append(b"<< /Title (lockkit fixture \\(plain\\)) /Author <FEFF00680065006C006C006F> /Producer (make_pdf_fixtures.py) >>")
    for i, c in enumerate(pages):
        objs.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {6 + 2 * i} 0 R >>".encode())
        objs.append(f"<< /Length {len(c)} /Filter /FlateDecode >>\nstream\n".encode() + c + b"\nendstream")
    b = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n"); offs = []
    for i, o in enumerate(objs):
        offs.append(len(b)); b += f"{i + 1} 0 obj\n".encode() + o + b"\nendobj\n"
    x = len(b); b += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode()
    for o in offs: b += f"{o:010d} 00000 n \n".encode()
    b += f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R /Info 4 0 R /ID [<00112233445566778899aabbccddeeff> <00112233445566778899aabbccddeeff>] >>\nstartxref\n{x}\n%%EOF\n".encode()
    return bytes(b)

plain = os.path.join(out, "plain.pdf"); open(plain, "wb").write(plain_pdf())
text = subprocess.run(["pdftotext", "-layout", plain, "-"], capture_output=True, text=True).stdout
rows = [("plain.pdf", "", "", "-", "-", hashlib.sha256(text.encode()).hexdigest(), "built by make_pdf_fixtures.py")]
def lock(name, alg, user, owner, perms=None):
    w = PdfWriter(clone_from=plain)
    kw = {} if perms is None else {"permissions_flag": perms}
    w.encrypt(user_password=user, owner_password=owner, algorithm=alg, **kw)
    p = os.path.join(out, name); w.write(p)
    r = PdfReader(p); e = r.trailer["/Encrypt"].get_object()
    rows.append((name, user, owner, str(e["/V"]), str(e["/R"]), hashlib.sha256(text.encode()).hexdigest(), f"pypdf {alg}"))
for alg in ["RC4-40", "RC4-128", "AES-128", "AES-256-R5", "AES-256"]:
    lock(f"pypdf-{alg.lower()}.pdf", alg, "900101", "owner-pw")
lock("pypdf-aes-256-ko.pdf", "AES-256", "비밀번호", "소유자")
lock("pypdf-aes-128-ko.pdf", "AES-128", "비밀번호", "소유자")
lock("pypdf-aes-128-restricted.pdf", "AES-128", "", "owner-pw", UAP.PRINT)
lock("pypdf-aes-256-restricted.pdf", "AES-256", "", "owner-pw", UAP.PRINT)
# LibreOffice's own writer (a third implementation), when installed. 24.2 writes
# RC4-128 (V2 R3) even for PDF 2.0 output, so one file covers it.
try:
    import uno, time
    from com.sun.star.beans import PropertyValue
    def P(n, v): p = PropertyValue(); p.Name, p.Value = n, v; return p
    txt = os.path.join(out, "lo-src.txt"); open(txt, "w").write("lockkit LibreOffice export\nPayroll 2026-03\n")
    proc = subprocess.Popen(["soffice", "--headless", "--invisible", "--norestore", "-env:UserInstallation=file:///tmp/lo_lockkit_profile",
                             "--accept=socket,host=127.0.0.1,port=2084;urp;"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        ctx = uno.getComponentContext(); res = ctx.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", ctx)
        for _ in range(60):
            try: c = res.resolve("uno:socket,host=127.0.0.1,port=2084;urp;StarOffice.ComponentContext"); break
            except Exception: time.sleep(0.5)
        desk = c.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", c)
        doc = desk.loadComponentFromURL(uno.systemPathToFileUrl(os.path.abspath(txt)), "_blank", 0, (P("Hidden", True),))
        for name, ver in [("lo-default.pdf", 0)]:
            fd = uno.Any("[]com.sun.star.beans.PropertyValue", (P("EncryptFile", True), P("DocumentOpenPassword", "900101"),
                         P("RestrictPermissions", True), P("PermissionPassword", "owner-pw"), P("SelectPdfVersion", ver)))
            p = os.path.join(out, name)
            uno.invoke(doc, "storeToURL", (uno.systemPathToFileUrl(os.path.abspath(p)), (P("FilterName", "writer_pdf_Export"), P("FilterData", fd))))
            t = subprocess.run(["pdftotext", "-layout", "-upw", "900101", p, "-"], capture_output=True, text=True).stdout
            r = PdfReader(p); e = r.trailer["/Encrypt"].get_object()
            rows.append((name, "900101", "owner-pw", str(e["/V"]), str(e["/R"]), hashlib.sha256(t.encode()).hexdigest(), f"LibreOffice 24.2 PDF export (version setting {ver})"))
        doc.close(True)
    finally:
        proc.terminate(); proc.wait(timeout=20)
    os.remove(txt)
except ImportError:
    print("LibreOffice (uno) not available: lo-*.pdf skipped", file=sys.stderr)
with open(os.path.join(out, "facts.tsv"), "w") as f:
    f.write("# file\tuser password\towner password\tV\tR\tSHA-256 of `pdftotext -layout` text\tmade by\n")
    for r in rows: f.write("\t".join(r) + "\n")
print(open(os.path.join(out, "facts.tsv")).read())
