# Probe 6: an .xlsx that looks harmless (one visible sheet) but carries personal data in places people
# do not look: a hidden sheet, a "very hidden" sheet, a hidden column, a ;;; number format, a comment and
# document properties. Can a stdlib-only scan of the package find all of them, and how fast?
import openpyxl, zipfile, re, time, random
from openpyxl.comments import Comment
wb = openpyxl.Workbook(); ws = wb.active; ws.title = '행사안내'
ws.append(['행사', '일시', '장소']); ws.append(['체육대회', '2026-05-01', '운동장'])
ws['E1'] = '담당 010-2345-6789'; ws.column_dimensions['E'].hidden = True
ws['G1'] = '900101-1234568'; ws['G1'].number_format = ';;;'          # shows as blank
ws['A1'].comment = Comment('명단 원본: 김민준 010-9876-5432', '홍길동')
h = wb.create_sheet('명단'); h.sheet_state = 'hidden'
vh = wb.create_sheet('원본'); vh.sheet_state = 'veryHidden'
for i in range(400):
    h.append([f'학생{i}', f'010-{random.randrange(1000,9999)}-{random.randrange(1000,9999)}', random.choice('ABCDE')])
    vh.append([f'학생{i}', f'0{random.randrange(1,9)}0101-{random.choice("34")}{random.randrange(100000,999999)}'])
wb.properties.creator = '홍길동 (교무부)'; wb.save('notice.xlsx')
t = time.time(); z = zipfile.ZipFile('notice.xlsx'); found = []
wbx = z.read('xl/workbook.xml').decode()
for tag in re.findall(r'<sheet\b[^>]*/>', wbx):
    name = re.search(r'\bname="([^"]+)"', tag).group(1); state = re.search(r'\bstate="(\w+)"', tag)
    if state and state.group(1) != 'visible': found.append(f'sheet "{name}" is {state.group(1)}')
ss = re.findall(r'<t[^>]*>([^<]*)</t>', z.read('xl/sharedStrings.xml').decode()) if 'xl/sharedStrings.xml' in z.namelist() else []
s1 = z.read('xl/worksheets/sheet1.xml').decode()
if re.search(r'<col [^>]*hidden="1"', s1): found.append('sheet1 has hidden columns')
st = z.read('xl/styles.xml').decode()
if ';;;' in st: found.append('a number format ";;;" hides cell values')
for n in z.namelist():
    if 'comments' in n: found.append(f'comments part {n}')
core = z.read('docProps/core.xml').decode(); m = re.search(r'<dc:creator[^>]*>([^<]*)', core)
if m: found.append(f'author "{m.group(1)}"')
pii = re.compile(r'(?<!\d)(\d{6}-[1-8]\d{6}|01[016789]-\d{3,4}-\d{4})(?!\d)')
hits = sum(len(pii.findall(z.read(n).decode('utf-8','replace'))) for n in z.namelist() if n.endswith('.xml'))
dt = time.time() - t
print('\n'.join(found)); print(f'PII-looking values anywhere in the package: {hits}; scan {dt*1000:.0f} ms')
