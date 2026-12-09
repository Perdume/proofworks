#!/usr/bin/env python3
"""Generate the sendcheck cases: workbooks shaped like the ones that leak, each
with a known number of personal-data values planted in each hidden place.

The ooxmlscan fixtures check that every hiding place is found; these check the
product: that the personal data inside each place is counted exactly, that the
visible cells are counted separately, and that the recommended copy leaves no
personal data in hidden places while every visible cell stays as it was.

Writes:
  research/sendcheck/cases/<name>.xlsx
  research/sendcheck/cases/manifest.tsv    name, place, kind, count
                                          (place `visible` = visible cells and text)
Every case lists every (place, kind) pair the check must report, so the test
checks both "counted it" and "counted nothing else".

usage: gen_cases.py [--out DIR] [--no-lo]
"""
import argparse
import datetime
import importlib.util
import io
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

import openpyxl
from openpyxl.comments import Comment
from openpyxl.styles import Font

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
spec = importlib.util.spec_from_file_location("ooxgen", os.path.join(ROOT, "research/ooxmlscan/gen_fixtures.py"))
g = importlib.util.module_from_spec(spec)
spec.loader.exec_module(g)

CASES = []  # (name, bytes, {(place, kind): count})

SURNAMES = "김이박최정강조윤장임한오서신권황안송류홍전고문양손배백허유남심노하곽성차주우구민진나지엄채원천방공현함변염여추도소석선설마길연위표명기반왕금옥육인맹제모탁국어은편용예경봉사부가복태목형피두감음빈동온호범좌팽승간상시갈단견당"
GIVEN = "민서준지예하도윤우현수연은채유진주원시아성훈영호재희혜경동정나다소태건승미선"


def rng(seed):
    return random.Random(seed)


def name(r, used):
    while True:
        n = r.choice(SURNAMES[:40]) + r.choice(GIVEN) + r.choice(GIVEN)
        if n not in used:
            used.add(n)
            return n


def phone(r):
    return f"010-{r.randint(2000, 9999)}-{r.randint(1000, 9999)}"


def rrn(r):
    y = r.randint(60, 99)
    m = r.randint(1, 12)
    d = r.randint(1, 28)
    sex = r.choice("12")
    body = f"{y:02d}{m:02d}{d:02d}{sex}{r.randint(0, 99999):05d}"
    w = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5]
    s = sum(int(c) * k for c, k in zip(body, w))
    return f"{body[:6]}-{body[6:]}{(11 - s % 11) % 10}"


ROADS = [("서울특별시", "강남구", "테헤란로"), ("부산광역시", "해운대구", "센텀중앙로"), ("경기도 수원시", "팔달구", "효원로"),
         ("대구광역시", "수성구", "달구벌대로"), ("인천광역시", "연수구", "컨벤시아대로"), ("광주광역시", "서구", "상무중앙로")]


def address(r):
    a, b, c = r.choice(ROADS)
    return f"{a} {b} {c} {r.randint(1, 400)}"


def workbook(title):
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = title
    wb.properties.creator = None
    wb.properties.lastModifiedBy = None
    wb.properties.created = datetime.datetime(2026, 1, 1)
    return wb, ws


def add(name_, wb_or_bytes, expect):
    data = wb_or_bytes if isinstance(wb_or_bytes, bytes) else g.save(wb_or_bytes)
    CASES.append((name_, data, {k: v for k, v in expect.items() if v}))


# --- cases ---------------------------------------------------------------------------------


def school_hidden_sheet():
    """Jeju 2024: a summary goes out, the hidden sheet holds 409 students."""
    r = rng(1)
    wb, ws = workbook("반별 통계")
    ws.append(["반", "인원", "평균 등급"])
    hidden = wb.create_sheet("3학년 명단")
    hidden.append(["이름", "반", "번호", "등급"])
    used = set()
    per = {}
    for i in range(409):
        cls = i % 12 + 1
        per[cls] = per.get(cls, 0) + 1
        hidden.append([name(r, used), cls, per[cls], r.randint(1, 9)])
    for cls in range(1, 13):
        ws.append([f"{cls}반", per[cls], round(r.uniform(3, 6), 1)])
    hidden.sheet_state = "hidden"
    add("school-hidden-sheet", wb, {("hidden-sheet", "name"): 409})
    return wb


