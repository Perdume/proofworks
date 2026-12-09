"""Oracle for pseudocheck: brute force over the generalization lattice, from
what each person really is (truth.json), against the CLI.

    python3 -I oracle.py PSEUDOCHECK GATEDIR [quick|full]

GATEDIR holds records.xlsx, records_cp949.csv and truth.json (gen.py). The
oracle never reads the spellings the CLI reads: ages come from the generator,
not from the birth dates; regions from the 시군구 index, not from the address
text. So a candidate set that matches also checks that every spelling was read.

Checks:
  1. minimal passing nodes: for k, l, suppression limit and column limits, the
     CLI's candidates (node, deleted rows, classes left) equal the brute force
     over every node (numpy grouping per node);
  2. the .xlsx and the CP949 CSV give the same candidates;
  3. --apply: the written .xlsx read with openpyxl has no identifier columns,
     every class of the 자료 sheet has at least k people and l diagnoses, and
     the 처리 내역 sheet's counts are the sheet's own; --star keeps every row;
  4. the review reports carry the same counts (.docx paragraphs and table
     cells, .hwpx section text).
Exit 0 when all hold.
"""
import itertools
import json
import os
import re
import subprocess
import sys
import zipfile

import numpy as np

QI = ["생년월일", "성별", "주소", "진료일"]
QI_ARGS = "생년월일:birth,성별:keep,주소:region,진료일:date"


