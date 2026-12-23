#!/usr/bin/env python3
"""Write copycheck's test class in every format it reads, from the UTF-8 texts in
crates/copycheck/tests/data/class/ (handout.txt, the assignment sheet, and s01..s08.txt, eight
essays with planted copies):

  NAME.cp949.txt   the text in CP949 with CRLF (Windows Notepad, old Hangul exports)
  NAME.docx        LibreOffice's Word export of the text
  NAME.odt         LibreOffice's ODT export
  NAME.pdf         LibreOffice's PDF export (A4, fonts embedded)
  NAME.html        LibreOffice's web page of the text
  NAME.hwpx        python-hwpx: one paragraph per line
  scan.pdf         a one-page PDF holding only a picture, as a scanner makes (no text)
  ../columns.pdf   LibreOffice's PDF export of s01 set in two columns under its title

The .hwp files are written by the crate's own test (hwp5read's format writer):
COPYCHECK_WRITE_HWP=1 cargo test -p copycheck --release --test fixtures.

usage: make_fixtures.py [DIR]     (default: crates/copycheck/tests/data/class;
                                   needs soffice and python-hwpx, see requirements.txt)
"""
import html
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..'))
NAMES = ['handout'] + [f's{i:02d}' for i in range(1, 9)]


def soffice(src, fmt, outdir, infilter=None):
    cmd = ['soffice', '--headless']
    if infilter:
        cmd += ['--infilter=' + infilter]
    cmd += ['--convert-to', fmt, '--outdir', outdir, src]
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=180)


def write_hwpx(lines, path):
    from hwpx import HwpxDocument
    d = HwpxDocument.new()
    for line in lines:
        d.add_paragraph(line)
    d.save(path)


def write_columns_odt(lines, path):
    """A flat ODT: the first line across the page, the rest in two columns 8 mm apart."""
    para = lambda l: f'<text:p>{html.escape(l)}</text:p>'
    ns = ' '.join(f'xmlns:{p}="urn:oasis:names:tc:opendocument:xmlns:{u}:1.0"' for p, u in (
        ('office', 'office'), ('style', 'style'), ('text', 'text'), ('fo', 'xsl-fo-compatible')))
    open(path, 'w', encoding='utf-8').write(
        f'<?xml version="1.0" encoding="UTF-8"?>\n<office:document {ns} office:version="1.2" '
        'office:mimetype="application/vnd.oasis.opendocument.text"><office:automatic-styles>'
        '<style:style style:name="S" style:family="section"><style:section-properties>'
        '<style:columns fo:column-count="2" fo:column-gap="0.8cm"/></style:section-properties></style:style>'
        f'</office:automatic-styles><office:body><office:text>{para(lines[0])}'
        f'<text:section text:style-name="S" text:name="S">{"".join(map(para, lines[1:]))}</text:section>'
        '</office:text></office:body></office:document>\n')


def write_scan_pdf(path):
    """A one-page PDF holding only a picture (an 8 x 8 grey image)."""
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


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, 'crates/copycheck/tests/data/class')
    with tempfile.TemporaryDirectory() as tmp:
        for name in NAMES:
            text = open(os.path.join(out, name + '.txt'), encoding='utf-8').read()
            lines = text.rstrip('\n').split('\n')
            open(os.path.join(out, name + '.cp949.txt'), 'wb').write('\r\n'.join(lines).encode('cp949') + b'\r\n')
            write_hwpx([l for l in lines if l.strip()], os.path.join(out, name + '.hwpx'))
            src = os.path.join(tmp, name + '.txt')
            shutil.copy(os.path.join(out, name + '.txt'), src)
            for fmt in ('docx', 'odt', 'pdf', 'html'):
                soffice(src, fmt, tmp, infilter='Text (encoded):UTF8,LF,,,')
                shutil.copy(os.path.join(tmp, f'{name}.{fmt}'), os.path.join(out, f'{name}.{fmt}'))
        src = os.path.join(tmp, 'columns.fodt')
        lines = open(os.path.join(out, 's01.txt'), encoding='utf-8').read().split('\n')
        write_columns_odt([l for l in lines if l.strip()], src)
        soffice(src, 'pdf', tmp)
        shutil.copy(os.path.join(tmp, 'columns.pdf'), os.path.join(out, '..', 'columns.pdf'))
    write_scan_pdf(os.path.join(out, 'scan.pdf'))
    print(f'make_fixtures: {len(NAMES)} texts written as .cp949.txt, .docx, .odt, .pdf, .html, .hwpx in {out}')


if __name__ == '__main__':
    main()
