#!/usr/bin/env python3
"""Fixture pairs for doccompare: one service contract in two versions, written as
.txt (UTF-8 and CP949), .docx (python-docx, LibreOffice), .hwpx (python-hwpx), .odt
(LibreOffice), .pdf (LibreOffice: one plain, one on small pages with a running header and
page numbers, so paragraphs and the table run over page breaks), plus documents with tracked
changes (Word XML by hand, python-hwpx's tracking API) and with automatic article numbering,
and PDFs that cannot be compared: a scan (a picture, no text) and one locked with a password.

usage: make_fixtures.py OUT_DIR      (needs python-docx, python-hwpx, soffice)

The two versions come from one list of edits, so what changed is known exactly:
  ('same', block)               in both versions
  ('edit', old, new)            a paragraph or heading changed in place
  ('ins', block) / ('del', block)
  ('from', block) / ('to', block)   a paragraph moved (Word: w:moveFrom / w:moveTo)
  ('table', old_rows, new_rows) a table whose cells changed
A block is ('h1' | 'h2' | 'p', text).
"""
import os, shutil, subprocess, sys, tempfile, zipfile
from xml.sax.saxutils import escape

SPEC = [
    ('same', ('h1', '용역 계약서')),
    ('same', ('p', '주식회사 한빛소프트(이하 "갑"이라 한다)와 주식회사 누리디자인(이하 "을"이라 한다)은 다음과 같이 용역 계약을 맺는다.')),
    ('same', ('h2', '제1조(목적)')),
    ('same', ('p', '이 계약은 갑이 을에게 맡기는 누리집 개편 용역의 범위와 대금, 기간을 정함을 목적으로 한다.')),
    ('same', ('h2', '제2조(용역 범위)')),
    ('same', ('p', '을은 누리집 화면 설계, 디자인, 퍼블리싱을 수행한다.')),
    ('ins', ('p', '을은 개편한 누리집의 사용 설명서를 함께 납품한다.')),
    ('same', ('h2', '제3조(계약 기간)')),
    ('edit', ('p', '계약 기간은 2026년 1월 5일부터 2026년 3월 31일까지로 한다.'),
             ('p', '계약 기간은 2026년 1월 5일부터 2026년 4월 30일까지로 한다.')),
    ('same', ('h2', '제4조(계약 금액)')),
    ('edit', ('p', '계약 금액은 금 9,400,000원(부가가치세 별도)으로 한다.'),
             ('p', '계약 금액은 금 9,900,000원(부가가치세 별도)으로 한다.')),
    ('same', ('h2', '제5조(대금 지급)')),
    ('edit', ('p', '갑은 다음 일정에 따라 대금을 계좌 이체로 지급한다.'),
             ('p', '갑은 다음 일정에 따라 대금을 현금으로 지급한다.')),
    ('table',
     [['회차', '지급 시기', '비율', '금액'],
      ['선금', '계약 체결 후 7일 이내', '30%', '2,820,000원'],
      ['잔금', '검수 완료 후 30일 이내', '70%', '6,580,000원']],
     [['회차', '지급 시기', '비율', '금액'],
      ['선금', '계약 체결 후 7일 이내', '40%', '3,960,000원'],
      ['잔금', '검수 완료 후 14일 이내', '60%', '5,940,000원']]),
    ('same', ('h2', '제6조(검수)')),
    ('edit', ('p', '갑은 납품일로부터 10일 이내에 검수를 마치고 그 결과를 을에게 알린다.'),
             ('p', '갑은 납품일로부터 7일 이내에 검수를 마치고 그 결과를 을에게 알린다.')),
    ('same', ('h2', '제7조(지체상금)')),
    ('edit', ('p', '을이 정한 기간 안에 용역을 마치지 못하면 지체일수 1일마다 계약 금액의 1천분의 1을 지체상금으로 갑에게 낸다.'),
             ('p', '을이 정한 기간 안에 용역을 마치지 못하면 지체일수 1일마다 계약 금액의 1천분의 3을 지체상금으로 갑에게 낸다.')),
    ('from', ('p', '을은 납품한 결과물에 하자가 있으면 갑의 요청을 받은 날부터 지체 없이 고쳐야 한다.')),
    ('same', ('h2', '제8조(비밀 유지)')),
    ('edit', ('p', '을은 이 계약으로 알게 된 갑의 정보를 계약이 끝난 뒤 2년간 남에게 알리지 않는다.'),
             ('p', '을은 이 계약으로 알게 된 갑의 정보를 계약이 끝난 뒤 3년간 남에게 알리지 않는다.')),
    ('same', ('h2', '제9조(계약 해지)')),
    ('same', ('p', '어느 한쪽이 이 계약을 어기면 상대방은 14일 이상의 기간을 정해 고칠 것을 요구하고, 고치지 않으면 계약을 해지할 수 있다.')),
    ('del', ('p', '계약을 해지한 경우 을은 해지한 날까지 수행한 부분의 대금을 청구할 수 있다.')),
    ('to', ('p', '을은 납품한 결과물에 하자가 있으면 갑의 요청을 받은 날부터 지체 없이 고쳐야 한다.')),
    ('same', ('h2', '제10조(분쟁 해결)')),
    ('same', ('p', '이 계약에 관한 분쟁은 서울중앙지방법원을 관할 법원으로 한다.')),
    ('edit', ('p', '2026년 1월 2일'), ('p', '2026년 1월 9일')),
    ('same', ('p', '갑: 주식회사 한빛소프트 대표이사 김가람')),
    ('same', ('p', '을: 주식회사 누리디자인 대표이사 이나래')),
]


