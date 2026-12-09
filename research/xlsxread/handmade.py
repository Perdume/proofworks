#!/usr/bin/env python3
"""Hand-written workbooks for xlsxread's fixtures: package and XML shapes that openpyxl and
LibreOffice do not write but Excel, other tools and old files do.

    python3 handmade.py OUT_DIR

- prefixed.xlsx: SpreadsheetML under an `x:` prefix; rows and cells without `r`; inline
  strings with rich runs and phonetic guides; `_xHHHH_` escapes (including `_x005F_` and
  a surrogate pair); CDATA, entities and character references; `t="str"`, `t="b"`,
  `t="e"`, `t="d"`; a shared formula and its copies, an array formula; an empty `<v/>`;
  merged ranges; a hidden and a very hidden sheet; absolute relationship targets.
- date1904.xlsx: the 1904 date system, dates and times through several formats.
- strict.xlsx: Strict OOXML namespaces and relationship types, the shared strings part in
  UTF-16 with a byte order mark, styles found through the relationship only.
- builtin-ko.xlsx: every built-in number format id with no `<numFmt>`, for the Korean
  locale-dependent ones (5-8, 14, 22, 27-36, 41-44, 50-58).
- odd-package.xlsx: workbook part outside `xl/` (found through `_rels/.rels`), part names
  with `%20`, a sheet whose relationship is missing, a chart sheet.
"""
import os
import sys
import zipfile

MAIN = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main'
REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
PKG = 'http://schemas.openxmlformats.org/package/2006/relationships'
T = REL + '/'
CT = '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>'


def write(path, parts):
    # fixed timestamps and order: the same bytes on every run (make verify-full compares)
    with zipfile.ZipFile(path, 'w') as z:
        for name, data in [('[Content_Types].xml', CT)] + list(parts.items()):
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, data if isinstance(data, bytes) else data.encode('utf-8'))


def rels(*items, ns=PKG):
    body = ''.join(f'<Relationship Id="{i}" Type="{t}" Target="{g}"/>' for i, t, g in items)
    return f'<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{ns}">{body}</Relationships>'


def prefixed(out):
    wb = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<x:workbook xmlns:x="{MAIN}" xmlns:r="{REL}"><x:workbookPr/><x:sheets>
<x:sheet name="본문 &amp; 메모" sheetId="1" r:id="rId1"/>
<x:sheet name="숨김" sheetId="2" state="hidden" r:id="rId2"/>
<x:sheet name="Very" sheetId="3" state="veryHidden" r:id="rId3"/>
</x:sheets></x:workbook>'''
    sst = f'''<?xml version="1.0" encoding="UTF-8"?>
<x:sst xmlns:x="{MAIN}" count="4" uniqueCount="4">
<x:si><x:t>plain</x:t></x:si>
<x:si><x:r><x:rPr><x:b/></x:rPr><x:t>굵게</x:t></x:r><x:r><x:t xml:space="preserve"> 보통 </x:t></x:r><x:rPh sb="0" eb="1"><x:t>くっ</x:t></x:rPh><x:phoneticPr fontId="1"/></x:si>
<x:si><x:t>line1_x000D_&#10;line2 _x005F_x0041_ _xD83D__xDE00_ &lt;tag&gt; &#xAC00;</x:t></x:si>
<x:si><x:t/></x:si>
</x:sst>'''
    styles = f'''<?xml version="1.0" encoding="UTF-8"?>
