# Probe 1: how much of a typical Korean order-export CSV does a spreadsheet app change on open,
# and does a "text-preserving XLSX" keep every cell? Spreadsheet = LibreOffice headless (Excel proxy).
import csv, random, subprocess, zipfile, time, os, io, sys
from xml.sax.saxutils import escape
import openpyxl
random.seed(7)
N = int(sys.argv[1]) if len(sys.argv) > 1 else 2000
hdr = ['주문번호','받는분','휴대폰','우편번호','카드번호','계좌번호','상품코드','옵션','수량','금액','메모']
names = ['김민준','이서연','박지호','최수아','정예준','강하은','조도윤','윤지우']
rows = [hdr]
for i in range(N):
    rows.append([
        '2026120' + str(random.randrange(10**12, 10**13)),            # 20-digit order no
        random.choice(names),
        '010' + str(random.randrange(10**7, 10**8)),                   # 01012345678
        '0' + str(random.randrange(1000, 9999)) if random.random()<.4 else str(random.randrange(10000, 63999)),
        '4' + str(random.randrange(10**14, 10**15)),                   # 16-digit card no
        str(random.randrange(10**11, 10**12)),                         # 12-digit account
        random.choice(['00123','1E5','2E3','A-100','0007']),
        random.choice(['1-2','3/4','10-12','빨강/L','SEP1','MAR3']),
        str(random.randint(1,5)),
        str(random.randrange(1000, 100000)),
        random.choice(['','부재시 문앞','=1+1','-빠른배송','@문의','✔︎ 확인 😀']),
    ])
with open('orders.csv','w',newline='',encoding='utf-8') as f: csv.writer(f).writerows(rows)
cells = sum(len(r) for r in rows)
def lo_convert(src, fmt, outdir, infilter=None):
    cmd = ['soffice','--headless','--calc','--convert-to',fmt,'--outdir',outdir]
    if infilter: cmd += ['--infilter='+infilter]
    subprocess.run(cmd+[src], check=True, capture_output=True, timeout=300)
# (a) open the CSV the default way (UTF-8 import, standard type detection) and save as xlsx
t=time.time(); lo_convert('orders.csv','xlsx','lo', 'CSV:44,34,76,1'); t_lo=time.time()-t
wb = openpyxl.load_workbook('lo/orders.xlsx'); ws = wb.active
def shown(v):
    if v is None: return ''
    if isinstance(v,float) and v.is_integer(): return str(int(v))
    return str(v)
changed = {}
for r_i, row in enumerate(ws.iter_rows(values_only=True)):
    for c_i, v in enumerate(row):
        if shown(v) != rows[r_i][c_i]:
            changed.setdefault(hdr[c_i],0); changed[hdr[c_i]] += 1
print(f'cells={cells}  spreadsheet import changed {sum(changed.values())} cells ({100*sum(changed.values())/cells:.1f}%) in {t_lo:.1f}s')
for k,v in sorted(changed.items(), key=lambda x:-x[1]): print(f'  {k}: {v}/{N}')
ex = [(rows[1][c], shown(ws.cell(row=2,column=c+1).value)) for c in range(len(hdr)) if shown(ws.cell(row=2,column=c+1).value)!=rows[1][c]]
print('  e.g.', ex[:6])
# (b) text-preserving XLSX: every cell an inline string unless it is a canonical number <=15 digits
def is_safe_number(s):
    if not s or s[0]=='0' and len(s)>1 or not s.isdigit(): return False
    return len(s) <= 15
def col(n):
    s=''
    while True:
        s = chr(65+n%26)+s; n = n//26-1
        if n<0: return s
t=time.time()
sheet = io.StringIO()
sheet.write('<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>')
for ri,row in enumerate(rows,1):
    sheet.write(f'<row r="{ri}">')
    for ci,v in enumerate(row):
        ref=f'{col(ci)}{ri}'
        if is_safe_number(v): sheet.write(f'<c r="{ref}"><v>{v}</v></c>')
        else: sheet.write(f'<c r="{ref}" t="inlineStr"><is><t xml:space="preserve">{escape(v)}</t></is></c>')
    sheet.write('</row>')
sheet.write('</sheetData></worksheet>')
files = {
 '[Content_Types].xml':'<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>',
 '_rels/.rels':'<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>',
 'xl/workbook.xml':'<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>',
 'xl/_rels/workbook.xml.rels':'<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
 'xl/worksheets/sheet1.xml':sheet.getvalue()}
with zipfile.ZipFile('safe.xlsx','w',zipfile.ZIP_DEFLATED) as z:
    for k,v in files.items(): z.writestr(k,v)
t_w=time.time()-t
ws2 = openpyxl.load_workbook('safe.xlsx').active
bad = sum(1 for r_i,row in enumerate(ws2.iter_rows(values_only=True)) for c_i,v in enumerate(row) if shown(v)!=rows[r_i][c_i])
lo_convert('safe.xlsx','csv:Text - txt - csv (StarCalc):44,34,76,1,,0,false,true,false,false','lo2')
back = list(csv.reader(open('lo2/safe.csv',encoding='utf-8')))
bad_lo = sum(1 for r_i,row in enumerate(rows) for c_i,v in enumerate(row) if back[r_i][c_i]!=v)
print(f'text-preserving xlsx ({os.path.getsize("safe.xlsx")} bytes, written in {t_w*1000:.0f} ms): openpyxl mismatches={bad}, LibreOffice re-export mismatches={bad_lo}')