def version(which):
    """Blocks of version 1 or 2: ('h1'|'h2'|'p', text) or ('table', rows)."""
    out = []
    for op in SPEC:
        k = op[0]
        if k == 'same':
            out.append(op[1])
        elif k == 'edit':
            out.append(op[1] if which == 1 else op[2])
        elif k == 'table':
            out.append(('table', op[1] if which == 1 else op[2]))
        elif (k in ('del', 'from') and which == 1) or (k in ('ins', 'to') and which == 2):
            out.append(op[1])
    return out


def write_txt(blocks, path, encoding):
    lines = []
    for b in blocks:
        if b[0] == 'table':
            lines += ['\t'.join(r) for r in b[1]]
        else:
            lines.append(b[1])
        if b[0] in ('h1',):
            lines.append('')
    data = ('\r\n' if encoding == 'cp949' else '\n').join(lines) + '\n'
    open(path, 'wb').write(data.encode(encoding))


def write_docx(blocks, path, setup=None):
    import docx
    d = docx.Document()
    if setup:
        setup(d)
    for b in blocks:
        if b[0] == 'h1':
            d.add_heading(b[1], 1)
        elif b[0] == 'h2':
            d.add_heading(b[1], 2)
        elif b[0] == 'p':
            d.add_paragraph(b[1])
        else:
            rows = b[1]
            t = d.add_table(rows=len(rows), cols=len(rows[0]))
            t.style = 'Table Grid'
            for i, r in enumerate(rows):
                for j, v in enumerate(r):
                    t.cell(i, j).text = v
    d.save(path)


def write_hwpx(blocks, path, tracked_edits=None):
    from hwpx import HwpxDocument
    d = HwpxDocument.new()
    first = True
    paras = []
    for b in blocks:
        if b[0] in ('h1', 'h2'):
            # Plain paragraphs, as Korean contracts are usually written in Hangul: python-hwpx's
            # add_heading uses the outline styles (개요 1, 개요 2), which Hangul shows numbered
            # ("1.", "가."), and the other formats have no such numbers.
            p = d.add_paragraph(b[1])
        elif b[0] == 'p':
            p = d.add_paragraph(b[1])
        else:
            rows = b[1]
            t = d.add_table(len(rows), len(rows[0]))
            for i, r in enumerate(rows):
                for j, v in enumerate(r):
                    t.set_cell_text(i, j, v)
            continue
        paras.append((b[1], p))
    for old, new in tracked_edits or []:
        for text, p in paras:
            if text == old:
                pre = 0
                while pre < min(len(old), len(new)) and old[pre] == new[pre]:
                    pre += 1
                suf = 0
                while suf < min(len(old), len(new)) - pre and old[-1 - suf] == new[-1 - suf]:
                    suf += 1
                # python-hwpx replaces the first occurrence: widen the old piece until it is unique
                while pre > 0 and old.count(old[pre:len(old) - suf]) > 1:
                    pre -= 1
                d.tracking.replace(p, old[pre:len(old) - suf], new[pre:len(new) - suf],
                                   author='검토자', date='2026-01-08T09:00:00Z')
                break
    d.save(path)


def write_docx_paged(blocks, path):
    """Small pages (A5) with a header and a page number footer: the PDF of it breaks paragraphs
    and the table over pages."""
    from docx.shared import Mm
    from docx.oxml import parse_xml

    def setup(d):
        sec = d.sections[0]
        sec.page_width, sec.page_height = Mm(148), Mm(210)
        sec.left_margin = sec.right_margin = Mm(15)
        sec.top_margin = sec.bottom_margin = Mm(20)
        sec.header.paragraphs[0].text = '용역 계약서(수정안) — 대외비'
        f = sec.footer.paragraphs[0]
        f.add_run('- ')
        f._p.append(parse_xml('<w:fldSimple xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" '
                              'w:instr="PAGE"><w:r><w:t>1</w:t></w:r></w:fldSimple>'))
        f.add_run(' -')
    write_docx(blocks, path, setup)


