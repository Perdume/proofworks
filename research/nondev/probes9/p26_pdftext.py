# P26: PDF 글자 꺼내기. 내용 스트림을 직접 해석(글꼴 ToUnicode·인코딩·폭·위치·폼 XObject)해 글자와 선을 꺼내고 pdftotext·정답과 대조
# 객체 배관(xref, 압축 풀기)만 pypdf에 맡긴다: Rust 엔진에서는 pdfpages가 이 자리를 채운다
import sys, re, os, json, time, subprocess, unicodedata, codecs
from pypdf import PdfReader
from reportlab.pdfbase import pdfmetrics
WS, DL = b" \t\r\n\f\x00", b"()<>[]{}/%"
ESC = {110: 10, 114: 13, 116: 9, 98: 8, 102: 12}
def lex(s):
    i, n = 0, len(s)
    while i < n:
        c = s[i]
        if c in WS: i += 1; continue
        if c == 37:
            while i < n and s[i] not in b"\r\n": i += 1
            continue
        if c == 40:
            d, j, o = 1, i + 1, bytearray()
            while j < n:
                ch = s[j]
                if ch == 92:
                    j += 1; e = s[j]
                    if e in ESC: o.append(ESC[e])
                    elif 48 <= e <= 55:
                        k, v = j, 0
                        while k < j + 3 and k < n and 48 <= s[k] <= 55: v = v * 8 + s[k] - 48; k += 1
                        o.append(v & 255); j = k; continue
                    elif e not in b"\r\n": o.append(e)
                    j += 1; continue
                d += ch == 40; d -= ch == 41
                if d == 0: break
                o.append(ch); j += 1
            yield "s", bytes(o); i = j + 1; continue
        if s[i:i + 2] in (b"<<", b">>"): yield s[i:i + 2].decode(), None; i += 2; continue
        if c == 60:
            j = s.index(b">", i); h = re.sub(rb"[^0-9A-Fa-f]", b"", s[i + 1:j]); h += b"0" * (len(h) % 2)
            yield "s", bytes.fromhex(h.decode()); i = j + 1; continue
        if c in b"[]{}": yield chr(c), None; i += 1; continue
        j = i + 1
        while j < n and s[j] not in WS and s[j] not in DL: j += 1
        t = s[i:j]; i = j
        if c == 47: yield "n", t[1:].decode("latin1"); continue
        try: yield "f", float(t); continue
        except ValueError: pass
        if t == b"BI":
            k = s.find(b"EI", i)
            while k != -1 and not (s[k - 1] in WS and (k + 2 >= n or s[k + 2] in WS)): k = s.find(b"EI", k + 1)
            i = n if k == -1 else k + 2; continue
        yield "o", t.decode("latin1")
def cmap(data):  # ToUnicode: 코드 → 글자, 코드 바이트 길이
    m, lens, sect, buf = {}, set(), None, []
    for k, v in lex(data):
        if k == "o" and v.startswith("begin"): sect, buf = v, []; continue
        if k == "o" and v.startswith("end"):
            if sect == "begincodespacerange": lens |= {len(buf[i]) for i in range(0, len(buf), 2)}
            elif sect == "beginbfchar":
                for a, b in zip(buf[0::2], buf[1::2]): m[(len(a), int.from_bytes(a, "big"))] = b.decode("utf-16-be", "replace")
            elif sect == "beginbfrange":
                i = 0
                while i + 2 < len(buf) + 1 and i + 2 <= len(buf) - 1:
                    a, b, d = buf[i], buf[i + 1], buf[i + 2]; lo, hi = int.from_bytes(a, "big"), int.from_bytes(b, "big")
                    for off, code in enumerate(range(lo, hi + 1)):
                        if isinstance(d, list): t = d[off].decode("utf-16-be", "replace") if off < len(d) else ""
                        else: dd = (int.from_bytes(d, "big") + off).to_bytes(len(d), "big"); t = dd.decode("utf-16-be", "replace")
                        m[(len(a), code)] = t
                    i += 3
            sect = None; continue
        if sect:
            if k == "[": buf.append([])
            elif k == "]": pass
            elif k == "s": (buf[-1].append(v) if buf and isinstance(buf[-1], list) and not _closed[0] else buf.append(v))
        if k == "[": _closed[0] = False
        if k == "]": _closed[0] = True
    return m, sorted(lens) or [1, 2]
