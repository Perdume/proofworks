#!/usr/bin/env python3
"""Generate the ooxmlscan fixture set: one .xlsx per hiding place, each with a
planted marker that the scanner must report in exactly that place.

Sources: openpyxl 3.1 (most fixtures), hand-written parts patched into openpyxl
output (what openpyxl cannot write: threaded comments, pivot caches, external
links, revisions, shapes, connections ...), LibreOffice headless round trips of
the openpyxl fixtures (a second writer), and a real LibreOffice pivot table made
through UNO.

Writes:
  research/ooxmlscan/fixtures/<name>.xlsx            the files (for zip-level tools)
  crates/ooxmlscan/tests/fixtures/<name>/<parts>     the same files unpacked
  crates/ooxmlscan/tests/fixtures/manifest.tsv       name, place, marker
Every fixture lists every place the scanner must report, so the test checks both
"found it" and "found nothing else".

usage: gen_fixtures.py [--out DIR] [--no-lo]
"""
import argparse
import datetime
import io
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import zipfile

import openpyxl
from openpyxl.comments import Comment
from openpyxl.styles import Font, PatternFill
from openpyxl.worksheet.datavalidation import DataValidation
from openpyxl.workbook.defined_name import DefinedName

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FIXED = (2026, 1, 1, 0, 0, 0)
NS_R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
NS_PKG = "http://schemas.openxmlformats.org/package/2006/relationships"

FIXTURES = []  # (name, bytes, [(place, marker or '-')])


def pii(tag):
    """A marker plus personal-data-shaped text, unique per planted place."""
    return f"ZQ{tag} 홍길동 900101-1234568 010-2345-6789"


def base(title="안내"):
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = title
    ws.append(["행사", "일시", "장소"])
    ws.append(["체육대회", "2026-05-01", "운동장"])
    wb.properties.creator = None
    wb.properties.lastModifiedBy = None
    wb.properties.created = datetime.datetime(2026, 1, 1)
    return wb


def save(wb):
    b = io.BytesIO()
    wb.save(b)
    return normalize(b.getvalue())


def normalize(data):
    """Fixed zip timestamps and modified date, so regeneration is byte-stable."""
    zin = zipfile.ZipFile(io.BytesIO(data))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zout:
        for info in zin.infolist():
            body = zin.read(info.filename)
            if info.filename == "docProps/core.xml":
                body = re.sub(rb"(<dcterms:modified[^>]*>)[^<]*", rb"\g<1>2026-01-01T00:00:00Z", body)
            zi = zipfile.ZipInfo(info.filename, FIXED)
            zi.compress_type = zipfile.ZIP_DEFLATED
            zout.writestr(zi, body)
    return out.getvalue()


def patch(data, replace=None, add=None, remove=()):
    """replace: name -> bytes or fn(bytes)->bytes; add: name -> bytes."""
    replace = replace or {}
    add = add or {}
    zin = zipfile.ZipFile(io.BytesIO(data))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zout:
        for info in zin.infolist():
            if info.filename in remove:
                continue
            body = zin.read(info.filename)
            r = replace.get(info.filename)
            if r is not None:
                body = r(body) if callable(r) else r
            zout.writestr(zipfile.ZipInfo(info.filename, FIXED), body, zipfile.ZIP_DEFLATED)
        for name, body in add.items():
            if isinstance(body, str):
                body = body.encode()
            zout.writestr(zipfile.ZipInfo(name, FIXED), body, zipfile.ZIP_DEFLATED)
    return out.getvalue()


def read(data, name):
    return zipfile.ZipFile(io.BytesIO(data)).read(name)


def ct_override(part, ctype):
    def f(b):
        return b.replace(b"</Types>", f'<Override PartName="/{part}" ContentType="{ctype}"/></Types>'.encode())
    return f


def ct_default(ext, ctype):
    def f(b):
        if f'Extension="{ext}"'.encode() in b:
            return b
        return b.replace(b"</Types>", f'<Default Extension="{ext}" ContentType="{ctype}"/></Types>'.encode())
    return f


def chain(*fs):
    def f(b):
        for g in fs:
            b = g(b)
        return b
    return f


def add_rel(rid, typ, target, external=False):
    mode = ' TargetMode="External"' if external else ""
    def f(b):
        return b.replace(b"</Relationships>", f'<Relationship Id="{rid}" Type="{typ}" Target="{target}"{mode}/></Relationships>'.encode())
    return f


def new_rels(*rels):
    body = "".join(
        f'<Relationship Id="{rid}" Type="{typ}" Target="{t}"{" TargetMode=\"External\"" if ext else ""}/>' for rid, typ, t, ext in rels
    )
    return f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<Relationships xmlns="{NS_PKG}">{body}</Relationships>'


def sub(pattern, repl, count=1):
    def f(b):
        nb, n = re.subn(pattern.encode() if isinstance(pattern, str) else pattern, repl.encode() if isinstance(repl, str) else repl, b, count=count)
        if n == 0:
            raise SystemExit(f"patch pattern not found: {pattern}")
        return nb
    return f


def add(name, data, expect):
    FIXTURES.append((name, data, expect))


RT = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
CT = "application/vnd.openxmlformats-officedocument."


# --- controls -------------------------------------------------------------------------

def control():
    wb = base()
    add("control-plain", save(wb), [])


# --- sheets -----------------------------------------------------------------------------

