#!/usr/bin/env python3
"""LibreOffice's own accepted and rejected readings of documents with tracked changes.

    lo_revisions.py OUT.jsonl FILE...

Starts LibreOffice headless, opens each file, runs Edit > Track Changes >
Accept All (or Reject All) through the dispatcher, and writes what Writer then
holds: one JSON line per file and reading, {"file", "reading", "blocks"}, with
blocks [["p", outline_level, list_label, text] | ["table", rows]] in body order
(headers, footers and notes left out). This is LibreOffice's model after the
change, read through UNO, independent of doctext.
"""

import json
import os
import subprocess
import sys
import tempfile
import time

import uno
from com.sun.star.beans import PropertyValue


def pv(name, value):
    p = PropertyValue()
    p.Name, p.Value = name, value
    return p


def connect():
    profile = tempfile.mkdtemp(prefix="lo-rev-")
    name = "lorev%d" % os.getpid()
    proc = subprocess.Popen(
        ["soffice", "--headless", "--invisible", "--norestore", "--nologo", "--nodefault",
         "--accept=pipe,name=%s;urp;" % name, "-env:UserInstallation=file://" + profile],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    local = uno.getComponentContext()
    resolver = local.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", local)
    for _ in range(120):
        try:
            ctx = resolver.resolve("uno:pipe,name=%s;urp;StarOffice.ComponentContext" % name)
            return proc, ctx
        except Exception:
            time.sleep(0.5)
    proc.kill()
    sys.exit("lo_revisions: LibreOffice did not start")


def cells(table):
    rows = []
    for r in range(table.Rows.Count):
        row = []
        for c in range(table.Columns.Count):
            name = table.getCellNames()
            row.append(None)
        rows.append(row)
    out = []
    for name in table.getCellNames():
        out.append((name, table.getCellByName(name).getString()))
    return out


def blocks(doc):
    out = []
    en = doc.Text.createEnumeration()
    while en.hasMoreElements():
        el = en.nextElement()
        if el.supportsService("com.sun.star.text.TextTable"):
            out.append(["table", [[n, t] for n, t in cells(el)]])
        elif el.supportsService("com.sun.star.text.Paragraph"):
            label = el.ListLabelString if el.NumberingIsNumber is not None or True else ""
            out.append(["p", int(el.OutlineLevel), label or "", el.getString()])
    return out


def main():
    out_path, files = sys.argv[1], sys.argv[2:]
    proc, ctx = connect()
    smgr = ctx.ServiceManager
    desktop = smgr.createInstanceWithContext("com.sun.star.frame.Desktop", ctx)
    dispatcher = smgr.createInstanceWithContext("com.sun.star.frame.DispatchHelper", ctx)
    with open(out_path, "w", encoding="utf-8") as out:
        for f in files:
            url = uno.systemPathToFileUrl(os.path.abspath(f))
            for reading, cmd in (("accept", ".uno:AcceptAllTrackedChanges"), ("reject", ".uno:RejectAllTrackedChanges")):
                doc = desktop.loadComponentFromURL(url, "_blank", 0, (pv("Hidden", True),))
                frame = doc.getCurrentController().getFrame()
                dispatcher.executeDispatch(frame, cmd, "", 0, ())
                out.write(json.dumps({"file": f, "reading": reading, "blocks": blocks(doc)}, ensure_ascii=False) + "\n")
                doc.close(True)
    try:
        desktop.terminate()
    except Exception:
        pass
    proc.wait(timeout=30)


if __name__ == "__main__":
    main()