_closed = [True]
AGL = {"space": " ", "Euro": "€", "bullet": "•", "endash": "–", "emdash": "—", "quoteright": "’", "quoteleft": "‘", "fi": "fi", "fl": "fl", "period": ".", "comma": ",", "hyphen": "-"}
def gname(g):
    if g in AGL: return AGL[g]
    if re.fullmatch(r"uni([0-9A-Fa-f]{4})+", g): return "".join(chr(int(g[i:i + 4], 16)) for i in range(3, len(g), 4))
    if re.fullmatch(r"u[0-9A-Fa-f]{4,6}", g): return chr(int(g[1:], 16))
    return g if len(g) == 1 else ""
STD14 = {"Helvetica", "Helvetica-Bold", "Times-Roman", "Times-Bold", "Courier", "Courier-Bold", "Symbol", "ZapfDingbats"}
class Font:
    def __init__(s, d):
        d = d.get_object(); s.sub = d.get("/Subtype"); s.base = str(d.get("/BaseFont", ""))[1:]; s.tu, s.lens = None, [1]
        if "/ToUnicode" in d: s.tu, s.lens = cmap(d["/ToUnicode"].get_object().get_data())
        enc = d.get("/Encoding"); s.enc = None; s.diff = {}; s.cid_codec = None; s.widths = {}; s.dw = 1000 if s.sub == "/Type0" else 0
        if s.sub == "/Type0":
            en = str(enc) if enc is not None and not hasattr(enc.get_object(), "keys") else "/Identity-H"
            if "UCS2" in en or "UTF16" in en: s.cid_codec = "utf-16-be"
            elif "UHC" in en or "EUC" in en: s.cid_codec = "cp949"
            if not s.tu: s.lens = [2] if s.cid_codec != "cp949" else [1, 2]
            df = d["/DescendantFonts"][0].get_object(); s.dw = float(df.get("/DW", 1000)); w = df.get("/W", [])
            i = 0
            while i < len(w):
                a = int(w[i]); b = w[i + 1]
                if hasattr(b, "__len__"):
                    for j, x in enumerate(b): s.widths[a + j] = float(x)
                    i += 2
                else:
                    for c in range(a, int(b) + 1): s.widths[c] = float(w[i + 2])
                    i += 3
        else:
            e = enc.get_object() if enc is not None else None
            base = str(e) if e is not None and not hasattr(e, "keys") else str(e.get("/BaseEncoding", "/WinAnsiEncoding")) if e is not None else "/WinAnsiEncoding"
            s.enc = {"/MacRomanEncoding": "mac_roman"}.get(base, "cp1252")
            if e is not None and hasattr(e, "keys") and "/Differences" in e:
                code = 0
                for x in e["/Differences"]:
                    if isinstance(x, (int, float)) or str(x).lstrip("-").isdigit(): code = int(x)
                    else: s.diff[code] = gname(str(x)[1:]); code += 1
            fc = int(d.get("/FirstChar", 0))
            for j, x in enumerate(d.get("/Widths", [])): s.widths[fc + j] = float(x)
            s.std = s.base in STD14 and not s.widths
    def codes(s, b):
        i = 0
        while i < len(b):
            if s.cid_codec == "cp949": n = 2 if b[i] >= 0x81 and i + 1 < len(b) else 1
            else:
                n = s.lens[0]
                if s.tu and len(s.lens) > 1:
                    for L in s.lens:
                        if (L, int.from_bytes(b[i:i + L], "big")) in s.tu: n = L; break
            yield b[i:i + n]; i += n
    def text(s, c):
        k = (len(c), int.from_bytes(c, "big"))
        if s.tu and k in s.tu: return s.tu[k]
        if s.cid_codec: return c.decode(s.cid_codec, "replace")
        if s.sub == "/Type0": return ""
        v = c[0]
        if v in s.diff: return s.diff[v]
        return c.decode(s.enc, "replace")
    def width(s, c, ch):
        v = int.from_bytes(c, "big")
        if v in s.widths and not (s.sub == "/Type0" and s.cid_codec): return s.widths[v]  # 미리 정의된 Uni* CMap은 코드≠CID: /W를 못 씀
        if s.sub != "/Type0" and getattr(s, "std", False) and ch: return pdfmetrics.stringWidth(ch, s.base if s.base in pdfmetrics.standardFonts else "Helvetica", 1000)
        if s.cid_codec == "utf-16-be": return 1000.0 if ord(ch[:1] or " ") > 0x2e7f else 500.0
        return s.dw
