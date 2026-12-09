#!/usr/bin/env python3
"""Live oracles for renamer (part of `make verify-full.renamer`).

    python3 -I research/renamer/oracle.py

1. LibreOffice re-saves the .xlsx fixtures (명단.xlsx, 대응표.xlsx) as .xlsx and as CSV.
   renamer reads the same people and the same old -> new pairs from LibreOffice's .xlsx as
   from openpyxl's, and its rows equal LibreOffice's own CSV export cell for cell.
2. Python's zipfile reads `renamer zip` of a folder with Korean, NFD and copy-marked names:
   testzip passes, every member is the original file's bytes under the plan's new name,
   the UTF-8 flag is set, and the DOS time is the file's modified time at +09:00.

Uses target/debug/renamer (cargo build -p renamer). Skips step 1 when soffice is missing.
"""
import csv
import time
import hashlib
import io
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unicodedata
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
FIX = ROOT / "apps" / "renamer" / "tests" / "fixtures"
BIN = ROOT / "target" / "debug" / "renamer"


def renamer(*args):
    out = subprocess.run([str(BIN), *map(str, args)], capture_output=True, check=True)
    return out.stdout


def table(path, kind, names=None):
    args = ["table", path, "--as", kind]
    if names:
        args += ["--names", names]
    return json.loads(renamer(*args))


def libreoffice(tmp):
    soffice = shutil.which("soffice") or shutil.which("libreoffice")
    if not soffice:
        print("oracle: soffice not found, LibreOffice re-save skipped")
        return
    checked = 0
    for name, kind in (("명단.xlsx", "roster"), ("대응표.xlsx", "map")):
        src = tmp / ("src-" + kind + ".xlsx")
        shutil.copy(FIX / name, src)
        for fmt in ("xlsx", "csv:Text - txt - csv (StarCalc):44,34,76"):
            out = tmp / ("lo-" + kind)
            out.mkdir(exist_ok=True)
            subprocess.run(
                [soffice, "--headless", f"-env:UserInstallation=file://{tmp}/profile", "--convert-to", fmt, "--outdir", out, src],
                capture_output=True,
                check=True,
                timeout=180,
            )
        lo_xlsx = tmp / ("lo-" + kind) / src.name
        lo_csv = tmp / ("lo-" + kind) / (src.stem + ".csv")
        ours = table(FIX / name, kind)
        theirs = table(lo_xlsx, kind)
        key = "people" if kind == "roster" else "pairs"
        assert ours[key] == theirs[key], (name, ours[key], theirs[key])
        # rows: renamer's reading of openpyxl's file against LibreOffice's CSV
        rows = [[c.strip() for c in r] for r in csv.reader(io.StringIO(lo_csv.read_text(encoding="utf-8")))]
        rows = [r for r in rows if any(r)]
        mine = json.loads(renamer("table", FIX / name, "--as", "rows"))["rows"]
        trim = lambda r: r[: max([i + 1 for i, c in enumerate(r) if c] or [0])]
        assert [trim(r) for r in mine] == [trim(r) for r in rows], (name, mine, rows)
        checked += 1
    print(f"oracle: LibreOffice re-saved {checked} .xlsx fixtures; renamer reads the same people, pairs and rows")


def zip_oracle(tmp):
    d = tmp / "과제"
    d.mkdir()
    names = ["보고서 최종(1).hwp", "보고서 최종.hwp", unicodedata.normalize("NFD", "사진 - 복사본.JPG"), "CON.txt", "메모.txt"]
    digests = {}
    for i, n in enumerate(names):
        p = d / n
        p.write_bytes(f"{i} {n}\n".encode() * (i + 1) * 300)
        t = 1772429400 + i * 7200
        os.utime(p, (t, t))
        digests[n] = hashlib.sha256(p.read_bytes()).hexdigest()
    req = tmp / "req.json"
    req.write_text(json.dumps({"target": "windows", "rules": [{"type": "strip_copy"}, {"type": "ext_case", "case": "lower"}]}))
    plan = json.loads(renamer("plan", req, d))["plan"]
    out = tmp / "copies.zip"
    renamer("zip", req, d, "-o", out, "--zone", "+09:00")
    z = zipfile.ZipFile(out)
    assert z.testzip() is None
    got = {i.filename: i for i in z.infolist()}
    assert sorted(got) == sorted(f["to"] for f in plan["files"]), (sorted(got), plan["files"])
    for f in plan["files"]:
        info = got[f["to"]]
        assert info.flag_bits & 0x800, f["to"]
        assert hashlib.sha256(z.read(info)).hexdigest() == digests[f["from"]], f["to"]
        i = names.index(f["from"])
        t = 1772429400 + i * 7200 + 9 * 3600
        want = tuple(int(x) for x in time.strftime("%Y %m %d %H %M %S", time.gmtime(t)).split())
        assert info.date_time == want, (f["to"], info.date_time, want)
    print(f"oracle: Python zipfile reads `renamer zip`: {len(got)} members, original bytes under the planned names, UTF-8 flag, +09:00 times")


def main():
    if not BIN.exists():
        sys.exit("oracle: build target/debug/renamer first (cargo build -p renamer)")
    with tempfile.TemporaryDirectory() as t:
        tmp = pathlib.Path(t)
        libreoffice(tmp)
        zip_oracle(tmp)


if __name__ == "__main__":
    main()
