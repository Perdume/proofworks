# PDF oracle for lockkit: poppler (pdfinfo, pdftotext) and pypdf 6.17 open the files
# this engine locked (written by `cargo test` with LOCKKIT_DUMP=DIR).
#   pdf_oracle.py check DIR PLAIN.pdf
#   pdf_oracle.py facts DIR             the fixtures in DIR/facts.tsv: poppler opens each with its
#                                       user and owner password, `pdftotext` text has the recorded
#                                       SHA-256, /V and /R as recorded, a wrong password is refused
# For every engine-*.pdf with its .pw file (user password, owner password, /P):
# poppler opens it with each password and refuses a wrong one (and no password
# when the user password is not empty); `pdftotext` gives the same text as PLAIN;
# pypdf reports the user/owner password kind and the permission bits.
import hashlib, os, subprocess, sys
from pypdf import PdfReader
from pypdf import PasswordType
text = lambda args: subprocess.run(["pdftotext", "-layout", *args, "-"], capture_output=True, text=True)
if sys.argv[1] == "facts":
    d = sys.argv[2]; bad = 0
    for line in open(os.path.join(d, "facts.tsv"), encoding="utf-8"):
        if line.startswith("#") or not line.strip(): continue
        f, user, owner, v, r, sha = line.rstrip("\n").split("\t")[:6]
        p = os.path.join(d, f)
        if v == "-":
            ok = hashlib.sha256(text([p]).stdout.encode()).hexdigest() == sha
        else:
            e = PdfReader(p).trailer["/Encrypt"].get_object()
            ok = (str(e["/V"]), str(e["/R"])) == (v, r)
            ok &= hashlib.sha256(text(["-upw", user, p]).stdout.encode()).hexdigest() == sha
            ok &= hashlib.sha256(text(["-opw", owner, p]).stdout.encode()).hexdigest() == sha
            ok &= text(["-upw", "wrong-" + user, "-opw", "wrong-" + owner, p]).returncode != 0
        bad += not ok
        print(f"pdf oracle: {f}: {'ok' if ok else 'MISMATCH'}")
    sys.exit(1 if bad else 0)
d, plain = sys.argv[2], sys.argv[3]
want = text([plain]).stdout
bad = n = 0
for f in sorted(os.listdir(d)):
    if not (f.startswith("engine-") and f.endswith(".pdf")): continue
    p = os.path.join(d, f); user, owner, perm = open(p + ".pw", encoding="utf-8").read().split("\n")[:3]
    info = lambda *a: subprocess.run(["pdfinfo", *a, p], capture_output=True, text=True)
    checks = {}
    ok_u = info("-upw", user); checks["poppler opens with the user password"] = ok_u.returncode == 0 and any(l.split() == ["Pages:", "3"] for l in ok_u.stdout.splitlines())
    checks["poppler opens with the owner password"] = info("-opw", owner).returncode == 0
    if user:
        checks["poppler refuses a wrong password"] = info("-upw", user + "x").returncode != 0
        checks["poppler refuses no password"] = info().returncode != 0
    checks["pdftotext text equals the original"] = text(["-upw", user, p]).stdout == want if user else text([p]).stdout == want
    enc = [l for l in ok_u.stdout.splitlines() if l.startswith("Encrypted")]
    if int(perm) != -4:
        checks["poppler shows copy:no"] = bool(enc) and "copy:no" in enc[0]
    r = PdfReader(p)
    checks["pypdf: user password is USER"] = r.decrypt(user) == PasswordType.USER_PASSWORD or (user == owner and r.decrypt(user) == PasswordType.OWNER_PASSWORD)
    r = PdfReader(p); checks["pypdf: owner password is OWNER"] = r.decrypt(owner) == PasswordType.OWNER_PASSWORD
    checks["pypdf: /P as written"] = int(r.trailer["/Encrypt"].get_object()["/P"]) == int(perm)
    if user:
        checks["pypdf: wrong password refused"] = PdfReader(p).decrypt(user + "x") == PasswordType.NOT_DECRYPTED
    r = PdfReader(p); r.decrypt(user)
    checks["pypdf text has page 1"] = "lockkit test page 1 of 3" in r.pages[0].extract_text()
    failed = [k for k, v in checks.items() if not v]
    n += 1; bad += bool(failed)
    print(f"pdf oracle: {f}: {enc[0].split(':', 1)[1].strip() if enc else '?'} -> {'ok' if not failed else 'FAILED: ' + ', '.join(failed)} ({len(checks)} checks)")
print(f"pdf oracle: {n} files locked by lockkit, {n - bad} pass poppler and pypdf")
sys.exit(1 if bad or not n else 0)
