#!/usr/bin/env python3
"""Writes the fixed diagnosis corpus crates/csvfix/tests/data/diag/*.

Each file is one situation people meet when a CSV goes through Excel. The expected
diagnosis for each lives next to it (*.expect, written by `UPDATE_EXPECT=1 cargo test -p
csvfix --test diag`) and is reviewed by hand; this script only makes the inputs, so files
in encodings other than UTF-8 can be rebuilt from readable source text.
"""
import os, sys

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'crates', 'csvfix', 'tests', 'data', 'diag')

CUSTOMERS = (
    '이름,전화번호,우편번호,카드번호,주문번호,금액,날짜,메모\r\n'
    '홍길동,01012345678,06236,1234567812345678,202412090001,"1,000",1-2,=SUM(A1)\r\n'
    '김철수,010-9876-5432,12345,9876543210987654,202412090002,2500,2024-01-05,+82 10\r\n'
    '이영희,01055550000,04524,4111111111111111,202412090003,12000,3/4,보통 메모\r\n'
)

FILES = {
    # Korean, written by a web service: UTF-8 without BOM -> Excel shows mojibake
    'customers-utf8.csv': CUSTOMERS.encode('utf-8'),
    # the same with BOM: Korean fine, values still change
    'customers-bom.csv': b'\xef\xbb\xbf' + CUSTOMERS.encode('utf-8'),
    # the same saved by old Windows tools
    'customers-cp949.csv': CUSTOMERS.encode('cp949'),
    # Excel "Unicode text" export: UTF-16LE with BOM, tab separated
    'unicode-text.txt': b'\xff\xfe' + CUSTOMERS.replace(',', '\t').replace('"1\t000"', '1,000').encode('utf-16-le'),
    # European export: semicolons, decimal commas
    'semicolon.csv': 'Artikel;Preis;Menge;Code\n Schrauben;1,50;100;007\nMuttern;0,25;2000;0420\n'.encode('utf-8'),
    'tabs.tsv': '상품명\t바코드\t재고\n볼펜\t8801234567890\t12\n공책\t0880123456789\t5\n'.encode('utf-8'),
    'pipes.txt': 'id|name|zip\n1|kim|01234\n2|lee|98765\n'.encode('utf-8'),
    # one line UTF-8, others CP949 (a file appended to by two programs)
    'mixed.csv': '이름,도시\n'.encode('cp949') + '박지성,서울\n'.encode('utf-8') + '손흥민,춘천\n'.encode('cp949'),
    # bytes that are neither: a cut multi-byte sequence and stray high bytes
    'damaged.csv': '이름,값\n가나다,1\n'.encode('utf-8') + b'\xea\xb0,2\n\xff\xfe\xfd,3\n',
    'quotes.csv': ('a,b,c\n"multi\nline",x,"say ""hi"""\n1,"open"text,3\nno"quote,5,6\r7,8,9\n"never closed,10\n').encode('utf-8'),
    'ragged.csv': 'a,b,c\n1,2,3\n4,5\n6,7,8,9\n\n10,11,12\n'.encode('utf-8'),
    'excel-tricks.csv': (
        'gene,date-like,time-like,bool,number-like,money\n'
        'SEP1,1-2,10:30,true,1E5,"₩1,000"\n'
        'MARCH1,3/4,1:2,TRUE,(123),$5\n'
        'DEC1,2026-12,9:05:03,False,123-,50%\n'
        'OCT4,2026-12-09,12:00 PM,yes,.5,"1,234.50"\n'
        'APR10,12/31/2026,25:00,no,1.50,-0\n'
        'MAR-1,Jan-2026,10:30:00,TRUE,+1,3.14159265358979\n'
    ).encode('utf-8'),
    'numbers-only.csv': '1,2,3\n4,5,6\n7,8,9\n'.encode('utf-8'),
    # macOS: decomposed Hangul (NFD), plus characters CP949 cannot hold
    'mac-nfd.csv': ('이름,메모\n' + '한글' + ',좋아요 😀\n김똠,café — ok ✔\n').encode('utf-8'),
    'formulas.csv': (
        'name,comment\n'
        'a,=1+1\n'
        "b,=cmd|' /C calc'!A0\n"
        'c,@SUM(1)\n'
        'd,+1+1\n'
        'e,-2+3\n'
        'f,-\n'
        'g,\t=tab first\n'
    ).encode('utf-8'),
    'spaces.csv': 'name,code\n kim ,001\nlee,  002\n park　,3\n'.encode('utf-8'),
    'empty.csv': b'',
    'header-only.csv': '이름,전화번호\n'.encode('utf-8'),
}

def main():
    os.makedirs(OUT, exist_ok=True)
    for name, data in FILES.items():
        with open(os.path.join(OUT, name), 'wb') as f:
            f.write(data)
    print(f'wrote {len(FILES)} files to {os.path.normpath(OUT)}')

if __name__ == '__main__':
    sys.exit(main())