def sheets():
    wb = base()
    h = wb.create_sheet("명단")
    h.sheet_state = "hidden"
    h.append(["이름", "주민등록번호"])
    h.append([pii("hs"), "900101-1234568"])
    add("hidden-sheet", save(wb), [("hidden-sheet", "ZQhs")])

    wb = base()
    v = wb.create_sheet("원본")
    v.sheet_state = "veryHidden"
    v.append([pii("vh")])
    add("very-hidden-sheet", save(wb), [("very-hidden-sheet", "ZQvh")])

    # Empty hidden sheet: still reported (count 0).
    wb = base()
    wb.create_sheet("빈 시트").sheet_state = "hidden"
    add("hidden-sheet-empty", save(wb), [("hidden-sheet", "-")])


# --- cells --------------------------------------------------------------------------------

def cells():
    wb = base()
    ws = wb.active
    ws["A5"] = pii("hr")
    ws.row_dimensions[5].hidden = True
    add("hidden-rows", save(wb), [("hidden-rows", "ZQhr")])

    wb = base()
    ws = wb.active
    ws["E1"] = pii("hc")
    ws.column_dimensions["E"].hidden = True
    add("hidden-columns", save(wb), [("hidden-columns", "ZQhc")])

    # openpyxl drops zero sizes, so they are written into the XML.
    wb = base()
    ws = wb.active
    ws["F2"] = pii("zw")
    data = patch(save(wb), replace={"xl/worksheets/sheet1.xml": sub(r"<sheetData>", '<cols><col min="6" max="6" width="0" customWidth="1"/></cols><sheetData>')})
    add("zero-width-column", data, [("hidden-columns", "ZQzw")])

    wb = base()
    ws = wb.active
    ws["A4"] = pii("rh0")
    data = patch(save(wb), replace={"xl/worksheets/sheet1.xml": sub(r'<row r="4"', '<row r="4" ht="0" customHeight="1"')})
    add("zero-height-row", data, [("hidden-rows", "ZQrh0")])

    wb = base()
    ws = wb.active
    ws.append(["축구", "2026-05-02", "강당"])
    ws.append([pii("fr"), "2026-05-03", "교실"])
    ws.auto_filter.ref = "A1:C4"
    ws.row_dimensions[4].hidden = True
    add("filtered-rows", save(wb), [("filtered-rows", "ZQfr")])

    wb = base()
    ws = wb.active
    ws["A6"] = pii("cg")
    ws.row_dimensions[6].outlineLevel = 1
    ws.row_dimensions[6].hidden = True
    add("collapsed-group", save(wb), [("collapsed-group", "ZQcg")])

    wb = base()
    ws = wb.active
    ws["G1"] = pii("ff")
    ws["G1"].number_format = ";;;"
    ws["H1"] = 9001011234568
    ws["H1"].number_format = '"비공개";"비공개";"비공개"'
    ws["H2"] = 0
    ws["H2"].number_format = "0;-0;;@"  # a hidden zero is not reported
    add("invisible-format", save(wb), [("invisible-format", "ZQff"), ("invisible-format", "9001011234568")])

    wb = base()
    ws = wb.active
    ws["B6"] = pii("wt")
    ws["B6"].font = Font(color="FFFFFFFF")
    ws["C6"] = pii("yy")
    ws["C6"].font = Font(color="FFFFFF00")
    ws["C6"].fill = PatternFill("solid", fgColor="FFFFFF00")
    ws["D6"] = pii("th")
    ws["D6"].font = Font(color=openpyxl.styles.colors.Color(theme=0))
    ws["E6"] = "보이는 흰 글씨"
    ws["E6"].font = Font(color="FFFFFFFF")
    ws["E6"].fill = PatternFill("solid", fgColor="FF000080")
    add("faded-text", save(wb), [("faded-text", "ZQwt"), ("faded-text", "ZQyy"), ("faded-text", "ZQth")])

    wb = base()
    ws = wb.active
    ws["A8"] = pii("tt")
    ws["A8"].font = Font(size=1)
    add("tiny-text", save(wb), [("tiny-text", "ZQtt")])

    # Merged-away: openpyxl clears merged cells, so the value is written into the XML.
    wb = base()
    ws = wb.active
    ws["A4"] = "제목"
    ws.merge_cells("A4:C4")
    data = save(wb)
    data = patch(data, replace={"xl/worksheets/sheet1.xml": sub(r'(<c r="A4"[^>]*>.*?</c>)', r'\1<c r="B4" t="inlineStr"><is><t>' + pii("ma") + "</t></is></c>")})
    add("merged-away", data, [("merged-away", "ZQma")])

    wb = base()
    ws = wb.active
    ws["F10"] = pii("pa")
    ws.print_area = "A1:C5"
    add("outside-print-area", save(wb), [("outside-print-area", "ZQpa")])

    wb = base()
    ws = wb.active
    ws.oddHeader.center.text = pii("hf")
    add("header-footer", save(wb), [("header-footer", "ZQhf")])


# --- notes --------------------------------------------------------------------------------

