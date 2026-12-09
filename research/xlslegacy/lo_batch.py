#!/usr/bin/env python3
"""Saves workbooks through one LibreOffice process (Python-UNO), recalculating every formula
first so that the cached results in each saved file are LibreOffice's own and the same in
every format (a file written by openpyxl has formulas without results).

    python3 lo_batch.py OUT_DIR EXT:FILTER[:PASSWORD] [EXT:FILTER ...] -- FILE...

    python3 lo_batch.py out xls:"MS Excel 97" xlsx:"Calc MS Excel 2007 XML" -- in/*.xlsx
    python3 lo_batch.py out xls:"MS Excel 97":secret -- in/plain.xlsx   (a password)

Each FILE is saved as OUT_DIR/<stem>.<EXT> for every target. Prints one line per failure.
"""
import os
import subprocess
import sys
import time

import uno
from com.sun.star.beans import PropertyValue

PORT = 2093


def prop(n, v):
    p = PropertyValue()
    p.Name, p.Value = n, v
    return p


def main():
    args = sys.argv[1:]
    sep = args.index("--")
    out, targets, files = args[0], args[1:sep], args[sep + 1:]
    os.makedirs(out, exist_ok=True)
    specs = []
    for t in targets:
        parts = t.split(":")
        specs.append((parts[0], parts[1], parts[2] if len(parts) > 2 else None))
    proc = subprocess.Popen(["soffice", "--headless", "--invisible", "--norestore",
                             "-env:UserInstallation=file:///tmp/xlslegacy_uno_profile",
                             f"--accept=socket,host=127.0.0.1,port={PORT};urp;"],
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    bad = 0
    try:
        ctx = uno.getComponentContext()
        res = ctx.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", ctx)
        c = None
        for _ in range(120):
            try:
                c = res.resolve(f"uno:socket,host=127.0.0.1,port={PORT};urp;StarOffice.ComponentContext")
                break
            except Exception:
                time.sleep(0.5)
        desk = c.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", c)
        for f in files:
            stem = os.path.splitext(os.path.basename(f))[0]
            try:
                doc = desk.loadComponentFromURL(uno.systemPathToFileUrl(os.path.abspath(f)), "_blank", 0,
                                                (prop("Hidden", True),))
                doc.calculateAll()
                for ext, flt, pw in specs:
                    dst = os.path.join(out, f"{stem}.{ext}")
                    opts = [prop("FilterName", flt), prop("Overwrite", True)]
                    if pw:
                        opts.append(prop("Password", pw))
                    doc.storeToURL(uno.systemPathToFileUrl(os.path.abspath(dst)), tuple(opts))
                doc.close(True)
            except Exception as e:  # keep going: the oracle reports missing outputs
                bad += 1
                print(f"lo_batch: {f}: {e}", file=sys.stderr)
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=30)
        except subprocess.TimeoutExpired:
            proc.kill()
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
