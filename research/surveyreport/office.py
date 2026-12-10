"""LibreOffice opens what the page downloaded (verify-full).

    python3 -I office.py DIR

DIR holds surveyK.docx, surveyK.xlsx, surveyK.hwpx and surveyK.json (the CLI's
analysis for the same settings), K = 1..3, written by the browser test
(apps/surveyreport/tests/e2e.js with SURVEYREPORT_KEEP=DIR). LibreOffice
(headless soffice):
  * converts the .docx to PDF, and pdftotext reads it back: the report title,
    respondents, every question title, every row of every counted question
    (label, count, percentages, in one line), the means, the cross tables'
    group rows, the masked count; no phone number unmasked;
  * converts every sheet of the .xlsx to CSV: every question sheet's rows and
    the 교차표 counts = the analysis.
LibreOffice 24.2 has no .hwpx import filter ("source file could not be
loaded"); the .hwpx is checked by hwpxwrite's package rules and read back by
doctext in `cargo test`, and its text by oracle.py.
Exit 77 when soffice or pdftotext is missing (the caller reports the skip).
"""
import csv
import glob
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

PHONE = re.compile(r"(?<!\d)01[016789][- ]?\d{3,4}[- ]?\d{4}(?!\d)")


def squash(s):
    return re.sub(r"\s+", "", s)


def bare(t):
    return re.sub(r"^\s*\d+[.)]\s*", "", t)


def convert(soffice, prof, src, conv, outdir):
    env = dict(os.environ, LANG="C.UTF-8")
    subprocess.run([soffice, f"-env:UserInstallation={prof}", "--headless", "--convert-to", conv, "--outdir", outdir, src],
                   check=True, capture_output=True, timeout=300, env=env)


def check_docx(raw, a, fails, name):
    lines = [squash(l) for l in raw]
    text = "".join(lines)
    def need(s, what):
        if squash(s) not in text:
            fails.append(f"{name}.docx: {what} '{s}' not found")
    need(a["title"], "title")
    need(f"응답자 {a['respondents']}명", "respondents")
    need(f"개인정보 {a['masked']}건", "masked count")
    rows = 0
    for q in a["questions"]:
        need(bare(q["grid"]["stem"] if q.get("grid") else q["title"]), "question")
        if q["kind"] == "grid":
            need(q["grid"]["row"] + str(q["rows"][0]["count"]), "grid row")
            continue
        for r in q["rows"] or []:
            cells = [r["label"], str(r["count"]), r["pct"]] + ([r["pct_mentions"]] if "pct_mentions" in r else [])
            want = squash("".join(cells))
            if not any(l.startswith(want) for l in lines):
                fails.append(f"{name}.docx: row {cells} of {q['title']} not found")
            rows += 1
        if q["stats"]:
            need(("평균" + q["stats"]["mean"]), "mean")
    # cross rows: narrow cells wrap ("1" / "학년", "44" / "(29.5%)"), so a row is
    # its counts then its base, in order, among the numbers of one line
    # (percentages in brackets left out)
    nums = [re.findall(r"\d+(?:\.\d+)?", re.sub(r"\(\s*\d+(?:\.\d+)?%\s*\)", "", l)) for l in raw]
    for t in a["cross"]["tables"] if a.get("cross") else []:
        for r in t["rows"]:
            want = [str(c) for c in r["counts"]] + [str(r["base"])]
            if not any(want == n[i:i + len(want)] for n in nums for i in range(len(n))):
                fails.append(f"{name}.docx: cross row {t['title']} × {r['group']} {want} not found")
            rows += 1
    # phone numbers: in the text as written (cells not run together)
    for l in raw:
        for m in PHONE.finditer(l):
            fails.append(f"{name}.docx: a phone number is not masked: {m.group(0)}")
    return rows


