"""Compare WHATWG data: URL processor (WPT data-urls.json) against Python's
stdlib urllib.request DataHandler (RFC 2397), on MIME type + body + success."""
import json, urllib.request

raw = json.load(open("/tmp/probe_r8/dataurl/data-urls.json"))
opener = urllib.request.build_opener(urllib.request.DataHandler())

rows = []
for entry in raw:
    inp, expected = entry[0], entry[1]
    # WHATWG: expected is None (failure) or [mimeType, bodyBytesAsLatin1List?]
    if expected is None:
        w = {"ok": False}
    else:
        mime = expected[0]
        body = expected[1]  # array of byte values or string
        w = {"ok": True, "mime": mime, "body": body}
    try:
        r = opener.open(inp)
        pmime = r.headers.get_content_type()
        # include charset param to compare full essence+charset
        pfull = r.headers.get("Content-Type", "")
        pbody = list(r.read())
        p = {"ok": True, "mime": pmime, "full": pfull, "body": pbody}
    except Exception as e:
        p = {"ok": False, "err": type(e).__name__}
    rows.append({"input": inp, "whatwg": w, "py": p})
json.dump(rows, open("/tmp/probe_r8/dataurl/rows.json", "w"))

# Analysis
n = len(rows)
ar = ra = mime_diff = body_diff = 0
exmime = []
exar = []
for r in rows:
    w, p = r["whatwg"], r["py"]
    if not w["ok"] and p["ok"]:
        ar += 1
        exar.append((r["input"], p.get("mime")))
    if w["ok"] and not p["ok"]:
        ra += 1
    if w["ok"] and p["ok"]:
        wm = (w.get("mime") or "").split(";")[0].strip().lower()
        pm = (p.get("mime") or "").lower()
        if wm != pm:
            mime_diff += 1
            exmime.append((r["input"], w.get("mime"), p.get("full")))
print(f"{n} data: URLs")
print(f"Python accepts where WHATWG rejects: {ar}")
print(f"Python rejects where WHATWG accepts: {ra}")
print(f"MIME essence differs (both accept): {mime_diff}")
print("--- Python accepts, WHATWG rejects (phantom data URL) ---")
for inp, m in exar[:12]:
    print("  ", repr(inp)[:60], "-> py mime", m)
print("--- MIME essence differs ---")
for inp, wm, pf in exmime[:12]:
    print("  ", repr(inp)[:56], "WHATWG", repr(wm), "py", repr(pf))
