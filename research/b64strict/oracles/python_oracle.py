"""CPython base64 decoders over the corpus. Usage: python3 -I python_oracle.py CORPUS OUTDIR"""
import base64, binascii, sys

corpus, outdir = sys.argv[1], sys.argv[2]
cases = [bytes.fromhex(l.strip()) for l in open(corpus)]
calls = {
    "python": lambda s: base64.b64decode(s),
    "python-validate": lambda s: base64.b64decode(s, validate=True),
    "python-urlsafe": lambda s: base64.urlsafe_b64decode(s),
}
for name, f in calls.items():
    with open(f"{outdir}/{name}.txt", "w") as w:
        for s in cases:
            try:
                w.write(f(s).hex() + "\n")
            except (binascii.Error, ValueError):
                w.write("E\n")
print("python", sys.version.split()[0], file=sys.stderr)
