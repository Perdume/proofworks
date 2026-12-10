# The live oracle gate of cfbkit (make verify-full): LibreOffice, already installed, reads
# every file cfbkit writes, and cfbkit reads files made by LibreOffice, Excel, Word and others.
#   python3 -I research/cfbkit/gate.py <cfbkit binary> <samples dir> <work dir>
# Checks, each printed with its result:
#  1. listing: cfbkit lists the same streams (path, size, SHA-256) and storages as LibreOffice's
#     own reader, for public samples and for files LibreOffice makes now (.xls, .doc, .ppt,
#     encrypted .xlsx, a 7 MB+ .xls); the committed fixtures still list as expected.tsv says.
#  2. rewrite: every such file read and written again by cfbkit lists the same in LibreOffice
#     and in pycfb (an independent reader), and opens with the same content: .xls -> CSV,
#     .doc -> text, .ppt -> slide text, encrypted files with their password -> CSV/text.
#  3. written from scratch with `cfbkit pack`: small streams only (.doc), large only (.xls with
#     just Workbook), mixed (.xls), nested storages (Word's encrypted .docx), 7 MB+ with DIFAT
#     sectors (.xls and an Agile-encrypted workbook, the P16b way), synthetic trees.
#  4. the exact bytes the quick gate pins (target/cfbkit-written/*.cfb) list as written.
import csv, hashlib, io, os, random, shutil, subprocess, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from lo import LO, show
from pycfb import read_cfb
from agile import agile, tiny_xlsx

BIN, SAMPLES, WORK = (os.path.abspath(a) for a in sys.argv[1:4])
ROOT = os.path.join(HERE, "..", "..")
FAILS = []


def check(ok, what):
    print(("ok   " if ok else "FAIL ") + what, flush=True)
    if not ok:
        FAILS.append(what)


def run(*args):
    return subprocess.run([BIN, *args], capture_output=True)


def unname(n):
    out, i, b = bytearray(), 0, n.encode("utf-8")
    while i < len(b):
        if b[i] == 0x25 and i + 2 < len(b) and all(chr(c) in "0123456789abcdefABCDEF" for c in b[i + 1:i + 3]):
            out.append(int(b[i + 1:i + 3], 16)); i += 3
        else:
            out.append(b[i]); i += 1
    return out.decode("utf-8")


def cfb_ls(path):
    """cfbkit's listing of a file, through `cfbkit extract`: [(shown path, size, sha256)]."""
    d = os.path.join(WORK, "x"); shutil.rmtree(d, ignore_errors=True)
    r = run("extract", path, d)
    if r.returncode != 0:
        return "extract failed: " + r.stderr.decode()
    rows = []
    for top, dirs, files in os.walk(d):
        rel = os.path.relpath(top, d)
        prefix = "" if rel == "." else "/".join(unname(p) for p in rel.split(os.sep)) + "/"
        rows += [(show(prefix + unname(x)) + "/", None, None) for x in dirs]
        for f in files:
            data = open(os.path.join(top, f), "rb").read()
            rows.append((show(prefix + unname(f)), len(data), hashlib.sha256(data).hexdigest()))
    return sorted(rows)


def py_ls(path):
    s, st = read_cfb(open(path, "rb").read())
    rows = [(show(p), len(d), hashlib.sha256(d).hexdigest()) for p, d in s.items()]
    return sorted(rows + [(show(p) + "/", None, None) for p in st])


def lo_ls(path):
    try:
        return lo.ls(path)
    except Exception as e:
        return f"LibreOffice cannot read it: {str(e)[:120]}"


def text_of(path, password=None):
    """What a person sees: CSV of the first sheet, document text, or slide text."""
    try:
        doc = lo.load(path, password)
    except Exception:
        return None
    if doc is None:
        return None
    try:
        if doc.supportsService("com.sun.star.sheet.SpreadsheetDocument"):
            out = os.path.join(WORK, "t.csv")
            lo.store(doc, out, "Text - txt - csv (StarCalc)", options="44,34,76")
            return open(out, encoding="utf-8").read()
        if doc.supportsService("com.sun.star.presentation.PresentationDocument"):
            pages = doc.getDrawPages()
            return "\n".join(pages.getByIndex(i).getByIndex(k).getString()
                             for i in range(pages.getCount()) for k in range(pages.getByIndex(i).getCount())
                             if hasattr(pages.getByIndex(i).getByIndex(k), "getString"))
        return doc.getText().getString()
    finally:
        doc.close(True)