def contacts_very_hidden():
    r = rng(2)
    wb, ws = workbook("행사 안내")
    ws.append(["행사", "일시", "장소"])
    ws.append(["학부모 설명회", "2026-03-20 19:00", "강당"])
    vh = wb.create_sheet("연락처")
    vh.append(["이름", "휴대전화", "이메일"])
    used = set()
    for i in range(60):
        vh.append([name(r, used), phone(r), f"parent{i:02d}@example.kr"])
    vh.sheet_state = "veryHidden"
    add("contacts-very-hidden", wb, {("very-hidden-sheet", "name"): 60, ("very-hidden-sheet", "phone"): 60, ("very-hidden-sheet", "email"): 60})


def applicants_hidden_columns():
    r = rng(3)
    wb, ws = workbook("신청 현황")
    ws.append(["접수번호", "신청일", "상태", "성명", "주민등록번호", "연락처", "주소"])
    used = set()
    for i in range(40):
        ws.append([f"A-2026-{i + 1:04d}", f"2026-02-{i % 28 + 1:02d}", r.choice(["접수", "검토", "선정"]), name(r, used), rrn(r), phone(r), address(r)])
    for col in "DEFG":
        ws.column_dimensions[col].hidden = True
    add("applicants-hidden-columns", wb, {("hidden-columns", k): 40 for k in ("name", "rrn", "phone", "address")})


def memo_and_properties():
    r = rng(4)
    wb, ws = workbook("상담 일정")
    ws.append(["날짜", "시간", "장소"])
    for i in range(5):
        ws.append([f"2026-04-{i + 6:02d}", "16:00", "상담실"])
        ws.cell(row=i + 2, column=1).comment = Comment(f"학부모 연락처 {phone(r)}", "김담임")
    wb.properties.creator = "홍길동"
    wb.properties.lastModifiedBy = "이수정"
    add("memo-and-properties", wb, {("comments", "phone"): 5, ("comments", "name"): 1, ("doc-properties", "name"): 2})


def invisible_formats():
    r = rng(5)
    wb, ws = workbook("물품 신청")
    ws.append(["품목", "수량", "비고"])
    for i in range(10):
        ws.append([f"복사용지 {i + 1}", r.randint(1, 20), phone(r)])
        ws.cell(row=i + 2, column=3).number_format = ";;;"
    for i in range(5):
        c = ws.cell(row=i + 2, column=5, value=rrn(r))
        c.font = Font(color="FFFFFFFF")
    add("invisible-formats", wb, {("invisible-format", "phone"): 10, ("faded-text", "rrn"): 5})


def filtered_rows():
    r = rng(6)
    wb, ws = workbook("봉사 신청")
    ws.append(["이름", "연락처", "상태"])
    used = set()
    hidden = 0
    for i in range(30):
        state = "취소" if i % 5 in (1, 3) else "확정"
        ws.append([name(r, used), phone(r), state])
        if state == "취소":
            ws.row_dimensions[i + 2].hidden = True
            hidden += 1
    ws.auto_filter.ref = "A1:C31"
    ws.auto_filter.add_filter_column(2, ["확정"])
    shown = 30 - hidden
    add("filtered-rows", wb, {("filtered-rows", "name"): hidden, ("filtered-rows", "phone"): hidden, ("visible", "name"): shown, ("visible", "phone"): shown})


PIVOT_DEF = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{ns}" r:id="rId1" refreshedBy="정담당" refreshedDate="46000" createdVersion="8" refreshedVersion="8" minRefreshableVersion="3" recordCount="{n}"><cacheSource type="worksheet"><worksheetSource ref="A1:C{last}" sheet="원본"/></cacheSource><cacheFields count="3"><cacheField name="이름" numFmtId="0"><sharedItems count="{n}">{names}</sharedItems></cacheField><cacheField name="연락처" numFmtId="0"><sharedItems/></cacheField><cacheField name="반" numFmtId="0"><sharedItems containsSemiMixedTypes="0" containsString="0" containsNumber="1" containsInteger="1" minValue="1" maxValue="3" count="3"><n v="1"/><n v="2"/><n v="3"/></sharedItems></cacheField></cacheFields></pivotCacheDefinition>"""


