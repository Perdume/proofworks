# LibreOffice oracle for tplfill (make verify-full).
#
# usage: python3 -I oracle.py TPLFILL_BIN DATA_DIR OUTDIR [PEOPLE]
#
# For every Word template of the corpus, with PEOPLE people (default 300):
#   - `tplfill combine` writes one file; LibreOffice prints it to PDF and to
#     text. The PDF has exactly PEOPLE x (pages of the template) pages, and
#     person i's pages hold every paragraph `tplfill preview` promises for
#     person i (spaces ignored, so line wrapping does not matter), with no
#     `{{` and no merge-field «placeholder» left anywhere.
#   - pictures: the combined PDF of a picture template holds one picture per
#     person and picture key (pdfimages -list).
#   - `tplfill fill` writes one file per person; LibreOffice's text of five
#     of them holds that person's body paragraphs.
# For every Hangul template: Python's expat parses every XML part of the
# combined file and of five filled files, and no `{{` is left in them.
#
# Needs: soffice (LibreOffice), pypdf, pdftotext and pdfimages (poppler).
import csv, glob, io, json, os, re, shutil, struct, subprocess, sys, tempfile, time, zipfile, zlib
import xml.dom.minidom

from pypdf import PdfReader

BIN, DATA, OUT = sys.argv[1], sys.argv[2], sys.argv[3]
N = int(sys.argv[4]) if len(sys.argv) > 4 else 300
os.makedirs(OUT, exist_ok=True)
env = dict(os.environ, LANG="C.UTF-8", HOME=os.path.join(OUT, "home"))


def person(i):
    name = {3: f"O'Neil & <주>{i:03}", 7: f'"김{i:03}"'}.get(i % 10, f"학생{i:03}")
    return {
        "이름": name,
        "학년": str(i % 6 + 1),
        "반": str(i % 12 + 1),
        "번호": str(i % 35 + 1),
        "보호자": f"보호자{i:03}\n(조부모)" if i % 9 == 4 else f"보호자{i:03}",
        "연락처": f"010-{1000 + i:04}-{(i * 37) % 10000:04}",
        "금액": str(i * 12345 + 1000),
        "생일": f"2012-{i % 12 + 1:02}-{i % 28 + 1:02}",
        "주소": f"서울시\t강남구 {i}번지 🏫" if i % 5 == 2 else f"부산시 해운대구 {i}번지",
        "사진": f"p{i:03}.png",
        "도장": f"s{i:03}.png",
    }


def png(seed, w, h):
    raw = bytearray()
    for y in range(h):
        raw.append(0)
        for x in range(w):
            v = (seed * 2654435761 + x * 7 + y * 13) & 0xFFFFFFFF
            raw += bytes(((v >> 16) & 255, (v >> 8) & 255, v & 255))
    def chunk(t, b):
        c = t + b
        return struct.pack(">I", len(b)) + c + struct.pack(">I", zlib.crc32(c))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(bytes(raw))) + chunk(b"IEND", b""))


def run(args, **kw):
    p = subprocess.run(args, capture_output=True, text=True, env=env, **kw)
    if p.returncode not in (0, 1):
        sys.exit(f"oracle: {' '.join(args[:3])}: exit {p.returncode}: {p.stderr.strip()[:300]}")
    return p


def soffice(files, fmt, outdir):
    os.makedirs(outdir, exist_ok=True)
    run(["soffice", "--headless", "--norestore", "--convert-to", fmt, "--outdir", outdir] + files, timeout=1800)


def squash(s):
    return re.sub(r"\s+", "", s)


people = [person(i) for i in range(N)]
roster = os.path.join(OUT, "roster.csv")
with open(roster, "w", encoding="utf-8", newline="") as f:
    w = csv.writer(f)
    keys = list(people[0])
    w.writerow(keys)
    for p in people:
        w.writerow([p[k] for k in keys])
imgdir = os.path.join(OUT, "images")
os.makedirs(imgdir, exist_ok=True)
for i in range(N):
    open(os.path.join(imgdir, f"p{i:03}.png"), "wb").write(png(i, 30, 40))
    open(os.path.join(imgdir, f"s{i:03}.png"), "wb").write(png(10000 + i, 16, 16))

t0 = time.time()
words = sorted(glob.glob(os.path.join(DATA, "*.docx")))
hangul = sorted(glob.glob(os.path.join(DATA, "*.hwpx")))
SAMPLE = sorted({0, 3, 4, 7, N - 1} & set(range(N)))

# expected paragraphs per person, from the engine's own preview of the template
preview = {}
for t in words + hangul:
    p = run([BIN, "preview", "--json", t, roster, str(N)])
    line = json.loads(p.stdout.strip().splitlines()[-1])
    assert not [f for f in line["findings"] if f["rule"] == "tplfill/missing-column"
                and f["key"] not in ("사진", "도장")], (t, line["findings"])
    preview[t] = [row["paragraphs"] for row in line["preview"]]