def rewrite_checks(name, path, password=None, lo_reads=True, want=None):
    """cfbkit reads `path` like LibreOffice does, writes it again, and LibreOffice opens the copy the same."""
    want = want if want is not None else lo_ls(path)
    got = cfb_ls(path)
    check(got == want, f"listing  {name}: cfbkit == LibreOffice ({len(got) if isinstance(got, list) else got} entries)")
    out = os.path.join(WORK, "rw-" + name)
    r = run("rewrite", path, out)
    check(r.returncode == 0, f"rewrite  {name}: cfbkit rewrite exit 0 {r.stderr.decode().strip()}")
    if r.returncode:
        return
    again = os.path.join(WORK, "rw2-" + name)
    run("rewrite", out, again)
    check(open(again, "rb").read() == open(out, "rb").read(), f"rewrite  {name}: rewriting the copy gives the same bytes")
    check(lo_ls(out) == want, f"rewrite  {name}: LibreOffice lists the copy like the original")
    check(py_ls(out) == want, f"rewrite  {name}: pycfb (independent reader) lists the copy like the original")
    if lo_reads:
        a, b = text_of(path, password), text_of(out, password)
        check(a is not None and a == b, f"rewrite  {name}: LibreOffice opens the copy{' with the password' if password else ''} with the same content ({len(a or '')} chars)")


def pack_checks(name, tree, ref_path, password=None, small_only=False, ref_password="same"):
    """Packs the folder `tree` with cfbkit and opens the result in LibreOffice."""
    out = os.path.join(WORK, "pk-" + name)
    r = run("pack", tree, out)
    check(r.returncode == 0, f"pack     {name}: cfbkit pack exit 0 {r.stderr.decode().strip()}")
    ls = lo_ls(out)
    check(ls == cfb_ls(out), f"pack     {name}: LibreOffice lists what cfbkit wrote ({len(ls) if isinstance(ls, list) else ls} entries)")
    if small_only:
        check(all(s is None or s < 4096 for _, s, _ in ls), f"pack     {name}: every stream is under 4096 bytes (mini stream only)")
    a, b = text_of(ref_path, password if ref_password == "same" else ref_password), text_of(out, password)
    check(a is not None and a == b, f"pack     {name}: LibreOffice opens it{' with the password' if password else ''} with the reference content ({len(a or '')} chars)")
    if password:
        check(text_of(out, password + "x") is None, f"pack     {name}: a wrong password is refused")
    return out


def tree_dir(name, streams, storages=()):
    d = os.path.join(WORK, "tree-" + name); shutil.rmtree(d, ignore_errors=True); os.makedirs(d)
    fn = lambda p: os.path.join(d, *[("".join(f"%{ord(c):02X}" if ord(c) < 0x20 or c in '%<>:"\\|?*\x7f' else c for c in part)) for part in p.split("/")])
    for s in storages:
        os.makedirs(fn(s), exist_ok=True)
    for p, data in streams.items():
        os.makedirs(os.path.dirname(fn(p)), exist_ok=True)
        open(fn(p), "wb").write(data)
    return d