def notes():
    wb = base()
    ws = wb.active
    ws["A1"].comment = Comment(pii("cm"), "김담당")
    add("comments", save(wb), [("comments", "ZQcm")])

    # Threaded comments with persons (written by hand: openpyxl has no API).
    wb = base()
    data = save(wb)
    tc = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<ThreadedComments xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments" xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><threadedComment ref="B2" dT="2026-03-01T09:00:00.00" personId="{{11111111-1111-1111-1111-111111111111}}" id="{{22222222-2222-2222-2222-222222222222}}"><text>{pii("tc")}</text></threadedComment><threadedComment ref="B2" dT="2026-03-01T10:00:00.00" personId="{{11111111-1111-1111-1111-111111111111}}" id="{{33333333-3333-3333-3333-333333333333}}" parentId="{{22222222-2222-2222-2222-222222222222}}"><text>확인했습니다</text></threadedComment></ThreadedComments>'''
    persons = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<personList xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments" xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><person displayName="ZQpp 박선생" id="{11111111-1111-1111-1111-111111111111}" userId="park@school.example.kr" providerId="AD"/></personList>'''
    data = patch(
        data,
        replace={
            "[Content_Types].xml": chain(
                ct_override("xl/threadedComments/threadedComment1.xml", "application/vnd.ms-excel.threadedcomments+xml"),
                ct_override("xl/persons/person.xml", "application/vnd.ms-excel.person+xml"),
            ),
            "xl/_rels/workbook.xml.rels": add_rel("rId90", "http://schemas.microsoft.com/office/2017/10/relationships/person", "persons/person.xml"),
        },
        add={
            "xl/threadedComments/threadedComment1.xml": tc,
            "xl/persons/person.xml": persons,
            "xl/worksheets/_rels/sheet1.xml.rels": new_rels(("rId1", "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment", "../threadedComments/threadedComment1.xml", False)),
        },
    )
    add("threaded-comments", data, [("threaded-comments", "ZQtc"), ("people", "ZQpp")])

    # Shared-workbook change history.
    wb = base()
    data = save(wb)
    headers = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<headers xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_R}" guid="{{AAAAAAAA-0000-0000-0000-000000000001}}" lastGuid="{{AAAAAAAA-0000-0000-0000-000000000001}}" shared="1" diskRevisions="1" revisionId="1" version="2"><header guid="{{AAAAAAAA-0000-0000-0000-000000000001}}" dateTime="2026-03-02T11:00:00" maxSheetId="2" userName="ZQru 이주임" r:id="rId1"><sheetIdMap count="1"><sheetId val="1"/></sheetIdMap></header></headers>'''
    log = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<revisions xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_R}"><rcc rId="1" sId="1"><oc r="A3" t="inlineStr"><is><t>{pii("rv")}</t></is></oc><nc r="A3" t="inlineStr"><is><t>삭제함</t></is></nc></rcc></revisions>'''
    users = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<users xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1"><userInfo guid="{AAAAAAAA-0000-0000-0000-0000000000FF}" name="ZQun 이주임" id="1" dateTime="2026-03-02T11:00:00"/></users>'''
    data = patch(
        data,
        replace={
            "[Content_Types].xml": chain(
                ct_override("xl/revisions/revisionHeaders.xml", CT + "spreadsheetml.revisionHeaders+xml"),
                ct_override("xl/revisions/revisionLog1.xml", CT + "spreadsheetml.revisionLog+xml"),
                ct_override("xl/revisions/userNames.xml", CT + "spreadsheetml.userNames+xml"),
            ),
            "xl/_rels/workbook.xml.rels": chain(
                add_rel("rId91", RT + "revisionHeaders", "revisions/revisionHeaders.xml"),
                add_rel("rId92", RT + "usernames", "revisions/userNames.xml"),
            ),
        },
        add={
            "xl/revisions/revisionHeaders.xml": headers,
            "xl/revisions/revisionLog1.xml": log,
            "xl/revisions/userNames.xml": users,
            "xl/revisions/_rels/revisionHeaders.xml.rels": new_rels(("rId1", RT + "revisionLog", "revisionLog1.xml", False)),
        },
    )
    add("revisions", data, [("revisions", "ZQrv"), ("revisions", "ZQru"), ("people", "ZQun")])

    wb = base()
    data = save(wb)
    data = patch(data, replace={"xl/workbook.xml": sub(r"<workbookPr/>", '<fileSharing userName="ZQfs 최교사"/><workbookPr/>')})
    add("file-sharing-user", data, [("people", "ZQfs")])


# --- copies -------------------------------------------------------------------------------