def write_scan_pdf(path):
    """A one-page PDF holding only a picture (an 8 x 8 grey image), as a scanner makes."""
    img = bytes([128]) * 64
    content = b'q 400 0 0 560 97 141 cm /Im1 Do Q'
    objs = [
        b'<< /Type /Catalog /Pages 2 0 R >>',
        b'<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
        b'<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /XObject << /Im1 5 0 R >> >> /Contents 4 0 R >>',
        b'<< /Length %d >>\nstream\n' % len(content) + content + b'\nendstream',
        b'<< /Type /XObject /Subtype /Image /Width 8 /Height 8 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length 64 >>\nstream\n' + img + b'\nendstream',
    ]
    out = bytearray(b'%PDF-1.4\n')
    offs = []
    for i, o in enumerate(objs, 1):
        offs.append(len(out))
        out += b'%d 0 obj\n' % i + o + b'\nendobj\n'
    x = len(out)
    out += b'xref\n0 %d\n0000000000 65535 f \n' % (len(objs) + 1)
    for o in offs:
        out += b'%010d 00000 n \n' % o
    out += b'trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n' % (len(objs) + 1, x)
    open(path, 'wb').write(bytes(out))


def soffice(src, fmt, outdir):
    subprocess.run(['soffice', '--headless', '--convert-to', fmt, '--outdir', outdir, src],
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=180)


# ---- Word packages written by hand: tracked changes, automatic numbering