def main():
    global lo
    os.makedirs(WORK, exist_ok=True)
    samples = {l.split("\t")[0]: l.split("\t") for l in open(os.path.join(HERE, "samples.tsv"), encoding="utf-8") if not l.startswith("#")}
    with LO() as lo:
        # 1-2. Public samples.
        for name in samples:
            p = os.path.join(SAMPLES, name)
            if name == "BlockSize4096.zvi":
                rewrite_checks(name, p, lo_reads=False, want=lo_ls(os.path.join(SAMPLES, "BlockSize512.zvi")))
            elif name.endswith(("zvi", "qwp")):
                rewrite_checks(name, p, lo_reads=False)
            else:
                rewrite_checks(name, p, password="Password1234_" if "password" in name else None)
        # Committed fixtures: LibreOffice still reads them as recorded.
        exp = {}
        for line in open(os.path.join(ROOT, "crates/cfbkit/tests/data/expected.tsv"), encoding="utf-8"):
            if not line.startswith("#"):
                f, p, size, sha = line.rstrip("\n").split("\t")
                exp.setdefault(f, []).append((p, None if size == "-" else int(size), None if sha == "-" else sha))
        for f, rows in exp.items():
            path = os.path.join(ROOT, "crates/cfbkit/tests/data", f)
            if f.endswith("v4.cfb"):
                check(py_ls(path) == sorted(rows), f"fixture  {f}: pycfb lists it as expected.tsv says")
            else:
                check(lo_ls(path) == sorted(rows), f"fixture  {f}: LibreOffice lists it as expected.tsv says")

        # Fresh files from LibreOffice.
        import openpyxl
        wb = openpyxl.Workbook(); ws = wb.active; ws.title = "명단"; r = random.Random(1)
        ws.append(["번호", "이름", "금액", "비고"])
        for i in range(400):
            ws.append([i, f"이름{i}", r.randrange(10 ** 7) / 100, "쉼표, \"따옴표\"" if i % 40 == 0 else ""])
        src = os.path.join(WORK, "sheet.xlsx"); wb.save(src)
        doc = lo.load(src)
        lo.store(doc, os.path.join(WORK, "sheet.xls"), "MS Excel 97")
        lo.store(doc, os.path.join(WORK, "locked.xlsx"), "Calc MS Excel 2007 XML", password="900101")
        doc.close(True)
        doc = lo.new("swriter"); doc.getText().setString("안녕하세요.\n두 번째 줄: 복합 문서 시험.\nThird line.")
        lo.store(doc, os.path.join(WORK, "letter.doc"), "MS Word 97"); doc.close(True)
        doc = lo.new("simpress"); pg = doc.getDrawPages().getByIndex(0)
        from com.sun.star.awt import Point, Size
        sh = doc.createInstance("com.sun.star.drawing.TextShape"); sh.setPosition(Point(2000, 2000)); sh.setSize(Size(15000, 3000))
        pg.add(sh); sh.setString("분기 보고 — 복합 문서 시험")
        lo.store(doc, os.path.join(WORK, "slides.ppt"), "MS PowerPoint 97"); doc.close(True)
        big_csv = os.path.join(WORK, "big.csv")
        with open(big_csv, "w", newline="") as f:
            w = csv.writer(f)
            for i in range(65_000):
                w.writerow([f"{r.random():.15f}" for _ in range(8)])
        doc = lo.load(big_csv); lo.store(doc, os.path.join(WORK, "big.xls"), "MS Excel 97"); doc.close(True)
        for name, pw in [("sheet.xls", None), ("letter.doc", None), ("slides.ppt", None), ("locked.xlsx", "900101"), ("big.xls", None)]:
            rewrite_checks("lo-" + name, os.path.join(WORK, name), password=pw)
        nfat = int.from_bytes(open(os.path.join(WORK, "rw-lo-big.xls"), "rb").read()[44:48], "little")
        ndif = int.from_bytes(open(os.path.join(WORK, "rw-lo-big.xls"), "rb").read()[72:76], "little")
        check(ndif >= 1, f"rewrite  lo-big.xls: {os.path.getsize(os.path.join(WORK, 'rw-lo-big.xls')) / 1e6:.1f} MB copy uses {nfat} FAT and {ndif} DIFAT sectors")

        # 3. Written from scratch.
        def extracted(path, keep=None):
            d = os.path.join(WORK, "ex-" + os.path.basename(path)); shutil.rmtree(d, ignore_errors=True)
            run("extract", path, d)
            if keep:
                for f in os.listdir(d):
                    if f not in keep:
                        p = os.path.join(d, f); shutil.rmtree(p) if os.path.isdir(p) else os.remove(p)
            return d
        pack_checks("small-only.doc", extracted(os.path.join(WORK, "letter.doc")), os.path.join(WORK, "letter.doc"), small_only=True)
        pack_checks("large-only.xls", extracted(os.path.join(WORK, "sheet.xls"), keep={"Workbook"}), os.path.join(WORK, "sheet.xls"))
        pack_checks("mixed.xls", extracted(os.path.join(WORK, "sheet.xls")), os.path.join(WORK, "sheet.xls"))
        pack_checks("nested.docx", extracted(os.path.join(SAMPLES, "example_password.docx")),
                    os.path.join(SAMPLES, "example_password.docx"), password="Password1234_")
        pack_checks("difat.xls", extracted(os.path.join(WORK, "big.xls")), os.path.join(WORK, "big.xls"))
        rows = [["이름", "금액", "날짜"], ["홍길동", 1000, "2026-12-09"], ["김철수", 2500.5, "x"]]
        ref = os.path.join(WORK, "plain.xlsx"); open(ref, "wb").write(tiny_xlsx(rows))
        for label, filler in [("agile-small", 0), ("agile", 30_000), ("agile-difat", 8_000_000)]:
            info, pkg = agile(tiny_xlsx(rows, filler), "pw-900101")
            out = pack_checks(label + ".xlsx", tree_dir(label, {"EncryptionInfo": info, "EncryptedPackage": pkg}), ref,
                              password="pw-900101", small_only=filler == 0, ref_password=None)
            if filler > 7_000_000:
                b = open(out, "rb").read()
                check(int.from_bytes(b[72:76], "little") >= 1, f"pack     {label}.xlsx: {len(b) / 1e6:.1f} MB with DIFAT sectors")
        # Synthetic trees: deep, wide, empty storages, empty streams, odd names, 4095/4096/4097 bytes.
        r = random.Random(5)
        streams = {"a/b/c/d/e/f/g/leaf": b"deep", "Empty": b"", "\x05OddName": b"x" * 4095,
                   "edge4096": bytes(4096), "edge4097": bytes(r.randrange(256) for _ in range(4097)),
                   "한글 이름/값": "값".encode("utf-8") * 100, "%percent": b"%", "<?>|*": b"windows-unsafe"}
        streams.update({f"wide/{i:04d}": bytes(r.randrange(256) for _ in range(i * 13 % 6000)) for i in range(300)})
        d = tree_dir("synthetic", streams, storages=["Empty Storage", "a/b/Also Empty"])
        out = os.path.join(WORK, "pk-synthetic.cfb"); run("pack", d, out)
        want = sorted([(show(p), len(v), hashlib.sha256(v).hexdigest()) for p, v in streams.items()] +
                      [(show(s) + "/", None, None) for s in {"a", "a/b", "a/b/c", "a/b/c/d", "a/b/c/d/e", "a/b/c/d/e/f", "a/b/c/d/e/f/g",
                                                              "한글 이름", "wide", "Empty Storage", "a/b/Also Empty"}])
        check(lo_ls(out) == want, f"pack     synthetic: LibreOffice lists {len(want)} entries as written (8 deep, 300 wide, empty storages)")
        big = {f"s{i}": os.urandom(r.randrange(3_000_000)) for i in range(6)}
        big.update({f"m{i}": os.urandom(r.randrange(4096)) for i in range(200)})
        d = tree_dir("synthetic-big", big)
        out = os.path.join(WORK, "pk-synthetic-big.cfb"); run("pack", d, out)
        want = sorted((show(p), len(v), hashlib.sha256(v).hexdigest()) for p, v in big.items())
        b = open(out, "rb").read()
        check(lo_ls(out) == want, f"pack     synthetic-big: LibreOffice lists {len(want)} streams of a {len(b) / 1e6:.1f} MB file ({int.from_bytes(b[72:76], 'little')} DIFAT sectors)")

        # 4. The pinned outputs of the quick gate.
        wdir = os.path.join(ROOT, "target", "cfbkit-written")
        for f in sorted(os.listdir(wdir)):
            if f.endswith(".cfb"):
                want = [tuple(None if x == "-" else (int(x) if i == 1 else x) for i, x in enumerate(l.rstrip("\n").split("\t")))
                        for l in open(os.path.join(wdir, f[:-4] + ".tsv"), encoding="utf-8")]
                check(lo_ls(os.path.join(wdir, f)) == sorted(want), f"pinned   {f}: LibreOffice lists the bytes the quick gate pins")
    print(f"gate: {len(FAILS)} failed" if FAILS else "gate: all checks passed")
    sys.exit(1 if FAILS else 0)


main()