PIVOT_DEF = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_R}" r:id="rId1" refreshedBy="ZQpr 정담당" refreshedDate="46000" createdVersion="8" refreshedVersion="8" minRefreshableVersion="3" recordCount="3"><cacheSource type="worksheet"><worksheetSource ref="A1:C4" sheet="원본"/></cacheSource><cacheFields count="3"><cacheField name="이름" numFmtId="0"><sharedItems count="3"><s v="ZQpc 김민준"/><s v="이서연"/><s v="박지호"/></sharedItems></cacheField><cacheField name="연락처" numFmtId="0"><sharedItems/></cacheField><cacheField name="반" numFmtId="0"><sharedItems containsSemiMixedTypes="0" containsString="0" containsNumber="1" containsInteger="1" minValue="1" maxValue="3" count="3"><n v="1"/><n v="2"/><n v="3"/></sharedItems></cacheField></cacheFields></pivotCacheDefinition>'''
PIVOT_REC = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheRecords xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="3"><r><x v="0"/><s v="ZQpk 010-9876-5432"/><x v="0"/></r><r><x v="1"/><s v="010-1111-2222"/><x v="1"/></r><r><x v="2"/><s v="010-3333-4444"/><x v="2"/></r></pivotCacheRecords>'''


def copies():
    wb = base()
    data = save(wb)
    data = patch(
        data,
        replace={
            "[Content_Types].xml": chain(
                ct_override("xl/pivotCache/pivotCacheDefinition1.xml", CT + "spreadsheetml.pivotCacheDefinition+xml"),
                ct_override("xl/pivotCache/pivotCacheRecords1.xml", CT + "spreadsheetml.pivotCacheRecords+xml"),
            ),
            "xl/_rels/workbook.xml.rels": add_rel("rId93", RT + "pivotCacheDefinition", "pivotCache/pivotCacheDefinition1.xml"),
            "xl/workbook.xml": sub(r"<calcPr", '<pivotCaches><pivotCache cacheId="1" r:id="rId93" xmlns:r="%s"/></pivotCaches><calcPr' % NS_R),
        },
        add={
            "xl/pivotCache/pivotCacheDefinition1.xml": PIVOT_DEF,
            "xl/pivotCache/pivotCacheRecords1.xml": PIVOT_REC,
            "xl/pivotCache/_rels/pivotCacheDefinition1.xml.rels": new_rels(("rId1", RT + "pivotCacheRecords", "pivotCacheRecords1.xml", False)),
        },
    )
    add("pivot-cache", data, [("pivot-cache", "ZQpc"), ("pivot-cache", "ZQpk")])

    ext = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<externalLink xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_R}"><externalBook r:id="rId1"><sheetNames><sheetName val="학생명단"/></sheetNames><sheetDataSet><sheetData sheetId="0"><row r="1"><cell r="A1" t="str"><v>{pii("el")}</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>'''
    wb = base()
    wb.active["D1"] = "=[1]학생명단!A1"
    data = save(wb)
    data = patch(
        data,
        replace={
            "[Content_Types].xml": ct_override("xl/externalLinks/externalLink1.xml", CT + "spreadsheetml.externalLink+xml"),
            "xl/_rels/workbook.xml.rels": add_rel("rId94", RT + "externalLink", "externalLinks/externalLink1.xml"),
            "xl/workbook.xml": sub(r"<definedNames", '<externalReferences><externalReference r:id="rId94" xmlns:r="%s"/></externalReferences><definedNames' % NS_R),
        },
        add={
            "xl/externalLinks/externalLink1.xml": ext,
            "xl/externalLinks/_rels/externalLink1.xml.rels": new_rels(
                ("rId1", RT + "externalLinkPath", "file:///C:/Users/ZQep%20kim/Desktop/%ED%95%99%EC%83%9D%EB%AA%85%EB%8B%A8.xlsx", True)
            ),
        },
    )
    add("external-link", data, [("external-link", "ZQel"), ("external-link", "ZQep")])

    # Unused shared string (openpyxl writes inline strings, so the table is added;
    # the cell A3 uses entry 0, entry 1 is used by nobody).
    wb = base()
    data = save(wb)
    sst = f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1" uniqueCount="2"><si><t>쓰는 글자</t></si><si><t>{pii("us")}</t></si></sst>'
    data = patch(
        data,
        replace={
            "[Content_Types].xml": ct_override("xl/sharedStrings.xml", CT + "spreadsheetml.sharedStrings+xml"),
            "xl/_rels/workbook.xml.rels": add_rel("rId99", RT + "sharedStrings", "sharedStrings.xml"),
            "xl/worksheets/sheet1.xml": sub(r"</sheetData>", '<row r="3"><c r="A3" t="s"><v>0</v></c></row></sheetData>'),
        },
        add={"xl/sharedStrings.xml": sst},
    )
    add("unused-strings", data, [("unused-strings", "ZQus")])

    # Chart caches: openpyxl writes references only, so caches come from the
    # LibreOffice round trip (lo-chart).


# --- names --------------------------------------------------------------------------------

def names():
    wb = base()
    wb.defined_names["담당"] = DefinedName("담당", attr_text=f'"{pii("hn")}"', hidden=True)
    add("hidden-name", save(wb), [("hidden-name", "ZQhn")])

    wb = base()
    wb.defined_names["연락처"] = DefinedName("연락처", attr_text=f'"{pii("dn")}"')
    wb.defined_names["범위"] = DefinedName("범위", attr_text="안내!$A$1:$C$2")  # a plain range is not reported
    add("defined-name", save(wb), [("defined-name", "ZQdn")])


# --- document info ------------------------------------------------------------------------

