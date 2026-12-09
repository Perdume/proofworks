# P20: 한글 .hwp(HWP 5.0) 본문을 명세(한컴 공개 문서 "한글 문서 파일 구조 5.0")만 보고 꺼내, pyhwp가 같은 파일에서 만든 HTML의 글자와 비교한다.
# 사용: p20_hwp5.py 파일.hwp 기준.xhtml
import sys, struct, zlib, re, html, time
def cfb_streams(b):  # MS-CFB 최소 판독기: 섹터 체인, 디렉터리, 미니 스트림
    ssz = 1 << struct.unpack_from("<H", b, 30)[0]; mss = 1 << struct.unpack_from("<H", b, 32)[0]
    nfat = struct.unpack_from("<I", b, 44)[0]; dir0 = struct.unpack_from("<I", b, 48)[0]; mcut = struct.unpack_from("<I", b, 56)[0]
    mfat0 = struct.unpack_from("<I", b, 60)[0]; dif0 = struct.unpack_from("<I", b, 68)[0]
    sec = lambda i: b[(i + 1) * ssz:(i + 2) * ssz]
    difat = list(struct.unpack_from("<109I", b, 76)); d = dif0
    while d < 0xFFFFFFFA: s = sec(d); difat += struct.unpack_from(f"<{ssz//4-1}I", s); d = struct.unpack_from("<I", s, ssz - 4)[0]
    fat = []
    for f in difat[:nfat]: fat += struct.unpack(f"<{ssz//4}I", sec(f))
    def chain(i, t, sz):
        out = bytearray(); seen = 0
        while i < 0xFFFFFFFA and seen <= len(t): out += sz(i); i = t[i]; seen += 1
        return bytes(out)
    dirs = chain(dir0, fat, sec); ents = []
    for o in range(0, len(dirs), 128):
        nl = struct.unpack_from("<H", dirs, o + 64)[0]; name = dirs[o:o + max(nl - 2, 0)].decode("utf-16-le")
        ents.append((name, dirs[o + 66], struct.unpack_from("<I", dirs, o + 116)[0], struct.unpack_from("<Q", dirs, o + 120)[0]))
    root = ents[0]; ministream = chain(root[2], fat, sec)
    mfat = list(struct.unpack(f"<{len(chain(mfat0, fat, sec))//4}I", chain(mfat0, fat, sec))) if mfat0 < 0xFFFFFFFA else []
    out = {}
    for name, typ, start, size in ents[1:]:
        if typ != 2: continue
        data = chain(start, mfat, lambda i: ministream[i * mss:(i + 1) * mss]) if size < mcut else chain(start, fat, sec)
        out[name] = data[:size]
    return out

INLINE = {4, 5, 6, 7, 8, 9, 19, 20}; EXTENDED = {1, 2, 3, 11, 12, 14, 15, 16, 17, 18, 21, 22, 23}
def records(b):
    o = 0
    while o + 4 <= len(b):
        h = struct.unpack_from("<I", b, o)[0]; tag, lvl, size = h & 0x3FF, (h >> 10) & 0x3FF, h >> 20; o += 4
        if size == 0xFFF: size = struct.unpack_from("<I", b, o)[0]; o += 4
        yield tag, lvl, b[o:o + size]; o += size
def para_text(d):
    out = []; i = 0; n = len(d) // 2
    while i < n:
        c = struct.unpack_from("<H", d, 2 * i)[0]
        if c >= 32: out.append(chr(c)); i += 1
        elif c in INLINE or c in EXTENDED:
            if c == 9: out.append("\t")
            i += 8
        else:
            out.append({10: "\n", 13: "\n", 24: "-", 30: " ", 31: " "}.get(c, "")); i += 1
    return "".join(out)
def hwp_text(blob):
    st = cfb_streams(blob); fh = st["FileHeader"]; assert fh[:17] == b"HWP Document File"
    ver = struct.unpack_from("<I", fh, 32)[0]; prop = struct.unpack_from("<I", fh, 36)[0]
    info = {"version": f"{ver>>24}.{(ver>>16)&255}.{(ver>>8)&255}.{ver&255}", "compressed": bool(prop & 1), "password": bool(prop & 2), "distribution": bool(prop & 4)}
    secs = sorted((k for k in st if re.fullmatch(r"Section\d+", k)), key=lambda k: int(k[7:]))  # cfb_streams는 저장소 경로 없이 이름만 준다
    paras = []; tags = {}
    for k in secs:
        b = st[k]; b = zlib.decompress(b, -15) if info["compressed"] else b
        for tag, lvl, d in records(b):
            tags[tag] = tags.get(tag, 0) + 1
            if tag == 67: paras.append((lvl, para_text(d)))
    info["sections"] = len(secs); info["streams"] = sorted(st)
    return info, paras, tags
blob = open(sys.argv[1], "rb").read(); t0 = time.perf_counter(); info, paras, tags = hwp_text(blob); dt = time.perf_counter() - t0
print("머리:", {k: v for k, v in info.items() if k != "streams"}); print("스트림:", info["streams"])
print(f"문단 글 레코드 {len(paras)}개(가장 깊은 수준 {max(l for l, _ in paras)} = 표 칸 안 문단), {dt*1e3:.1f} ms; 레코드 종류 수 {len(tags)}")
mine = re.sub(r"\s+", "", "".join(t for _, t in paras))
ref_html = open(sys.argv[2], encoding="utf-8").read(); body = ref_html[ref_html.find("<body"):]
ref = re.sub(r"\s+", "", html.unescape(re.sub(r"<[^>]+>", "", body)))
import difflib; sm = difflib.SequenceMatcher(None, mine, ref, autojunk=False)
print(f"공백 뺀 글자 수: 내 추출 {len(mine)}, pyhwp HTML {len(ref)}, 일치 비율 {sm.ratio():.4f}")
for op in [o for o in sm.get_opcodes() if o[0] != "equal"][:5]: print("   차이:", op[0], repr(mine[op[1]:op[2]][:40]), "↔", repr(ref[op[3]:op[4]][:40]))
print("처음 120자:", "".join(t for _, t in paras)[:120].replace("\n", " / "))
