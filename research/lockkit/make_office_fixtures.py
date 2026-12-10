# Regenerates the LibreOffice-made Office fixtures of crates/lockkit/tests/data/office/
# and prints their facts lines. Uses only what is installed here: openpyxl for the
# synthetic workbook, LibreOffice (python3 + uno, research/nondev/probes6/lo_encrypt.py)
# to save it with a password. Usage: make_office_fixtures.py OUTDIR
# LibreOffice salts differ per run, so the encrypted bytes change; the facts that
# must hold are the scheme and that the plaintext opens with the same cell values.
import hashlib, os, subprocess, sys, openpyxl
out = sys.argv[1]; os.makedirs(out, exist_ok=True)
here = os.path.dirname(os.path.abspath(__file__))
lo = os.path.join(here, "..", "nondev", "probes6", "lo_encrypt.py")
wb = openpyxl.Workbook(); ws = wb.active; ws.title = "급여"
ws.append(["이름", "생년월일", "지급액"])
for i in range(200):
    ws.append([f"직원{i}", f"9{i % 10}0101", 3000000 + i])
plain = os.path.join(out, "lo-plain.xlsx"); wb.save(plain)
locked = os.path.join(out, "lo-standard.xlsx")
r = subprocess.run(["timeout", "180", sys.executable, lo, "enc", plain, locked, "900101"], capture_output=True, text=True)
if r.returncode != 0 or not os.path.exists(locked):
    sys.exit(f"LibreOffice failed: {r.stdout} {r.stderr[-400:]}")
print("lo-standard.xlsx", "900101", hashlib.sha256(open(plain, "rb").read()).hexdigest(), sep="\t")