def info():
    wb = base()
    wb.properties.creator = "ZQcr 홍길동 (교무부)"
    wb.properties.lastModifiedBy = "ZQlm 김철수"
    data = save(wb)
    data = patch(data, replace={"docProps/app.xml": sub(r"</Properties>", "<Company>ZQco 한국중학교</Company><Manager>ZQmg 교감</Manager></Properties>")})
    add("doc-properties", data, [("doc-properties", "ZQcr"), ("doc-properties", "ZQlm"), ("doc-properties", "ZQco"), ("doc-properties", "ZQmg")])

    wb = base()
    from openpyxl.packaging.custom import StringProperty
    wb.custom_doc_props.append(StringProperty(name="담당자", value=pii("cp")))
    add("custom-properties", save(wb), [("custom-properties", "ZQcp")])

    wb = base()
    ws = wb.active
    ws["A4"] = "명단 파일"
    ws["A4"].hyperlink = "file:///C:/Users/ZQhl/Desktop/명단.xlsx"
    ws["A5"] = "문의"
    ws["A5"].hyperlink = "mailto:ZQml.teacher@school.example.kr"
    add("hyperlinks", save(wb), [("hyperlinks", "ZQhl"), ("hyperlinks", "ZQml")])

    conn = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<connections xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><connection id="1" name="학생DB" type="1" refreshedVersion="6"><dbPr connection="DSN=student;UID=ZQdc_admin;PWD=secret;SERVER=10.0.0.5" command="SELECT * FROM students"/></connection></connections>'''
    wb = base()
    data = save(wb)
    data = patch(
        data,
        replace={
            "[Content_Types].xml": ct_override("xl/connections.xml", CT + "spreadsheetml.connections+xml"),
            "xl/_rels/workbook.xml.rels": add_rel("rId95", RT + "connections", "connections.xml"),
        },
        add={"xl/connections.xml": conn},
    )
    add("data-connections", data, [("data-connections", "ZQdc")])

    cx = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:properties xmlns:p="http://schemas.microsoft.com/office/2006/metadata/properties"><documentManagement><Owner><UserInfo><DisplayName>ZQcx 오과장</DisplayName><AccountId>12</AccountId></UserInfo></Owner></documentManagement></p:properties>'''
    cxp = '''<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<ds:datastoreItem ds:itemID="{44444444-4444-4444-4444-444444444444}" xmlns:ds="http://schemas.openxmlformats.org/officeDocument/2006/customXml"><ds:schemaRefs/></ds:datastoreItem>'''
    wb = base()
    data = save(wb)
    data = patch(
        data,
        replace={
            "[Content_Types].xml": ct_override("customXml/itemProps1.xml", CT + "customXmlProperties+xml"),
            "xl/_rels/workbook.xml.rels": add_rel("rId96", RT + "customXml", "../customXml/item1.xml"),
        },
        add={
            "customXml/item1.xml": cx,
            "customXml/itemProps1.xml": cxp,
            "customXml/_rels/item1.xml.rels": new_rels(("rId1", RT + "customXmlProps", "itemProps1.xml", False)),
        },
    )
    add("custom-xml", data, [("custom-xml", "ZQcx")])

    # Printer settings: DEVMODEW with a printer name.
    name = "\\\\ZQps-server\\교무실 프린터"
    devmode = name.encode("utf-16-le").ljust(64, b"\0") + struct.pack("<HHHH", 0x0401, 0x0401, 220, 0) + b"\0" * 148
    wb = base()
    data = save(wb)
    data = patch(
        data,
        replace={
            "[Content_Types].xml": ct_default("bin", CT + "spreadsheetml.printerSettings"),
            "xl/worksheets/sheet1.xml": sub(r"<pageMargins([^>]*)/>", r'<pageMargins\1/><pageSetup paperSize="9" orientation="portrait" r:id="rId1" xmlns:r="%s"/>' % NS_R),
        },
        add={
            "xl/printerSettings/printerSettings1.bin": devmode,
            "xl/worksheets/_rels/sheet1.xml.rels": new_rels(("rId1", RT + "printerSettings", "../printerSettings/printerSettings1.bin", False)),
        },
    )
    add("printer-settings", data, [("printer-settings", "ZQps")])

    wb = base()
    ws = wb.active
    dv = DataValidation(type="list", formula1=f'"{"ZQdv 홍길동,김철수"}"', prompt=pii("dp"), promptTitle="담당자")
    ws.add_data_validation(dv)
    dv.add("B5")
    add("data-validation", save(wb), [("data-validation", "ZQdv"), ("data-validation", "ZQdp")])


# --- objects --------------------------------------------------------------------------------

def jpeg_with_gps(tag):
    from PIL import Image

    img = Image.new("RGB", (16, 16), (200, 30, 30))
    exif = Image.Exif()
    exif[0x013B] = f"ZQ{tag} 홍길동"
    exif[0x010F] = "Samsung"
    exif[0x0110] = "SM-S928N"
    exif[0x0112] = 6
    gps = exif.get_ifd(0x8825)
    gps[1] = "N"
    gps[2] = (37.0, 33.0, 59.4)
    gps[3] = "E"
    gps[4] = (126.0, 58.0, 40.8)
    b = io.BytesIO()
    img.save(b, "JPEG", exif=exif.tobytes())
    return b.getvalue()


def objects():
    from openpyxl.drawing.image import Image as XLImage

    wb = base()
    ws = wb.active
    p = os.path.join(tempfile.mkdtemp(), "photo.jpg")
    with open(p, "wb") as f:
        f.write(jpeg_with_gps("gp"))
    ws.add_image(XLImage(p), "E2")
    add("image-metadata", save(wb), [("image-metadata", "ZQgp"), ("image-metadata", "37.56650")])

    wb = base()
    data = save(wb)
    thumb = jpeg_with_gps("tn")
    data = patch(
        data,
        replace={
            "_rels/.rels": add_rel("rId9", "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail", "docProps/thumbnail.jpeg"),
            "[Content_Types].xml": ct_default("jpeg", "image/jpeg"),
        },
        add={"docProps/thumbnail.jpeg": thumb},
    )
    add("thumbnail", data, [("thumbnail", "-"), ("image-metadata", "ZQtn")])

    # Embedded OLE package with the source path inside.
    ole = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1" + b"\0" * 504 + b"\x02\x00" + "명단.hwp".encode("cp949") + b"\0" + b"C:\\Users\\ZQem\\Desktop\\list.hwp\0" + b"\0" * 64
    wb = base()
    data = save(wb)
    data = patch(
        data,
        replace={
            "[Content_Types].xml": ct_default("bin", CT + "oleObject"),
            "xl/worksheets/sheet1.xml": sub(r"<pageMargins", '<oleObjects><oleObject progId="Package" shapeId="1025" r:id="rId1" xmlns:r="%s"/></oleObjects><pageMargins' % NS_R),
        },
        add={
            "xl/embeddings/oleObject1.bin": ole,
            "xl/worksheets/_rels/sheet1.xml.rels": new_rels(("rId1", RT + "oleObject", "../embeddings/oleObject1.bin", False)),
        },
    )
    add("embedded", data, [("embedded", "ZQem")])

    # Shapes: a text box, a hidden shape, alt text on a picture.
    drawing = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{NS_R}"><xdr:twoCellAnchor><xdr:from><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>7</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="2" name="TextBox 1" descr="ZQat 대체 텍스트 홍길동"/><xdr:cNvSpPr txBox="1"/></xdr:nvSpPr><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1000000" cy="500000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{pii("st")}</a:t></a:r></a:p></xdr:txBody></xdr:sp><xdr:clientData/></xdr:twoCellAnchor><xdr:twoCellAnchor><xdr:from><xdr:col>8</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>10</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="3" name="Hidden 2" hidden="1"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1000000" cy="500000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{pii("hsp")}</a:t></a:r></a:p></xdr:txBody></xdr:sp><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>'''
    wb = base()
    data = save(wb)
    data = patch(
        data,
        replace={
            "[Content_Types].xml": ct_override("xl/drawings/drawing1.xml", CT + "drawing+xml"),
            "xl/worksheets/sheet1.xml": sub(r"</worksheet>", '<drawing r:id="rId1" xmlns:r="%s"/></worksheet>' % NS_R),
        },
        add={
            "xl/drawings/drawing1.xml": drawing,
            "xl/worksheets/_rels/sheet1.xml.rels": new_rels(("rId1", RT + "drawing", "../drawings/drawing1.xml", False)),
        },
    )
    add("shapes", data, [("shape-text", "ZQst"), ("hidden-shape", "ZQhsp"), ("alt-text", "ZQat")])