def check_xlsx(sheets, a, fails, name):
    rows = 0
    for q in a["questions"]:
        if not q["rows"] or q["kind"] == "grid":
            continue
        sheet = next((v for k, v in sheets.items() if k.endswith(q["title"][:31]) or k == q["title"][:31]), None)
        if sheet is None:
            fails.append(f"{name}.xlsx: no sheet for {q['title']}")
            continue
        by = {r[0]: r for r in sheet if r}
        for r in q["rows"]:
            x = by.get(r["label"])
            if not x or int(x[1]) != r["count"] or abs(float(x[2]) - float(r["pct"])) > 1e-9:
                fails.append(f"{name}.xlsx: {q['title']} {r['label']}: {x}")
            rows += 1
    cross = sheets.get("교차표", [])
    for t in a["cross"]["tables"] if a.get("cross") else []:
        if not t["labels"]:
            continue
        at = next((i for i, r in enumerate(cross) if r[:2] == [t["title"], "응답 수"]), None)
        if at is None:
            fails.append(f"{name}.xlsx: 교차표 block {t['title']} missing")
            continue
        for k, r in enumerate(t["rows"]):
            x = cross[at + 2 + k]
            if x[0] != r["group"] or [int(v) for v in x[1:1 + len(t["labels"])]] != r["counts"]:
                fails.append(f"{name}.xlsx: 교차표 {t['title']} {x}")
            rows += 1
    return rows


def main():
    d = sys.argv[1]
    soffice = shutil.which("soffice") or shutil.which("libreoffice")
    if not soffice or not shutil.which("pdftotext"):
        sys.exit(77)
    names = sorted(os.path.basename(p)[:-5] for p in glob.glob(os.path.join(d, "survey*.json")))
    if not names:
        sys.exit(f"surveyreport office: no surveyK.json in {d}")
    fails = []
    docx_rows = xlsx_rows = 0
    with tempfile.TemporaryDirectory() as t:
        prof = "file://" + os.path.join(t, "profile")
        for name in names:
            a = json.load(open(os.path.join(d, name + ".json"), encoding="utf-8"))
            for ext in ("docx", "xlsx"):
                shutil.copy(os.path.join(d, f"{name}.{ext}"), os.path.join(t, f"{name}.{ext}"))
            convert(soffice, prof, os.path.join(t, name + ".docx"), "pdf", t)
            subprocess.run(["pdftotext", "-layout", "-enc", "UTF-8", os.path.join(t, name + ".pdf"), os.path.join(t, name + ".txt")], check=True)
            raw = open(os.path.join(t, name + ".txt"), encoding="utf-8").read().splitlines()
            docx_rows += check_docx(raw, a, fails, name)
            out = os.path.join(t, name + "-csv")
            os.makedirs(out)
            convert(soffice, prof, os.path.join(t, name + ".xlsx"), "csv:Text - txt - csv (StarCalc):44,34,76,1,,0,false,true,false,false,false,-1", out)
            sheets = {}
            for p in glob.glob(os.path.join(out, "*.csv")):
                sheet = os.path.basename(p)[len(name) + 1:-4]
                with open(p, encoding="utf-8") as f:
                    sheets[sheet] = [r for r in csv.reader(f)]
            if "요약" not in sheets or "원자료" not in sheets:
                fails.append(f"{name}.xlsx: LibreOffice sheets {sorted(sheets)}")
            xlsx_rows += check_xlsx(sheets, a, fails, name)
    if fails:
        for f in fails[:30]:
            print("  " + f)
        sys.exit(f"surveyreport office: {len(fails)} problems")
    print(f"surveyreport office: LibreOffice reads the page's .docx ({len(names)} reports → PDF → pdftotext: titles, {docx_rows} table rows, "
          f"means, masked count, no phone number) and .xlsx (every sheet → CSV: {xlsx_rows} rows = the analysis); "
          f".hwpx has no LibreOffice filter (checked by hwpxwrite + doctext in cargo test)")


if __name__ == "__main__":
    main()