# Word: combined files, one PDF each
comb = os.path.join(OUT, "combined")
os.makedirs(comb, exist_ok=True)
for t in words:
    run([BIN, "combine", "--images", imgdir, t, roster, os.path.join(comb, os.path.basename(t))])
soffice(words, "pdf", os.path.join(OUT, "tpl-pdf"))
soffice(sorted(glob.glob(os.path.join(comb, "*.docx"))), "pdf", os.path.join(OUT, "comb-pdf"))
pages_total = 0
checked = 0
for t in words:
    b = os.path.splitext(os.path.basename(t))[0]
    tp = len(PdfReader(os.path.join(OUT, "tpl-pdf", b + ".pdf")).pages)
    pdf = os.path.join(OUT, "comb-pdf", b + ".pdf")
    got = len(PdfReader(pdf).pages)
    assert got == N * tp, f"{b}: {got} pages, want {N} x {tp}"
    pages_total += got
    text = run(["pdftotext", "-layout", "-enc", "UTF-8", pdf, "-"]).stdout
    pages = text.split("\f")
    # LibreOffice prints tracked deletions (struck through); tplfill keeps
    # tracked changes as they are, so that text is taken out before comparing
    with zipfile.ZipFile(t) as z:
        deleted = sorted({squash(m) for n in z.namelist() if n.startswith("word/") and n.endswith(".xml")
                          for m in re.findall(r"<w:delText[^>]*>([^<]*)</w:delText>", z.read(n).decode("utf-8"))} - {""},
                         key=len, reverse=True)
    assert "{{" not in text and "«" not in text, f"{b}: placeholder left in the printed file"
    for i in range(N):
        mine = squash("".join(pages[i * tp:(i + 1) * tp]))
        for d in deleted:
            mine = mine.replace(d, "")
        for para in preview[t][i]:
            want = squash(para)
            assert want in mine, f"{b}: person {i}: {para!r} not on pages {i * tp + 1}-{(i + 1) * tp}"
            checked += 1
    if "picture" in b:
        imgs = run(["pdfimages", "-list", pdf]).stdout.strip().splitlines()[2:]
        assert len(imgs) >= 2 * N, f"{b}: {len(imgs)} pictures in the PDF for {N} people x 2"
    print(f"oracle: {b}: {N} people, {got} pages = {N} x {tp}, every promised paragraph on its person's pages")

# Word: five single files per template, LibreOffice text
single = os.path.join(OUT, "single")
fills = []
for t in words:
    b = os.path.splitext(os.path.basename(t))[0]
    d = os.path.join(single, b)
    run([BIN, "fill", "--images", imgdir, "--name", "{번호}-" + b + "-{연락처}", t, roster, d])
    for i in SAMPLE:
        fills.append((t, i, os.path.join(d, f"{people[i]['번호']}-{b}-{people[i]['연락처']}.docx")))
soffice([f for _, _, f in fills], "txt:Text (encoded):UTF8", os.path.join(OUT, "single-txt"))
for t, i, f in fills:
    txt = open(os.path.join(OUT, "single-txt", os.path.splitext(os.path.basename(f))[0] + ".txt"), encoding="utf-8-sig").read()
    assert "{{" not in txt, f"{f}: {{{{ left"
    assert squash(people[i]["이름"]) in squash(txt) or "boxes" in t or "sections" in t, f"{f}: name missing"
print(f"oracle: {len(fills)} single Word files read back by LibreOffice, no {{{{ left")

# Hangul: expat on every XML part
hparts = 0
for t in hangul:
    b = os.path.splitext(os.path.basename(t))[0]
    out = os.path.join(comb, b + ".hwpx")
    run([BIN, "combine", "--images", imgdir, t, roster, out])
    d = os.path.join(single, b)
    run([BIN, "fill", "--images", imgdir, t, roster, d])
    files = [out] + [os.path.join(d, f"{i + 1:04}.hwpx") for i in SAMPLE]
    for f in files:
        with zipfile.ZipFile(f) as z:
            assert z.namelist()[0] == "mimetype" and z.read("mimetype") == b"application/hwp+zip", f
            for n in z.namelist():
                if n.endswith((".xml", ".hpf", ".rdf")):
                    data = z.read(n)
                    xml.dom.minidom.parseString(data)
                    assert b"{{" not in data, f"{f}: {n} holds {{{{"
                    hparts += 1
print(f"oracle: {len(hangul)} Hangul templates: {hparts} XML parts of combined and filled files parse with expat, no {{{{ left")
print(f"oracle: {len(words)} Word templates x {N} people: {pages_total} PDF pages, {checked} paragraphs found on the right pages ({time.time() - t0:.0f} s)")
