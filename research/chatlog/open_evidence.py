#!/usr/bin/env python3
"""Open chatlog's evidence documents with independent readers (verify-full).

    python3 -I research/chatlog/open_evidence.py target/release/chatlog

For each fixture in apps/chatlog/tests/fixtures the CLI writes the HTML and
.xlsx evidence; then

  * hashlib's SHA-256 of the fixture is the one printed in both documents;
  * Python's html.parser finds one table row per message, with the original
    line numbers of `chatlog --list`, and no script, link or outside URL;
  * openpyxl opens the workbook: sheets 대화, 정보, 사람별, 날짜별; one row per
    message with its line numbers; doubtful rows filled yellow (FFEB9C);
  * LibreOffice (soffice --headless) converts the 대화 sheet to CSV with the
    same number of rows, when soffice is installed.

Exit 0 when everything holds.
"""
import csv
import hashlib
import html.parser
import io
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
FIX = ROOT / "apps" / "chatlog" / "tests" / "fixtures"
FILES = ["pc-ko.txt", "android-ko.txt", "ios-ko.txt", "pc-ko-cp949.txt", "android-ko.zip", "pc-en.txt", "pc.csv"]
NOW = "2026-12-09 22:00:00 (UTC+09:00)"


class Rows(html.parser.HTMLParser):
    def __init__(self):
        super().__init__()
        self.rows, self.cell, self.in_log, self.tags = [], None, False, set()

    def handle_starttag(self, tag, attrs):
        self.tags.add(tag)
        a = dict(attrs)
        if tag == "table" and a.get("class") == "log":
            self.in_log = True
        if self.in_log and tag == "td" and a.get("class") == "n":
            self.cell = ""

    def handle_endtag(self, tag):
        if tag == "td" and self.cell is not None:
            self.rows.append(self.cell)
            self.cell = None
        if tag == "table":
            self.in_log = False

    def handle_data(self, data):
        if self.cell is not None:
            self.cell += data


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    exe = sys.argv[1]
    import openpyxl

    soffice = shutil.which("soffice")
    bad = []
    with tempfile.TemporaryDirectory() as tmp:
        tmp = pathlib.Path(tmp)
        for name in FILES:
            src = FIX / name
            want = hashlib.sha256(src.read_bytes()).hexdigest()
            before = len(bad)
            h, x = tmp / (name + ".html"), tmp / (name + ".xlsx")
            subprocess.run([exe, str(src), "--now", NOW, "--html", str(h), "--xlsx", str(x)], check=True, capture_output=True)
            listed = subprocess.run([exe, str(src), "--list"], check=True, capture_output=True, text=True).stdout
            table = list(csv.reader(io.StringIO(listed), delimiter="\t", quoting=csv.QUOTE_NONE))[1:]
            lines = [r[0] if r[0] == r[1] else f"{r[0]}–{r[1]}" for r in table]
            doubtful = {r[0] for r in table if r[6]}

            text = h.read_text(encoding="utf-8")
            p = Rows()
            p.feed(text)
            if want not in text:
                bad.append(f"{name}: html lacks hashlib's {want}")
            if p.rows != lines:
                bad.append(f"{name}: html line numbers {p.rows} != {lines}")
            if p.tags & {"script", "link", "img", "iframe"} or "http:" in text or "https:" in text:
                bad.append(f"{name}: html has active or outside content")

            wb = openpyxl.load_workbook(x)
            if wb.sheetnames != ["대화", "정보", "사람별", "날짜별"]:
                bad.append(f"{name}: sheets {wb.sheetnames}")
            ws = wb["대화"]
            got = [(str(r[0].value), str(r[1].value)) for r in ws.iter_rows(min_row=2)]
            if got != [(r[0], r[1]) for r in table]:
                bad.append(f"{name}: xlsx line numbers differ")
            for r in ws.iter_rows(min_row=2):
                yellow = (r[0].fill.fgColor.rgb or "").endswith("FFEB9C")
                if yellow != (str(r[0].value) in doubtful):
                    bad.append(f"{name}: row {r[0].value} fill {r[0].fill.fgColor.rgb}")
            info = " ".join(str(c.value) for row in wb["정보"].iter_rows() for c in row if c.value is not None)
            if want not in info or NOW not in info:
                bad.append(f"{name}: 정보 sheet lacks the hash or the time")

            if soffice:
                out = tmp / "lo"
                subprocess.run(
                    [soffice, "--headless", "--convert-to", "csv:Text - txt - csv (StarCalc):44,34,76,1", "--outdir", str(out), str(x)],
                    check=True,
                    capture_output=True,
                    timeout=120,
                )
                rows = list(csv.reader((out / (x.stem + ".csv")).open(encoding="utf-8")))
                if len(rows) != len(table) + 1:
                    bad.append(f"{name}: LibreOffice reads {len(rows)} rows, want {len(table) + 1}")
            lo = ", LibreOffice rows match" if soffice else ""
            print(f"{name}: {len(table)} messages, hash {want[:16]}…, {len(doubtful)} doubtful{lo}: " + ("ok" if len(bad) == before else "FAIL"))
    if not soffice:
        print("note: soffice not found, LibreOffice check skipped")
    for b in bad:
        print("FAIL " + b)
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
