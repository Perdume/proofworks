# Makes the committed fixtures in crates/cfbkit/tests/data and records what LibreOffice's own
# compound file reader sees in them (expected.tsv). Run from anywhere; needs LibreOffice and openpyxl.
#   python3 -I research/cfbkit/make_fixtures.py
# lo-*.xls/.doc/.xlsx come from LibreOffice (so they differ byte for byte on every run: the
# expectations are re-recorded with them); py-v3.cfb and py-v4.cfb come from pycfb.py, an
# independent writer, and are the same on every run. LibreOffice cannot read 4096-byte
# sectors, so py-v4.cfb's expectation comes from pycfb's own reader and equals py-v3.cfb's.
import os, random, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import openpyxl
from lo import LO, show
from pycfb import write_cfb, read_cfb

DATA = os.path.join(HERE, "..", "..", "crates", "cfbkit", "tests", "data")


def py_map():
    r = random.Random(20261209)
    m = {
        "\x05SummaryInformation": bytes(r.randrange(256) for _ in range(236)),
        "Workbook": bytes(r.randrange(256) for _ in range(9_100)),
        "Small": "작은 스트림".encode("utf-8"),
        "Empty": b"",
        "\x06DataSpaces/Version": bytes(r.randrange(256) for _ in range(76)),
        "\x06DataSpaces/DataSpaceInfo/StrongEncryptionDataSpace": bytes(r.randrange(256) for _ in range(64)),
        "\x06DataSpaces/TransformInfo/StrongEncryptionTransform/\x06Primary": bytes(r.randrange(256) for _ in range(200)),
        "한글/본문": "가나다라".encode("utf-16-le") * 1100,
    }
    return m, ["Storage Only"]


def listing_from_map(streams, storages):
    import hashlib
    out = [(show(p), len(d), hashlib.sha256(d).hexdigest()) for p, d in streams.items()]
    dirs = set(storages)
    for p in list(streams) + list(storages):
        parts = p.split("/")
        for k in range(1, len(parts)):
            dirs.add("/".join(parts[:k]))
    out += [(show(d) + "/", None, None) for d in dirs]
    return sorted(out)


def main():
    os.makedirs(DATA, exist_ok=True)
    tmp = tempfile.mkdtemp()
    wb = openpyxl.Workbook(); ws = wb.active; ws.title = "명단"
    ws.append(["번호", "이름", "부서", "금액", "비고"])
    r = random.Random(7)
    for i in range(300):
        ws.append([i + 1, f"직원{i:03d}", ["총무", "회계", "영업"][i % 3], 1_000_000 + i * 1234, "메모, \"따옴표\"" if i % 50 == 0 else ""])
    src = os.path.join(tmp, "sheet.xlsx"); wb.save(src)
    m, st = py_map()
    for v in (3, 4):
        open(os.path.join(DATA, f"py-v{v}.cfb"), "wb").write(write_cfb(m, v, st))
    rows = []
    with LO() as lo:
        doc = lo.load(src)
        lo.store(doc, os.path.join(DATA, "lo-sheet.xls"), "MS Excel 97")
        lo.store(doc, os.path.join(DATA, "lo-locked.xlsx"), "Calc MS Excel 2007 XML", password="900101")
        doc.close(True)
        doc = lo.new("swriter")
        doc.getText().setString("안녕하세요.\n복합 문서(CFB) 시험용 편지입니다.\nThird line, ASCII only.")
        lo.store(doc, os.path.join(DATA, "lo-letter.doc"), "MS Word 97")
        doc.close(True)
        for name in ["lo-sheet.xls", "lo-letter.doc", "lo-locked.xlsx", "py-v3.cfb"]:
            for p, size, sha in lo.ls(os.path.join(DATA, name)):
                rows.append((name, p, size, sha))
    s, stg = read_cfb(open(os.path.join(DATA, "py-v4.cfb"), "rb").read())
    assert s == m and stg >= set(st)
    rows += [("py-v4.cfb", p, size, sha) for p, size, sha in listing_from_map(m, st)]
    assert [r[1:] for r in rows if r[0] == "py-v4.cfb"] == [r[1:] for r in rows if r[0] == "py-v3.cfb"], "LibreOffice reads py-v3 as written"
    with open(os.path.join(DATA, "expected.tsv"), "w", encoding="utf-8") as f:
        f.write("# fixture\tpath\tsize\tsha256 -- recorded by research/cfbkit/make_fixtures.py (LibreOffice OLESimpleStorage; py-v4 by pycfb)\n")
        for name, p, size, sha in rows:
            f.write(f"{name}\t{p}\t{'-' if size is None else size}\t{sha or '-'}\n")
    print(f"{len(rows)} rows for {len(set(r[0] for r in rows))} fixtures in {os.path.relpath(DATA)}")


if __name__ == "__main__":
    main()