CT = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/></Types>'''
RELS = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>'''
DOC_RELS = '''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/></Relationships>'''
W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'
STYLES = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles {W}><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Article"><w:name w:val="조문 제목"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/></w:rPr></w:style></w:styles>'''
NUMBERING = f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering {W}><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="제%1조"/><w:lvlJc w:val="left"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>'''
ATTR = 'w:id="{id}" w:author="검토자" w:date="2026-01-08T09:00:00Z"'


def run(text, tag='w:t'):
    return f'<w:r><{tag} xml:space="preserve">{escape(text)}</{tag}></w:r>' if text else ''


class Ids:
    n = 100

    def next(self):
        self.n += 1
        return self.n


def para(text, style=None, runs=None, mark=None):
    ppr = ''
    if style or mark:
        ppr = '<w:pPr>' + (f'<w:pStyle w:val="{style}"/>' if style else '') + (f'<w:rPr>{mark}</w:rPr>' if mark else '') + '</w:pPr>'
    return f'<w:p>{ppr}{runs if runs is not None else run(text)}</w:p>'


def style_of(kind):
    return {'h1': 'Heading1', 'h2': 'Heading2'}.get(kind)


def edit_runs(old, new, ids):
    pre = 0
    while pre < min(len(old), len(new)) and old[pre] == new[pre]:
        pre += 1
    suf = 0
    while suf < min(len(old), len(new)) - pre and old[-1 - suf] == new[-1 - suf]:
        suf += 1
    x, y = old[pre:len(old) - suf], new[pre:len(new) - suf]
    out = run(old[:pre])
    if x:
        out += f'<w:del {ATTR.format(id=ids.next())}>{run(x, "w:delText")}</w:del>'
    if y:
        out += f'<w:ins {ATTR.format(id=ids.next())}>{run(y)}</w:ins>'
    return out + run(old[len(old) - suf:])


def tracked_body():
    ids = Ids()
    body = []
    for op in SPEC:
        k = op[0]
        if k == 'same':
            body.append(para(op[1][1], style_of(op[1][0])))
        elif k == 'edit':
            body.append(para(None, style_of(op[1][0]), edit_runs(op[1][1], op[2][1], ids)))
        elif k in ('ins', 'del', 'from', 'to'):
            tag = {'ins': 'w:ins', 'del': 'w:del', 'from': 'w:moveFrom', 'to': 'w:moveTo'}[k]
            t = 'w:delText' if k in ('del', 'from') else 'w:t'
            mark_tag = 'w:ins' if k in ('ins', 'to') else 'w:del'
            mark = f'<{mark_tag} {ATTR.format(id=ids.next())}/>'
            body.append(para(None, style_of(op[1][0]), f'<{tag} {ATTR.format(id=ids.next())}>{run(op[1][1], t)}</{tag}>', mark))
        elif k == 'table':
            rows = []
            for ro, rn in zip(op[1], op[2]):
                cells = ''.join(
                    f'<w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/></w:tcPr>{para(None, None, edit_runs(a, b, ids) if a != b else run(a))}</w:tc>'
                    for a, b in zip(ro, rn))
                rows.append(f'<w:tr>{cells}</w:tr>')
            body.append('<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/></w:tblPr>' + ''.join(rows) + '</w:tbl>')
    return ''.join(body)


def numbered_body():
    """Version 1 with article headings numbered automatically (제%1조) and their titles typed."""
    out = []
    for b in version(1):
        if b[0] == 'table':
            rows = ''.join('<w:tr>' + ''.join(f'<w:tc>{para(v)}</w:tc>' for v in r) + '</w:tr>' for r in b[1])
            out.append(f'<w:tbl>{rows}</w:tbl>')
        elif b[0] == 'h2':
            out.append(para(b[1].split('조', 1)[1], 'Article'))
        else:
            out.append(para(b[1], style_of(b[0])))
    return ''.join(out)


def write_word(body, path):
    doc = f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<w:document {W}><w:body>{body}<w:sectPr/></w:body></w:document>'
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr('[Content_Types].xml', CT)
        z.writestr('_rels/.rels', RELS)
        z.writestr('word/_rels/document.xml.rels', DOC_RELS)
        z.writestr('word/document.xml', doc)
        z.writestr('word/styles.xml', STYLES)
        z.writestr('word/numbering.xml', NUMBERING)


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    v1, v2 = version(1), version(2)
    write_txt(v1, os.path.join(out, 'contract-v1.txt'), 'utf-8')
    write_txt(v2, os.path.join(out, 'contract-v2.txt'), 'cp949')
    write_docx(v1, os.path.join(out, 'contract-v1.docx'))
    write_docx(v2, os.path.join(out, 'contract-v2.docx'))
    write_hwpx(v1, os.path.join(out, 'contract-v1.hwpx'))
    write_hwpx(v2, os.path.join(out, 'contract-v2.hwpx'))
    tmp = tempfile.mkdtemp()
    try:
        for v in ('v1', 'v2'):
            soffice(os.path.join(out, f'contract-{v}.docx'), 'odt', tmp)
            shutil.copy(os.path.join(tmp, f'contract-{v}.odt'), os.path.join(out, f'contract-{v}.odt'))
        # LibreOffice's own Word file, from its ODT
        shutil.copy(os.path.join(out, 'contract-v2.odt'), os.path.join(tmp, 'contract-v2-lo.odt'))
        soffice(os.path.join(tmp, 'contract-v2-lo.odt'), 'docx', tmp)
        shutil.copy(os.path.join(tmp, 'contract-v2-lo.docx'), os.path.join(out, 'contract-v2-lo.docx'))
        # PDF: LibreOffice's export of the Word files, and of v2 on small pages
        for v in ('v1', 'v2'):
            soffice(os.path.join(out, f'contract-{v}.docx'), 'pdf', tmp)
            shutil.copy(os.path.join(tmp, f'contract-{v}.pdf'), os.path.join(out, f'contract-{v}.pdf'))
        write_docx_paged(v2, os.path.join(out, 'contract-v2-paged.docx'))
        soffice(os.path.join(out, 'contract-v2-paged.docx'), 'pdf', tmp)
        shutil.copy(os.path.join(tmp, 'contract-v2-paged.pdf'), os.path.join(out, 'contract-v2-paged.pdf'))
        from pypdf import PdfReader, PdfWriter
        w = PdfWriter(clone_from=PdfReader(os.path.join(out, 'contract-v1.pdf')))
        w.encrypt(user_password='1234', owner_password='1234', algorithm='AES-128')
        with open(os.path.join(out, 'contract-locked.pdf'), 'wb') as fh:
            w.write(fh)
        write_scan_pdf(os.path.join(out, 'contract-scan.pdf'))
        # tracked changes: Word by hand (accept = v2, reject = v1); ODT through LibreOffice
        write_word(tracked_body(), os.path.join(out, 'contract-tracked.docx'))
        soffice(os.path.join(out, 'contract-tracked.docx'), 'odt', tmp)
        shutil.copy(os.path.join(tmp, 'contract-tracked.odt'), os.path.join(out, 'contract-tracked.odt'))
    finally:
        shutil.rmtree(tmp)
    edits = [(op[1][1], op[2][1]) for op in SPEC if op[0] == 'edit']
    write_hwpx(v1, os.path.join(out, 'contract-tracked.hwpx'), tracked_edits=edits)
    write_word(numbered_body(), os.path.join(out, 'contract-v1-numbered.docx'))
    for n in sorted(os.listdir(out)):
        print(f'{n:32} {os.path.getsize(os.path.join(out, n)):>7} B')


if __name__ == '__main__':
    main()