def pivot_source_deleted():
    """The source sheet was deleted; the pivot cache still holds every row."""
    r = rng(7)
    wb, ws = workbook("반별 인원")
    ws.append(["반", "인원"])
    for c in (1, 2, 3):
        ws.append([c, 7])
    data = g.save(wb)
    used = set()
    names = [name(r, used) for _ in range(20)]
    phones = [phone(r) for _ in range(20)]
    d = PIVOT_DEF.format(ns=g.NS_R, n=20, last=21, names="".join(f'<s v="{n}"/>' for n in names))
    rec = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<pivotCacheRecords xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="20">'
    rec += "".join(f'<r><x v="{i}"/><s v="{phones[i]}"/><x v="{i % 3}"/></r>' for i in range(20)) + "</pivotCacheRecords>"
    data = g.patch(
        data,
        replace={
            "[Content_Types].xml": g.chain(
                g.ct_override("xl/pivotCache/pivotCacheDefinition1.xml", g.CT + "spreadsheetml.pivotCacheDefinition+xml"),
                g.ct_override("xl/pivotCache/pivotCacheRecords1.xml", g.CT + "spreadsheetml.pivotCacheRecords+xml"),
            ),
            "xl/_rels/workbook.xml.rels": g.add_rel("rId93", g.RT + "pivotCacheDefinition", "pivotCache/pivotCacheDefinition1.xml"),
            "xl/workbook.xml": g.sub(r"<calcPr", '<pivotCaches><pivotCache cacheId="1" r:id="rId93" xmlns:r="%s"/></pivotCaches><calcPr' % g.NS_R),
        },
        add={
            "xl/pivotCache/pivotCacheDefinition1.xml": d,
            "xl/pivotCache/pivotCacheRecords1.xml": rec,
            "xl/pivotCache/_rels/pivotCacheDefinition1.xml.rels": g.new_rels(("rId1", g.RT + "pivotCacheRecords", "pivotCacheRecords1.xml", False)),
        },
    )
    add("pivot-source-deleted", data, {("pivot-cache", "name"): 21, ("pivot-cache", "phone"): 20})


def referenced_hidden_sheet():
    """Formulas on the visible sheet look up the hidden one: removing it would
    break them, so the copy keeps it and masks what is in it."""
    r = rng(8)
    wb, ws = workbook("조회")
    ws.append(["학번", "반"])
    src = wb.create_sheet("원본")
    src.append(["학번", "이름", "반", "연락처"])
    used = set()
    for i in range(25):
        sid = 20260001 + i
        src.append([sid, name(r, used), i % 4 + 1, phone(r)])
    for i in range(10):
        ws.append([20260001 + i, f"=VLOOKUP(A{i + 2},원본!A:C,3,FALSE)"])
    src.sheet_state = "hidden"
    data = g.save(wb)
    # openpyxl writes no cached values; give the formulas theirs (what Excel would show).
    def cache(b):
        return re.sub(rb"(<f>VLOOKUP\(A(\d+),[^<]*</f>)(<v\s*/>|<v></v>)?",
                      lambda m: m.group(1) + b"<v>%d</v>" % ((int(m.group(2)) - 2) % 4 + 1), b)

    data = g.patch(data, replace={"xl/worksheets/sheet1.xml": cache})
    add("referenced-hidden-sheet", data, {("hidden-sheet", "name"): 25, ("hidden-sheet", "phone"): 25})