def codes(truth):
    meta, rows = truth["meta"], truth["rows"]
    gun = meta["gun"]
    kws = sorted(set(meta["kw"]))
    age = np.array([r["age"] for r in rows])
    sex = np.array([r["sex"] for r in rows])
    raws = sorted({r["raw"] for r in rows if r["raw"]})
    g = np.array([r["gun"] if r["gun"] is not None else -1 - raws.index(r["raw"]) for r in rows])
    known = g >= 0
    sido = np.where(known, np.array([gun[x][0] if x >= 0 else 0 for x in g]), g)
    kw = np.where(known, np.array([kws.index(meta["kw"][gun[x][0]]) if x >= 0 else 0 for x in g]), g)
    day = np.array([r["day"] for r in rows])
    import datetime as dt
    month = np.array([(dt.date(2025, 1, 1) + dt.timedelta(days=int(d))).month for d in day])
    zero = np.zeros(len(rows), dtype=int)
    levels = [
        [age, age // 5, age // 10, age // 20, zero],
        [sex, zero],
        [g, sido, kw, zero],
        [day, month, (month - 1) // 3, zero, zero],
    ]
    dx = np.array([r["dx"] for r in rows])
    return levels, dx


def evaluate(levels, dx, node, k, l):
    code = np.zeros(len(dx), dtype=np.int64)
    for q, v in enumerate(node):
        _, inv = np.unique(levels[q][v], return_inverse=True)
        code = code * (int(inv.max()) + 1) + inv
    _, inv, cnt = np.unique(code, return_inverse=True, return_counts=True)
    bad = cnt < k
    if l:
        pairs = np.unique(inv.astype(np.int64) * 64 + dx)
        distinct = np.bincount(pairs // 64, minlength=len(cnt))
        bad |= distinct < l
    return int(cnt[bad].sum()), int((~bad).sum())


def brute(levels, dx, k, l, sup, tops):
    n = len(dx)
    limit = int(np.floor(sup * n + 1e-9))
    res = {}
    for node in itertools.product(*[range(t + 1) for t in tops]):
        s, c = evaluate(levels, dx, node, k, l)
        if s <= limit:
            res[node] = (s, c)
    minimal = {nd: v for nd, v in res.items() if not any(o != nd and all(a <= b for a, b in zip(o, nd)) for o in res)}
    return minimal


def cli(binary, path, args):
    p = subprocess.run([binary, path, "--ref-date", "2026-12-01", "--qi", QI_ARGS, "--json"] + args, capture_output=True, text=True)
    if p.returncode not in (0, 1):
        sys.exit(f"pseudocheck failed ({p.returncode}): {p.stderr}")
    return json.loads(p.stdout)


def cfg_args(k, l, sup, lim):
    a = ["--k", str(k), "--suppress", str(sup)]
    if l:
        a += ["--l", str(l)]
    if lim:
        a += ["--max", ",".join(f"{c}={v}" for c, v in lim.items())]
    return a


def tops_of(lim):
    full = [4, 1, 3, 4]
    return [min(full[i], lim.get(c, 99)) for i, c in enumerate(QI)]


def cells_docx(path):
    with zipfile.ZipFile(path) as z:
        xml = z.read("word/document.xml").decode()
    paras = re.findall(r"<w:p[ >].*?</w:p>", xml, re.S)
    return ["".join(re.findall(r"<w:t(?: [^>]*)?>([^<]*)</w:t>", p)) for p in paras]


def cells_hwpx(path):
    with zipfile.ZipFile(path) as z:
        xml = z.read("Contents/section0.xml").decode()
    paras = re.findall(r"<hp:p[ >].*?</hp:p>", xml, re.S)
    return ["".join(re.findall(r"<hp:t(?: [^>]*)?>([^<]*)</hp:t>", p)) for p in paras]


def main():
    binary, gate = sys.argv[1], sys.argv[2]
    full = len(sys.argv) > 3 and sys.argv[3] == "full"
    truth = json.load(open(os.path.join(gate, "truth.json"), encoding="utf-8"))
    levels, dx = codes(truth)
    n = len(dx)
    xlsx, csv = os.path.join(gate, "records.xlsx"), os.path.join(gate, "records_cp949.csv")
    lim1 = {"생년월일": 2, "주소": 1}
    lim2 = {"진료일": 2}
    if full:
        cfgs = [(k, l, s, lim) for k in (2, 5, 10) for l in (None, 2, 3) for s in (0, 0.01, 0.05) for lim in ({}, lim1)]
    else:
        cfgs = [(2, None, 0.01, {}), (5, None, 0.01, {}), (10, None, 0.01, {}), (5, 2, 0.01, {}), (5, 3, 0.05, {}),
                (10, 2, 0, {}), (5, 2, 0.01, lim1), (2, 3, 0.05, lim2)]
    fails = 0
    total = 0
    for k, l, sup, lim in cfgs:
        want = brute(levels, dx, k, l, sup, tops_of(lim))
        got_csv = cli(binary, csv, cfg_args(k, l, sup, lim))
        got = {tuple(c["node"]): (c["suppressed"], c["classes"]) for c in got_csv["search"]["candidates"]}
        total += len(want)
        if got != want:
            fails += 1
            print(f"FAIL k={k} l={l} sup={sup} lim={lim}: cli {sorted(got.items())} != brute {sorted(want.items())}")
        if not full and (k, l, sup) == (5, 2, 0.01) and not lim or full and lim == {} and sup == 0.01:
            got_x = cli(binary, xlsx, cfg_args(k, l, sup, lim))
            if got_x["search"] != got_csv["search"] or got_x["risk_report"]["risk"] != got_csv["risk_report"]["risk"]:
                fails += 1
                print(f"FAIL k={k} l={l}: .xlsx and CP949 CSV differ")
    print(f"pseudocheck oracle: {len(cfgs)} settings, {total} minimal nodes = brute force over the lattice from the truth "
          f"({n:,} people, {'all' if full else 'quick'} settings), .xlsx = CP949 CSV")

    # --apply: the written workbook, read by openpyxl
    import openpyxl
    out = os.path.join(gate, "applied.xlsx")
    for k, l, star in ((5, 2, False), (5, 2, True), (10, None, False)):
        args = cfg_args(k, l, 0.01, {}) + ["--apply", "1", "-o", out] + (["--star"] if star else [])
        if not star:
            args += ["--report", os.path.join(gate, "applied.hwpx")]
        res = cli(binary, xlsx, args)
        if not star:
            res_docx = cli(binary, xlsx, cfg_args(k, l, 0.01, {}) + ["--apply", "1", "--report", os.path.join(gate, "applied.docx")])
        wb = openpyxl.load_workbook(out, read_only=True)
        if wb.sheetnames != ["자료", "처리 내역"]:
            fails += 1
            print("FAIL sheets", wb.sheetnames)
        rows = [[("" if v is None else str(v)) for v in r] for r in wb["자료"].iter_rows(values_only=True)]
        head, body = rows[0], rows[1:]
        for gone in ("이름", "주민등록번호", "휴대전화"):
            if gone in head:
                fails += 1
                print(f"FAIL identifier column {gone} in the output")
        qi = [i for i, h in enumerate(head) if h.split("→")[0] in QI]
        di = head.index("진단명")
        groups = {}
        for r in body:
            key = tuple(r[i] for i in qi)
            g = groups.setdefault(key, [0, set()])
            g[0] += 1
            g[1].add(r[di])
        removed = res["applied"]["removed"]
        if star:
            starred = [key for key in groups if all(v == "*" for v in key)]
            ok = len(body) == n and sum(groups[s][0] for s in starred) >= removed
            small = [key for key, g in groups.items() if g[0] < k and key not in starred]
            ok = ok and not small
        else:
            small = [key for key, g in groups.items() if g[0] < k or (l and len(g[1]) < l)]
            ok = not small and len(body) == n - removed
        if not ok:
            fails += 1
            print(f"FAIL applied k={k} l={l} star={star}: {len(body)} rows, removed {removed}, small classes {small[:3]}")
        items = {}
        for r in wb["처리 내역"].iter_rows(values_only=True):
            if r and r[0] is not None and len(r) > 1 and r[1] is not None:
                items[str(r[0])] = str(r[1])
        num = lambda s: int(s.replace(",", "").split()[0])
        want_items = {"원본 행 수": n, ("*로 바꾼 행 수" if star else "지운 행 수"): removed, "남은 행 수": len(body), "k (무리 최소 인원)": k}
        for key, v in want_items.items():
            if key not in items or num(items[key]) != v:
                fails += 1
                print(f"FAIL 처리 내역 {key}: {items.get(key)} != {v}")
        if (l and items.get("l (무리 안 민감 정보 종류 수)") != str(l)) or items.get("기준일 (생년월일→나이)") != "2026-12-01":
            fails += 1
            print("FAIL 처리 내역 l or 기준일", items)
        if not star:
            # the reports carry the 처리 내역 counts and the after-figures
            for cells, kind in ((cells_hwpx(os.path.join(gate, "applied.hwpx")), "hwpx"), (cells_docx(os.path.join(gate, "applied.docx")), "docx")):
                text = "\n".join(cells)
                for key, v in want_items.items():
                    i = cells.index(key) if key in cells else -1
                    if i < 0 or num(cells[i + 1]) != v:
                        fails += 1
                        print(f"FAIL {kind} report {key}: {cells[i + 1] if i >= 0 else 'missing'} != {v}")
                if re.search(r"적정하|부적정|적합하", text):
                    fails += 1
                    print(f"FAIL {kind} report states a verdict")
                if "다른 자료와 결합" not in text:
                    fails += 1
                    print(f"FAIL {kind} report lacks the linkage note")
    print(f"pseudocheck oracle: applied .xlsx read by openpyxl (delete and * modes): no identifier columns, every class >= k "
          f"(and l), 처리 내역 counts = the sheet; .hwpx and .docx reports carry the same counts and no verdict")
    if fails:
        sys.exit(f"pseudocheck oracle: {fails} failures")


if __name__ == "__main__":
    main()