def mul(a, b): return [a[0]*b[0]+a[1]*b[2], a[0]*b[1]+a[1]*b[3], a[2]*b[0]+a[3]*b[2], a[2]*b[1]+a[3]*b[3], a[4]*b[0]+a[5]*b[2]+b[4], a[4]*b[1]+a[5]*b[3]+b[5]]
def run(data, res, ctm, out, segs, fonts, depth=0):
    gs = []; st = []; tm = tlm = [1, 0, 0, 1, 0, 0]; font = None; fs = tc = tw = rise = 0; th = 1; tl = 0; path = []; cur = None
    fd = res.get("/Font", {}) if res else {}; xd = res.get("/XObject", {}) if res else {}
    fd = fd.get_object() if fd else {}; xd = xd.get_object() if xd else {}
    def show(b):
        nonlocal tm
        for c in font.codes(b):
            ch = font.text(c); w = font.width(c, ch) / 1000
            trm = mul([fs * th, 0, 0, fs, 0, rise], mul(tm, ctm))
            adv = (w * fs + tc + (tw if c == b" " else 0)) * th
            if ch: out.append((trm[4], trm[5], ch, adv * (trm[0] ** 2 + trm[1] ** 2) ** .5 / (fs * th or 1) if fs else 0, (trm[2] ** 2 + trm[3] ** 2) ** .5, (trm[0], trm[1])))
            tm = mul([1, 0, 0, 1, adv, 0], tm)
    stack = []; arr = []
    for k, v in lex(data):
        if k == "[": arr.append(len(stack)); continue
        if k == "]": p = arr.pop(); stack[p:] = [stack[p:]]; continue
        if k in ("<<", ">>", "{", "}"): continue
        if k != "o": stack.append(v); continue
        a = stack; stack = []
        try:
            if v == "q": gs.append(ctm)
            elif v == "Q": ctm = gs.pop() if gs else ctm
            elif v == "cm": ctm = mul([float(x) for x in a[-6:]], ctm)
            elif v == "BT": tm = tlm = [1, 0, 0, 1, 0, 0]
            elif v == "Tf":
                fs = float(a[-1]); n = "/" + a[-2]
                if n not in fonts.setdefault(id(fd), {}): fonts[id(fd)][n] = Font(fd[n])
                font = fonts[id(fd)][n]
            elif v == "Tc": tc = float(a[-1])
            elif v == "Tw": tw = float(a[-1])
            elif v == "Tz": th = float(a[-1]) / 100
            elif v == "TL": tl = float(a[-1])
            elif v == "Ts": rise = float(a[-1])
            elif v in ("Td", "TD"):
                if v == "TD": tl = -float(a[-1])
                tlm = mul([1, 0, 0, 1, float(a[-2]), float(a[-1])], tlm); tm = tlm
            elif v == "Tm": tlm = tm = [float(x) for x in a[-6:]]
            elif v in ("T*", "'", '"'):
                if v == '"': tw, tc = float(a[-3]), float(a[-2])
                tlm = mul([1, 0, 0, 1, 0, -tl], tlm); tm = tlm
                if v != "T*" and font: show(a[-1])
            elif v == "Tj" and font: show(a[-1])
            elif v == "TJ" and font:
                for x in a[-1]:
                    if isinstance(x, bytes): show(x)
                    else: tm = mul([1, 0, 0, 1, -float(x) / 1000 * fs * th, 0], tm)
            elif v == "m": cur = (float(a[-2]), float(a[-1]))
            elif v == "l": p = (float(a[-2]), float(a[-1])); path.append((cur, p)); cur = p
            elif v == "re":
                x, y, w, h = map(float, a[-4:]); path += [((x, y), (x + w, y)), ((x + w, y), (x + w, y + h)), ((x + w, y + h), (x, y + h)), ((x, y + h), (x, y))]
            elif v in ("S", "s", "f", "F", "f*", "B", "B*", "b", "b*"):
                for p0, p1 in path:
                    if p0 is None: continue
                    q0 = (p0[0]*ctm[0]+p0[1]*ctm[2]+ctm[4], p0[0]*ctm[1]+p0[1]*ctm[3]+ctm[5]); q1 = (p1[0]*ctm[0]+p1[1]*ctm[2]+ctm[4], p1[0]*ctm[1]+p1[1]*ctm[3]+ctm[5])
                    segs.append((q0, q1, v))
                path = []
            elif v == "n": path = []
            elif v == "Do" and depth < 8:
                x = xd["/" + a[-1]].get_object()
                if x.get("/Subtype") == "/Form":
                    m = [float(t) for t in x.get("/Matrix", [1, 0, 0, 1, 0, 0])]
                    run(x.get_data(), x.get("/Resources", res).get_object() if x.get("/Resources") else res, mul(m, ctm), out, segs, fonts, depth + 1)
        except (IndexError, KeyError, ValueError, TypeError): pass