<x:styleSheet xmlns:x="{MAIN}"><x:numFmts count="3">
<x:numFmt numFmtId="164" formatCode="yyyy&quot;년&quot; m&quot;월&quot; d&quot;일&quot; aaaa"/>
<x:numFmt numFmtId="165" formatCode="#,##0&quot;원&quot;"/>
<x:numFmt numFmtId="166" formatCode="00000"/>
</x:numFmts>
<x:cellStyleXfs count="1"><x:xf numFmtId="14"/></x:cellStyleXfs>
<x:cellXfs count="6"><x:xf numFmtId="0"/><x:xf numFmtId="164" applyNumberFormat="1"/><x:xf numFmtId="165"/><x:xf numFmtId="166"/><x:xf numFmtId="10"/><x:xf numFmtId="22"/></x:cellXfs>
<x:dxfs count="1"><x:dxf><x:numFmt numFmtId="164" formatCode="0.0"/></x:dxf></x:dxfs>
</x:styleSheet>'''
    s1 = f'''<?xml version="1.0" encoding="UTF-8"?>
<!-- a comment --><x:worksheet xmlns:x="{MAIN}" xmlns:r="{REL}"><x:dimension ref="A1:F9"/><x:sheetData>
<x:row r="1"><x:c r="A1" t="s"><x:v>0</x:v></x:c><x:c r="B1" t="s"><x:v>1</x:v></x:c><x:c r="C1" t="s"><x:v>2</x:v></x:c><x:c r="D1" t="s"><x:v>3</x:v></x:c></x:row>
<x:row><x:c><x:v>45306</x:v></x:c><x:c s="1"><x:v>45306</x:v></x:c><x:c s="2"><x:v>1234567</x:v></x:c><x:c s="3"><x:v>1234</x:v></x:c><x:c s="4"><x:v>0.12345</x:v></x:c><x:c s="5"><x:v>45306.75</x:v></x:c></x:row>
<x:row r="4"><x:c r="A4" t="inlineStr"><x:is><x:r><x:t>인라인</x:t></x:r><x:r><x:rPr><x:i/></x:rPr><x:t xml:space="preserve"> 문자열</x:t></x:r><x:rPh><x:t>ignored</x:t></x:rPh></x:is></x:c>
<x:c r="B4" t="str"><x:f>"a"&amp;"b"</x:f><x:v>ab</x:v></x:c><x:c r="C4" t="b"><x:v>1</x:v></x:c><x:c r="D4" t="b"><x:f>1&gt;2</x:f><x:v>0</x:v></x:c><x:c r="E4" t="e"><x:f>1/0</x:f><x:v>#DIV/0!</x:v></x:c><x:c r="F4" t="d" s="1"><x:v>2024-01-15T00:00:00</x:v></x:c></x:row>
<x:row r="5"><x:c r="A5"><x:v>1</x:v></x:c><x:c r="B5"><x:f t="shared" ref="B5:B8" si="0">A5*2+$A$5+SUM(A$5:A5)</x:f><x:v>4</x:v></x:c></x:row>
<x:row r="6"><x:c r="A6"><x:v>2</x:v></x:c><x:c r="B6"><x:f t="shared" si="0"/><x:v>7</x:v></x:c><x:c r="C6"><x:f t="array" ref="C6:C7">SUM(A5:A6*2)</x:f><x:v>6</x:v></x:c></x:row>
<x:row r="7"><x:c r="A7"><x:v>3</x:v></x:c><x:c r="B7"><x:f t="shared" si="0"/><x:v>13</x:v></x:c><x:c r="C7"><x:v>0</x:v></x:c><x:c r="D7"><x:f>NOW()</x:f><x:v/></x:c></x:row>
<x:row r="8"><x:c r="A8"><x:v>4</x:v></x:c><x:c r="B8"><x:f t="shared" si="0"/><x:v>15</x:v></x:c><x:c r="C8" t="inlineStr"><x:is><x:t><![CDATA[<cdata> & "quotes"]]></x:t></x:is></x:c></x:row>
<x:row r="9"><x:c r="F9" s="3"/></x:row>
</x:sheetData><x:mergeCells count="2"><x:mergeCell ref="D5:E6"/><x:mergeCell ref="A9:C9"/></x:mergeCells>
<x:conditionalFormatting sqref="A1"><x:cfRule type="expression" priority="1"><x:formula>A1&gt;0</x:formula></x:cfRule></x:conditionalFormatting>
</x:worksheet>'''
    s2 = f'<x:worksheet xmlns:x="{MAIN}"><x:sheetData><x:row r="2"><x:c r="B2" t="inlineStr"><x:is><x:t>hidden</x:t></x:is></x:c></x:row></x:sheetData></x:worksheet>'
    s3 = f'<worksheet xmlns="{MAIN}"><sheetData><row r="1"><c r="A1"><v>3.5</v></c></row></sheetData></worksheet>'
    write(os.path.join(out, 'prefixed.xlsx'), {
        '_rels/.rels': rels(('rId1', T + 'officeDocument', 'xl/workbook.xml')),
        'xl/workbook.xml': wb,
        'xl/_rels/workbook.xml.rels': rels(('rId1', T + 'worksheet', '/xl/worksheets/sheet1.xml'),
                                           ('rId2', T + 'worksheet', 'worksheets/sheet2.xml'),
                                           ('rId3', T + 'worksheet', './worksheets/../worksheets/sheet3.xml'),
                                           ('rId4', T + 'sharedStrings', 'sharedStrings.xml'),
                                           ('rId5', T + 'styles', 'styles.xml'),
                                           ('rId6', T + 'hyperlink', 'https://example.invalid/')),
        'xl/sharedStrings.xml': sst, 'xl/styles.xml': styles,
        'xl/worksheets/sheet1.xml': s1, 'xl/worksheets/sheet2.xml': s2, 'xl/worksheets/sheet3.xml': s3,
    })


def date1904(out):
    wb = f'<workbook xmlns="{MAIN}" xmlns:r="{REL}"><workbookPr date1904="1"/><sheets><sheet name="1904" sheetId="1" r:id="rId1"/></sheets></workbook>'
    styles = f'''<styleSheet xmlns="{MAIN}"><numFmts count="2"><numFmt numFmtId="164" formatCode="yyyy-mm-dd hh:mm:ss"/><numFmt numFmtId="165" formatCode="[$-412]yyyy&quot;년&quot; mmmm d&quot;일&quot; dddd AM/PM h:mm"/></numFmts>