def demo_mixed():
    """The app's built-in example: a counselling schedule that looks harmless."""
    r = rng(10)
    wb, ws = workbook("상담 일정")
    ws.append(["날짜", "시간", "학년", "반", "상담 주제", "학부모 연락처"])
    topics = ["진로", "교우 관계", "학습", "생활 습관"]
    for i in range(12):
        ws.append([f"2026-04-{i + 6:02d}", f"{15 + i % 3}:00", 2, i % 4 + 1, r.choice(topics), phone(r)])
    ws.column_dimensions["F"].hidden = True
    ws.cell(row=3, column=5).comment = Comment(f"어머니가 저녁에만 통화 가능 {phone(r)}", "김담임")
    names = wb.create_sheet("신청자 명단")
    names.append(["이름", "학년", "반", "학부모 연락처", "주소"])
    used = set()
    for i in range(30):
        names.append([name(r, used), 2, i % 4 + 1, phone(r), address(r)])
    names.sheet_state = "hidden"
    wb.properties.creator = "김담임"
    wb.properties.lastModifiedBy = "박교감"
    add("demo-mixed", wb, {("hidden-sheet", "name"): 30, ("hidden-sheet", "phone"): 30, ("hidden-sheet", "address"): 30,
                           ("hidden-columns", "phone"): 12, ("comments", "phone"): 1, ("comments", "name"): 1, ("doc-properties", "name"): 2})


def control_decoys():
    """Numbers that only look like personal data, all visible: nothing to report."""
    wb, ws = workbook("주문 내역")
    ws.append(["주문번호", "주문일", "상품코드", "수량", "금액", "우편번호", "고객센터", "운송장번호"])
    r = rng(9)
    for i in range(30):
        ws.append([f"ORD-2026-{i + 1:06d}", f"2026-03-{i % 28 + 1:02d}", f"880{r.randint(10**9, 10**10 - 1)}", r.randint(1, 9),
                   r.randint(10, 999) * 1000, f"{r.randint(1000, 63999):05d}", "1588-1234", f"{r.randint(10**11, 10**12 - 1)}"])
    add("control-decoys", wb, {})


def lo_roundtrip(lo_dir, base_name, wb_bytes, expect):
    """The same case written again by LibreOffice (a second writer)."""
    src = os.path.join(lo_dir, base_name + ".xlsx")
    with open(src, "wb") as f:
        f.write(wb_bytes)
    out = os.path.join(lo_dir, "out")
    os.makedirs(out, exist_ok=True)
    subprocess.run(["soffice", f"-env:UserInstallation=file://{lo_dir}/profile", "--headless", "--convert-to", "xlsx:Calc MS Excel 2007 XML", "--outdir", out, src],
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=180)
    with open(os.path.join(out, base_name + ".xlsx"), "rb") as f:
        add("lo-" + base_name, g.normalize(f.read()), expect)


def write(out):
    os.makedirs(out, exist_ok=True)
    keep = set()
    rows = []
    for name_, data, expect in CASES:
        path = os.path.join(out, name_ + ".xlsx")
        with open(path, "wb") as f:
            f.write(data)
        keep.add(name_ + ".xlsx")
        if not expect:
            rows.append(f"{name_}\t-\t-\t0")
        for (place, kind), n in sorted(expect.items()):
            rows.append(f"{name_}\t{place}\t{kind}\t{n}")
    for f in os.listdir(out):
        if f.endswith(".xlsx") and f not in keep:
            os.remove(os.path.join(out, f))
    with open(os.path.join(out, "manifest.tsv"), "w") as f:
        f.write("# name\tplace\tkind\tcount (generated by research/sendcheck/gen_cases.py)\n")
        f.write("\n".join(rows) + "\n")
    print(f"cases: {len(CASES)} files, {sum(sum(e.values()) for _, _, e in CASES)} planted values -> {out}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=os.path.join(ROOT, "research/sendcheck/cases"))
    ap.add_argument("--no-lo", action="store_true")
    a = ap.parse_args()
    school_hidden_sheet()
    contacts_very_hidden()
    applicants_hidden_columns()
    memo_and_properties()
    invisible_formats()
    filtered_rows()
    pivot_source_deleted()
    referenced_hidden_sheet()
    demo_mixed()
    control_decoys()
    if not a.no_lo:
        lo_dir = tempfile.mkdtemp(prefix="sendcheck-lo-")
        try:
            for name_ in ("school-hidden-sheet", "applicants-hidden-columns", "filtered-rows"):
                data, expect = next((d, e) for n, d, e in CASES if n == name_)
                lo_roundtrip(lo_dir, name_, data, expect)
        finally:
            shutil.rmtree(lo_dir, ignore_errors=True)
    write(a.out)


if __name__ == "__main__":
    main()