# --- other --------------------------------------------------------------------------------

def other():
    wb = base()
    data = save(wb)
    data = patch(
        data,
        replace={
            "[Content_Types].xml": lambda b: ct_override("xl/vbaProject.bin", "application/vnd.ms-office.vbaProject")(
                b.replace(b"sheet.main+xml", b"sheet.main+xml").replace(
                    CT.encode() + b"spreadsheetml.sheet.main+xml", b"application/vnd.ms-excel.sheet.macroEnabled.main+xml"
                )
            ),
            "xl/_rels/workbook.xml.rels": add_rel("rId97", "http://schemas.microsoft.com/office/2006/relationships/vbaProject", "vbaProject.bin"),
        },
        add={"xl/vbaProject.bin": b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1" + b"\0" * 1024},
    )
    add("macros", data, [("macros", "-")])

    wb = base()
    data = save(wb)
    orphan = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>{pii("op")}</t></is></c></row></sheetData></worksheet>'''
    data = patch(data, add={"xl/worksheets/sheet9.xml": orphan})
    add("orphan-parts", data, [("orphan-parts", "ZQop")])

    wb = base()
    ws = wb.active
    ws["A1"].comment = Comment("메모", "작성자")
    data = save(wb)
    names = zipfile.ZipFile(io.BytesIO(data)).namelist()
    cpart = [n for n in names if re.match(r"xl/comments/comment\d+\.xml|xl/comments\d+\.xml", n)][0]
    data = patch(data, replace={cpart: lambda b: b.replace(b"</commentList>", b"<comment ref=\"B1\"></commentList>")})
    add("unreadable", data, [("unreadable", "-")])

    sig = '''<?xml version="1.0" encoding="UTF-8"?><Signature xmlns="http://www.w3.org/2000/09/xmldsig#"><SignedInfo/><KeyInfo><X509Data><X509SubjectName>CN=ZQsg</X509SubjectName></X509Data></KeyInfo></Signature>'''
    wb = base()
    data = save(wb)
    data = patch(
        data,
        replace={
            "_rels/.rels": add_rel("rId8", "http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin", "_xmlsignatures/origin.sigs"),
            "[Content_Types].xml": chain(
                ct_default("sigs", "application/vnd.openxmlformats-package.digital-signature-origin"),
                ct_override("_xmlsignatures/sig1.xml", "application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml"),
            ),
        },
        add={
            "_xmlsignatures/origin.sigs": b"",
            "_xmlsignatures/sig1.xml": sig,
            "_xmlsignatures/_rels/origin.sigs.rels": new_rels(("rId1", "http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/signature", "sig1.xml", False)),
        },
    )
    add("signature", data, [("signature", "-")])

    we = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<we:webextension xmlns:we="http://schemas.microsoft.com/office/webextensions/webextension/2010/11" id="{55555555-5555-5555-5555-555555555555}"><we:reference id="wa000001" version="1.0.0.0" store="ko-KR" storeType="OMEX"/><we:properties><we:property name="user" value="&quot;ZQwe 홍길동&quot;"/></we:properties><we:bindings/><we:snapshot xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/></we:webextension>'''
    wb = base()
    data = save(wb)
    data = patch(
        data,
        replace={
            "[Content_Types].xml": ct_override("xl/webextensions/webextension1.xml", "application/vnd.ms-office.webextension+xml"),
            "_rels/.rels": add_rel("rId7", "http://schemas.microsoft.com/office/2011/relationships/webextensiontaskpanes", "xl/webextensions/taskpanes.xml"),
        },
        add={
            "xl/webextensions/webextension1.xml": we,
            "xl/webextensions/taskpanes.xml": '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<wetp:taskpanes xmlns:wetp="http://schemas.microsoft.com/office/webextensions/taskpanes/2010/11" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><wetp:taskpane dockstate="right" visibility="0" width="350" row="0"><wetp:webextensionref r:id="rId1"/></wetp:taskpane></wetp:taskpanes>',
            "xl/webextensions/_rels/taskpanes.xml.rels": new_rels(("rId1", "http://schemas.microsoft.com/office/2011/relationships/webextension", "webextension1.xml", False)),
        },
    )
    add("web-extension", data, [("web-extension", "ZQwe")])

    rd = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<rvData xmlns="http://schemas.microsoft.com/office/spreadsheetml/2017/richdata" count="1"><rv s="0"><v>{pii("rd")}</v></rv></rvData>'''
    wb = base()
    data = save(wb)
    data = patch(
        data,
        replace={
            "[Content_Types].xml": ct_override("xl/richData/rdrichvalue.xml", "application/vnd.ms-excel.rdrichvalue+xml"),
            "xl/_rels/workbook.xml.rels": add_rel("rId98", "http://schemas.microsoft.com/office/2017/06/relationships/rdRichValue", "richData/rdrichvalue.xml"),
        },
        add={"xl/richData/rdrichvalue.xml": rd},
    )
    add("rich-data", data, [("rich-data", "ZQrd")])


# --- writer variants: the same places, written differently -----------------------------

def to_prefixed(b, prefix="x"):
    """Move the default SpreadsheetML namespace to a prefix and shuffle attribute order."""
    s = b.decode()
    ns = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
    s = s.replace(f'xmlns="{ns}"', f'xmlns:{prefix}="{ns}"', 1)

    def tag(m):
        slash, name, rest = m.group(1), m.group(2), m.group(3)
        if ":" in name or name.startswith("?") or name.startswith("!"):
            return m.group(0)
        attrs = re.findall(r'\s+([\w:.-]+)="([^"]*)"', rest)
        tail = "/" if rest.rstrip().endswith("/") else ""
        attrs = list(reversed(attrs))
        a = "".join(f' {k}="{v}"' for k, v in attrs)
        return f"<{slash}{prefix}:{name}{a}{tail}>"

    s = re.sub(r"<(/?)([\w:.-]+)((?:\s+[\w:.-]+=\"[^\"]*\")*\s*/?)>", tag, s)
    return s.encode()


def variants():
    # Prefixed namespace + reversed attribute order (the case P6's regexes missed).
    wb = base()
    h = wb.create_sheet("명단")
    h.sheet_state = "hidden"
    h.append([pii("px")])
    ws = wb.active
    ws["E1"] = pii("pc")
    ws.column_dimensions["E"].hidden = True
    data = save(wb)
    data = patch(data, replace={"xl/workbook.xml": to_prefixed, "xl/worksheets/sheet1.xml": to_prefixed, "xl/worksheets/sheet2.xml": to_prefixed})
    add("prefixed-namespace", data, [("hidden-sheet", "ZQpx"), ("hidden-columns", "ZQpc")])

    # Strict OOXML namespaces.
    wb = base()
    h = wb.create_sheet("명단")
    h.sheet_state = "hidden"
    h.append([pii("sx")])
    data = save(wb)

    def strict(b):
        return (
            b.replace(b"http://schemas.openxmlformats.org/spreadsheetml/2006/main", b"http://purl.oclc.org/ooxml/spreadsheetml/main")
            .replace(b"http://schemas.openxmlformats.org/officeDocument/2006/relationships", b"http://purl.oclc.org/ooxml/officeDocument/relationships")
        )

    rep = {n: strict for n in zipfile.ZipFile(io.BytesIO(data)).namelist() if n.endswith(".xml") or n.endswith(".rels")}
    add("strict-namespace", patch(data, replace=rep), [("hidden-sheet", "ZQsx")])

    # UTF-16 sheet part with entity- and character-reference-encoded text.
    wb = base()
    h = wb.create_sheet("명단")
    h.sheet_state = "hidden"
    h.append(["ZQu16 홍&길동 <010-2345-6789>"])
    data = save(wb)
    add(
        "utf16-part",
        patch(data, replace={"xl/worksheets/sheet2.xml": lambda b: b"\xff\xfe" + b.decode().replace("<worksheet", '<?xml version="1.0" encoding="UTF-16"?><worksheet', 1).replace("ZQu16 홍", "ZQu16 &#xD64D;").encode("utf-16-le")}),
        [("hidden-sheet", "ZQu16")],
    )

    # Inline strings and cells without r attributes.
    wb = base()
    data = save(wb)
    data = patch(
        data,
        replace={
            "xl/worksheets/sheet1.xml": sub(
                r"</sheetData>", f'<row r="9" hidden="1"><c t="inlineStr"><is><r><t>ZQir </t></r><r><t>홍길동</t></r><rPh sb="0" eb="1"><t>ignored</t></rPh></is></c></row></sheetData>'
            )
        },
    )
    add("inline-no-ref", data, [("hidden-rows", "ZQir 홍길동")])


# --- LibreOffice as a second writer ------------------------------------------------------------

def lo_roundtrip(name, data, expect, lo_dir):
    src = os.path.join(lo_dir, name + ".xlsx")
    with open(src, "wb") as f:
        f.write(data)
    out = os.path.join(lo_dir, "out")
    os.makedirs(out, exist_ok=True)
    subprocess.run(
        ["soffice", f"-env:UserInstallation=file://{lo_dir}/profile", "--headless", "--convert-to", "xlsx:Calc MS Excel 2007 XML", "--outdir", out, src],
        check=True,
        capture_output=True,
        timeout=180,
    )
    with open(os.path.join(out, name + ".xlsx"), "rb") as f:
        return normalize(f.read())


LO_SET = ["hidden-sheet", "very-hidden-sheet", "hidden-rows", "hidden-columns", "filtered-rows", "collapsed-group", "invisible-format", "faded-text", "comments", "outside-print-area", "header-footer", "doc-properties"]


def lo_variants(lo_dir):
    by = {n: (d, e) for n, d, e in FIXTURES}
    for n in LO_SET:
        d, e = by[n]
        out = lo_roundtrip(n, d, e, lo_dir)
        # LibreOffice keeps what it understands; it writes its own app.xml (no
        # company) and creator from the file, which the expectation lists.
        exp = list(e)
        if n == "very-hidden-sheet":
            # LibreOffice has no "very hidden": it writes the sheet as hidden.
            exp = [("hidden-sheet", m) for _, m in e]
        if n == "doc-properties":
            exp = [(p, m) for p, m in e if m in ("ZQcr", "ZQlm")]
        add("lo-" + n, out, exp)

    # A chart over a hidden sheet: LibreOffice writes the value caches.
    from openpyxl.chart import BarChart, Reference

    wb = base()
    src = wb.create_sheet("점수")
    src.sheet_state = "hidden"
    src.append(["이름", "점수"])
    src.append(["ZQch 김민준", 90])
    src.append(["이서연", 80])
    ch = BarChart()
    ch.add_data(Reference(src, min_col=2, min_row=1, max_row=3), titles_from_data=True)
    ch.set_categories(Reference(src, min_col=1, min_row=2, max_row=3))
    wb.active.add_chart(ch, "E2")
    out = lo_roundtrip("chart", save(wb), [], lo_dir)
    add("lo-chart", out, [("hidden-sheet", "ZQch"), ("chart-cache", "ZQch")])


def lo_pivot(lo_dir):
    """A real pivot table made by LibreOffice through UNO, source sheet then hidden."""
    import uno
    from com.sun.star.beans import PropertyValue
    from com.sun.star.table import CellAddress, CellRangeAddress

    port = 2002 + os.getpid() % 1000
    proc = subprocess.Popen(
        ["soffice", f"-env:UserInstallation=file://{lo_dir}/profile-uno", "--headless", "--norestore", f"--accept=socket,host=127.0.0.1,port={port};urp;"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        local = uno.getComponentContext()
        resolver = local.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", local)
        ctx = None
        for _ in range(120):
            try:
                ctx = resolver.resolve(f"uno:socket,host=127.0.0.1,port={port};urp;StarOffice.ComponentContext")
                break
            except Exception:
                time.sleep(0.5)
        if ctx is None:
            raise SystemExit("LibreOffice UNO did not start")
        desktop = ctx.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", ctx)
        hidden = PropertyValue()
        hidden.Name, hidden.Value = "Hidden", True
        doc = desktop.loadComponentFromURL("private:factory/scalc", "_blank", 0, (hidden,))
        sheets = doc.Sheets
        sheets.insertNewByName("원본", 1)
        src = sheets.getByName("원본")
        rows = [("이름", "연락처", "반")] + [(f"학생{i}" if i else "ZQlp 김민준", f"010-{1000 + i:04d}-{2000 + i:04d}", float(i % 3 + 1)) for i in range(30)]
        src.getCellRangeByName(f"A1:C{len(rows)}").setDataArray(tuple(tuple(r) for r in rows))
        out = sheets.getByIndex(0)
        dp = out.getDataPilotTables()
        desc = dp.createDataPilotDescriptor()
        rng = CellRangeAddress()
        rng.Sheet, rng.StartColumn, rng.StartRow, rng.EndColumn, rng.EndRow = 1, 0, 0, 2, len(rows) - 1
        desc.setSourceRange(rng)
        fields = desc.getDataPilotFields()
        from com.sun.star.sheet.DataPilotFieldOrientation import ROW, DATA
        from com.sun.star.sheet.GeneralFunction import COUNT

        fields.getByIndex(2).Orientation = ROW
        f0 = fields.getByIndex(0)
        f0.Orientation = DATA
        f0.Function = COUNT
        addr = CellAddress()
        addr.Sheet, addr.Column, addr.Row = 0, 0, 3
        dp.insertNewByName("Pivot1", addr, desc)
        src.IsVisible = False
        target = os.path.join(lo_dir, "lo-pivot.xlsx")
        fil = PropertyValue()
        fil.Name, fil.Value = "FilterName", "Calc MS Excel 2007 XML"
        doc.storeToURL(uno.systemPathToFileUrl(target), (fil,))
        doc.close(True)
        with open(target, "rb") as f:
            data = normalize(f.read())
        add("lo-pivot", data, [("hidden-sheet", "ZQlp"), ("pivot-cache", "ZQlp")])
    finally:
        try:
            desktop.terminate()
        except Exception:
            pass
        proc.terminate()
        try:
            proc.wait(timeout=20)
        except Exception:
            proc.kill()


def write(out_xlsx, out_parts):
    if os.path.isdir(out_parts):
        shutil.rmtree(out_parts)
    os.makedirs(out_parts)
    os.makedirs(out_xlsx, exist_ok=True)
    manifest = []
    for name, data, expect in FIXTURES:
        with open(os.path.join(out_xlsx, name + ".xlsx"), "wb") as f:
            f.write(data)
        z = zipfile.ZipFile(io.BytesIO(data))
        for n in z.namelist():
            if n.endswith("/"):
                continue
            p = os.path.join(out_parts, name, *n.split("/"))
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "wb") as f:
                f.write(z.read(n))
        if not expect:
            manifest.append(f"{name}\t-\t-")
        for place, marker in expect:
            manifest.append(f"{name}\t{place}\t{marker}")
    with open(os.path.join(out_parts, "manifest.tsv"), "w") as f:
        f.write("# fixture\tplace\tmarker (- = finding only)\n")
        f.write("\n".join(manifest) + "\n")
    print(f"{len(FIXTURES)} fixtures, {sum(len(e) for _, _, e in FIXTURES)} planted places -> {out_parts}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--xlsx", default=os.path.join(ROOT, "research/ooxmlscan/fixtures"))
    ap.add_argument("--parts", default=os.path.join(ROOT, "crates/ooxmlscan/tests/fixtures"))
    ap.add_argument("--no-lo", action="store_true", help="skip the LibreOffice-written fixtures")
    a = ap.parse_args()
    control()
    sheets()
    cells()
    notes()
    copies()
    names()
    info()
    objects()
    other()
    variants()
    if not a.no_lo:
        lo_dir = tempfile.mkdtemp(prefix="ooxmlscan-lo-")
        try:
            lo_variants(lo_dir)
            lo_pivot(lo_dir)
        finally:
            shutil.rmtree(lo_dir, ignore_errors=True)
    write(a.xlsx, a.parts)


if __name__ == "__main__":
    main()