def extract(path):
    r = PdfReader(path); pages = []; fonts = {}
    for p in r.pages:
        out, segs = [], []; c = p.get_contents()
        if c is not None: run(c.get_data(), p.get("/Resources", {}).get_object() if p.get("/Resources") else {}, [1, 0, 0, 1, 0, 0], out, segs, fonts)
        pages.append((out, segs, [float(x) for x in p.mediabox]))
    return pages
def lines(glyphs):  # 글자 방향별로 같은 기준선끼리 묶고, 겹쳐 찍은 같은 글자(한컴 굵게·그림자)는 하나만, 틈이 글자 크기 0.2배를 넘으면 띄어쓰기
    rows = []
    def frame(g):
        dx, dy = g[5]; L = (dx * dx + dy * dy) ** .5 or 1; d = (round(dx / L), round(dy / L))
        return d, g[0] * d[0] + g[1] * d[1], -g[0] * d[1] + g[1] * d[0]
    for d, u, v, g in sorted(((*frame(g), g) for g in glyphs), key=lambda t: (t[0], -round(t[2], 1), t[1])):
        if rows and rows[-1][0] == d and abs(rows[-1][1] - v) < max(g[4], 1) * .4: rows[-1][2].append((u, v, g))
        else: rows.append([d, v, [(u, v, g)]])
    res = []; dup = 0
    for d, v, gl in rows:
        gl.sort(key=lambda t: t[0]); s = ""; end = None; seen = []
        for u, vv, g in gl:
            if any(c == g[2] and abs(u - pu) < g[4] * .1 and abs(vv - pv) < g[4] * .2 for pu, pv, c in seen[-24:]): dup += 1; continue
            seen.append((u, vv, g[2]))
            if end is not None and u - end > g[4] * .2 and not s.endswith(" ") and g[2] != " ": s += " "
            s += g[2]; end = u + g[3]
        res.append(s)
    lines.dup = getattr(lines, "dup", 0) + dup
    return res
def norm(t): return re.sub(r"\s+", "", unicodedata.normalize("NFKC", t))
if __name__ == "__main__":
    fx, dl = sys.argv[1], sys.argv[2]; truth = json.load(open(f"{fx}/truth.json"))
    files = [f"{fx}/{f}" for f in sorted(truth) ] + [f"{dl}/{f}" for f in sorted(os.listdir(dl)) if f.endswith(".pdf")]
    tot = {"glyphs": 0, "sec": 0.0}
    print(f"{'file':24} {'pages':>5} {'glyphs':>7} {'dup':>6} {'ms':>7} {'chars=pt':>9} {'words=pt':>9} {'truth ours':>10} {'truth pt':>9}")
    for f in files:
        lines.dup = 0; t0 = time.perf_counter(); pages = extract(f)
        ours = "\n".join("\n".join(lines(g)) for g, _, _ in pages); dt = time.perf_counter() - t0; n = sum(len(g) for g, _, _ in pages); tot["glyphs"] += n; tot["sec"] += dt
        pt = subprocess.run(["pdftotext", "-q", f, "-"], capture_output=True).stdout.decode("utf-8", "replace")
        a, b = norm(ours), norm(pt)
        from collections import Counter
        ca, cb = Counter(a), Counter(b); agree = sum((ca & cb).values()) / max(len(a), len(b), 1)
        wa, wb = Counter(unicodedata.normalize("NFKC", ours).split()), Counter(unicodedata.normalize("NFKC", pt).split()); wagree = sum((wa & wb).values()) / max(sum(wa.values()), sum(wb.values()), 1)
        name = os.path.basename(f); tr = truth.get(name, {}).get("text") or [v for r in truth.get(name, {}).get("table", []) for v in r if v]
        rec = lambda s: f"{sum(norm(x) in norm(s) for x in tr)}/{len(tr)}" if tr else "-"
        print(f"{name:24} {len(pages):5} {n:7} {lines.dup:6} {dt*1e3:7.0f} {agree*100:8.2f}% {wagree*100:8.2f}% {rec(ours):>10} {rec(pt):>9}")
        if name in ("raw_ops.pdf",): print("   ours:", " | ".join(l for g, _, _ in pages for l in lines(g)))
    print(f"total glyphs {tot['glyphs']} in {tot['sec']:.2f}s = {tot['glyphs']/tot['sec']:.0f} glyphs/s (Python)")
