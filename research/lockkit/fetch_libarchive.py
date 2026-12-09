# Fetches libarchive's WinZip AES test archives (BSD-2-Clause) and decodes them to
# OUTDIR/libarchive-*.zip, the names crates/lockkit/tests/data/zip/ uses.
# Usage: fetch_libarchive.py OUTDIR   (needs network; verify-full only)
import binascii, os, sys, urllib.request
out = sys.argv[1]; os.makedirs(out, exist_ok=True)
base = "https://raw.githubusercontent.com/libarchive/libarchive/master/libarchive/test/test_read_format_zip_winzip_{}.zip.uu"
for src, name in [("aes128", "aes128"), ("aes256", "aes256"), ("aes256_stored", "aes256-stored"), ("aes256_large", "aes256-large")]:
    uu = urllib.request.urlopen(base.format(src), timeout=60).read()
    data = bytearray()
    for ln in uu.splitlines()[1:]:
        if ln.startswith(b"end") or not ln.strip(): continue
        try: data += binascii.a2b_uu(ln)
        except binascii.Error: n = (ln[0] - 32) & 63; data += binascii.a2b_uu(ln[:1 + (n * 4 + 2) // 3])
    open(os.path.join(out, f"libarchive-{name}.zip"), "wb").write(data)
print(f"fetched 4 libarchive archives into {out}")
