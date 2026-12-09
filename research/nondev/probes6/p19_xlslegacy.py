# P19: 은행·관공서가 주는 옛 .xls 세 종류(BIFF8 이진, HTML 위장, SpreadsheetML 2003)를 머리 바이트로 가르고, BIFF8은 명세(MS-XLS)만 보고 짠
# 최소 판독기로 읽어 원본과 같은지. 함정: 공유 문자열 표(SST)가 CONTINUE 레코드로 잘릴 때 문자열 중간에서 압축/UTF-16 표지가 다시 나온다.
# 사용: p19_xlslegacy.py 원본.xlsx 같은내용.xls
import sys, struct, time, openpyxl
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

def biff8(wb):
    o = 0; recs = []
    while o + 4 <= len(wb): t, n = struct.unpack_from("<HH", wb, o); recs.append((t, wb[o + 4:o + 4 + n])); o += 4 + n
    sst = []; cells = {}; sheet = -1; i = 0; splits = 0
    while i < len(recs):
        t, d = recs[i]
        if t == 0x00FC:  # SST + 뒤따르는 CONTINUE 조각들
            parts = [d[8:]]; j = i + 1
            while j < len(recs) and recs[j][0] == 0x003C: parts.append(recs[j][1]); j += 1
            total = struct.unpack_from("<I", d, 4)[0]; p, off = 0, 0
            for _ in range(total):
                if off >= len(parts[p]): p += 1; off = 0
                cch, fl = struct.unpack_from("<HB", parts[p], off); off += 3
                rt = struct.unpack_from("<H", parts[p], off)[0] if fl & 8 else 0; off += 2 if fl & 8 else 0
                sz = struct.unpack_from("<I", parts[p], off)[0] if fl & 4 else 0; off += 4 if fl & 4 else 0
                s = ""; left = cch
                while left:
                    if off >= len(parts[p]): p += 1; fl = parts[p][0]; off = 1; splits += 1  # 조각 경계: 표지 바이트가 새로 온다
                    w = 2 if fl & 1 else 1; take = min(left, (len(parts[p]) - off) // w)
                    s += parts[p][off:off + take * w].decode("utf-16-le" if w == 2 else "latin-1"); off += take * w; left -= take
                off += rt * 4 + sz
                while off > len(parts[p]) and p + 1 < len(parts): off -= len(parts[p]); p += 1  # 서식 정보가 조각을 넘는 경우
                sst.append(s)
            i = j; continue
        if t == 0x0809 and struct.unpack_from("<H", d, 2)[0] == 0x10: sheet += 1
        if sheet == 0:
            if t == 0x00FD: r, c, x, k = struct.unpack_from("<HHHI", d); cells[(r, c)] = sst[k]
            elif t == 0x0203: r, c, x, v = struct.unpack_from("<HHHd", d); cells[(r, c)] = v
            elif t in (0x027E, 0x00BD):
                r, c = struct.unpack_from("<HH", d)
                rks = [struct.unpack_from("<HI", d, 4 + 6 * q)[1] for q in range((len(d) - 6) // 6)] if t == 0x00BD else [struct.unpack_from("<I", d, 6)[0]]
                for q, rk in enumerate(rks):
                    v = struct.unpack("<d", struct.pack("<Q", (rk & 0xFFFFFFFC) << 32))[0] if not rk & 2 else float(struct.unpack("<i", struct.pack("<I", rk & 0xFFFFFFFC))[0] >> 2)
                    cells[(r, c + q)] = v / 100 if rk & 1 else v
        i += 1
    return cells, len(sst), splits
def kind(b):
    if b[:8] == bytes.fromhex("d0cf11e0a1b11ae1"): return "BIFF8(CFB)"
    h = b[:512].lstrip(b"\xef\xbb\xbf \r\n\t").lower()
    if h.startswith(b"<?xml") and b"urn:schemas-microsoft-com:office:spreadsheet" in b[:4096]: return "SpreadsheetML 2003"
    if b"<table" in b[:65536].lower() or h.startswith(b"<html") or h.startswith(b"<!doctype"): return "HTML 위장"
    return "모름"
src, xls = sys.argv[1], sys.argv[2]
b = open(xls, "rb").read(); t0 = time.perf_counter(); cells, nsst, splits = biff8(cfb_streams(b)["Workbook"]); dt = time.perf_counter() - t0
ref = {(v.row - 1, v.column - 1): v.value for row in openpyxl.load_workbook(src).active.iter_rows() for v in row if v.value is not None}
norm = lambda v: float(v) if isinstance(v, (int, float)) else v
bad = [(k, ref[k], cells.get(k)) for k in ref if norm(ref[k]) != norm(cells.get(k))]
print(f"{xls.split('/')[-1]}: {kind(b)}, 공유 문자열 {nsst}개, CONTINUE 경계에서 표지 바이트 다시 읽음 {splits}회, 셀 {len(ref)}개 중 불일치 {len(bad)}, {dt*1e3:.0f} ms {bad[:3]}")
for name, data in [("html.xls", b"\xef\xbb\xbf<html><body><table><tr><td>\xea\xb1\xb0\xeb\x9e\x98</td></tr></table>"),
                   ("2003.xml", b'<?xml version="1.0"?>\n<Workbook xmlns="urn:schemas-microsoft-com:office:spreadsheet"></Workbook>')]: print(name, "→", kind(data))