<cellXfs count="5"><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="164"/><xf numFmtId="165"/><xf numFmtId="46"/></cellXfs></styleSheet>'''
    rows = []
    for i, v in enumerate(['0', '1', '43844', '43844.5', '-1', '2957003', '2957004', '0.25', '1.5']):
        rows.append(f'<row r="{i + 1}"><c r="A{i + 1}"><v>{v}</v></c><c r="B{i + 1}" s="1"><v>{v}</v></c><c r="C{i + 1}" s="2"><v>{v}</v></c><c r="D{i + 1}" s="3"><v>{v}</v></c><c r="E{i + 1}" s="4"><v>{v}</v></c></row>')
    sheet = f'<worksheet xmlns="{MAIN}"><sheetData>{"".join(rows)}</sheetData></worksheet>'
    write(os.path.join(out, 'date1904.xlsx'), {
        '_rels/.rels': rels(('rId1', T + 'officeDocument', 'xl/workbook.xml')),
        'xl/workbook.xml': wb,
        'xl/_rels/workbook.xml.rels': rels(('rId1', T + 'worksheet', 'worksheets/sheet1.xml'), ('rId2', T + 'styles', 'styles.xml')),
        'xl/styles.xml': styles, 'xl/worksheets/sheet1.xml': sheet,
    })


def strict(out):
    SM = 'http://purl.oclc.org/ooxml/spreadsheetml/main'
    SR = 'http://purl.oclc.org/ooxml/officeDocument/relationships'
    wb = f'<workbook xmlns="{SM}" xmlns:r="{SR}" conformance="strict"><workbookPr dateCompatibility="0"/><sheets><sheet name="Strict" sheetId="1" r:id="rId1"/></sheets></workbook>'
    sst = f'<?xml version="1.0" encoding="UTF-16"?><sst xmlns="{SM}"><si><t>UTF-16 한글</t></si><si><t>second</t></si></sst>'.encode('utf-16')
    styles = f'<styleSheet xmlns="{SM}"><numFmts count="1"><numFmt numFmtId="200" formatCode="0.00%"/></numFmts><cellXfs count="3"><xf numFmtId="0"/><xf numFmtId="200"/><xf numFmtId="14"/></cellXfs></styleSheet>'
    sheet = f'<worksheet xmlns="{SM}"><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" s="1"><v>0.5</v></c><c r="D1" s="2"><v>45306</v></c></row></sheetData></worksheet>'
    write(os.path.join(out, 'strict.xlsx'), {
        '_rels/.rels': rels(('rId1', SR + '/officeDocument', 'xl/workbook.xml')),
        'xl/workbook.xml': wb,
        'xl/_rels/workbook.xml.rels': rels(('rId1', SR + '/worksheet', 'worksheets/sheet1.xml'),
                                           ('rId2', SR + '/sharedStrings', 'strings.xml'),
                                           ('rId3', SR + '/styles', 'theme/mystyles.xml')),
        'xl/strings.xml': sst, 'xl/theme/mystyles.xml': styles, 'xl/worksheets/sheet1.xml': sheet,
    })


def builtin_ko(out):
    ids = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 27, 28, 29, 30, 31, 32,
           33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 81]
    xfs = ''.join(f'<xf numFmtId="{i}"/>' for i in ids)
    styles = f'<styleSheet xmlns="{MAIN}"><cellXfs count="{len(ids)}">{xfs}</cellXfs></styleSheet>'
    rows = []
    for k, i in enumerate(ids):
        cells = ''.join(f'<c r="{col}{k + 1}" s="{k}"><v>{v}</v></c>' for col, v in zip('ABCD', ['45306.6543', '-1234.5', '0', '0.375']))
        rows.append(f'<row r="{k + 1}">{cells}<c r="E{k + 1}" s="{k}" t="inlineStr"><is><t>텍스트</t></is></c><c r="F{k + 1}"><v>{i}</v></c></row>')
    sheet = f'<worksheet xmlns="{MAIN}"><sheetData>{"".join(rows)}</sheetData></worksheet>'
    wb = f'<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="builtin" sheetId="1" r:id="rId1"/></sheets></workbook>'
    write(os.path.join(out, 'builtin-ko.xlsx'), {
        'xl/workbook.xml': wb,  # no _rels/.rels: the default name is used
        'xl/_rels/workbook.xml.rels': rels(('rId1', T + 'worksheet', 'worksheets/sheet1.xml')),
        'xl/styles.xml': styles, 'xl/worksheets/sheet1.xml': sheet,
    })


def odd_package(out):
    wb = f'<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="Space Name" sheetId="1" r:id="rId1"/><sheet name="Chart" sheetId="2" r:id="rId2"/><sheet name="NoRel" sheetId="3" r:id="rId9"/></sheets></workbook>'
    sheet = f'<worksheet xmlns="{MAIN}"><sheetData><row r="3"><c r="C3" t="inlineStr"><is><t>found via %20</t></is></c></row></sheetData></worksheet>'
    chart = f'<chartsheet xmlns="{MAIN}"><sheetViews><sheetView workbookViewId="0"/></sheetViews></chartsheet>'
    write(os.path.join(out, 'odd-package.xlsx'), {
        '_rels/.rels': rels(('rId1', T + 'officeDocument', 'book/main.xml')),
        'book/main.xml': wb,
        'book/_rels/main.xml.rels': rels(('rId1', T + 'worksheet', 'sheets/my%20sheet.xml'),
                                         ('rId2', T + 'chartsheet', 'charts/c1.xml')),
        'book/sheets/my sheet.xml': sheet, 'book/charts/c1.xml': chart,
    })


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    prefixed(out)
    date1904(out)
    strict(out)
    builtin_ko(out)
    odd_package(out)


if __name__ == '__main__':
    main()
