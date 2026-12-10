#!/usr/bin/env python3
"""Oracle for doccompare: what it reads from a document against other readers, and whether
the same edit gives the same changes in every format.

usage: oracle.py DOCCOMPARE FIXTURES_DIR N     (needs soffice, pdfinfo, python-docx, python-hwpx;
                                               DOCCOMPARE_ORACLE_SEED picks other contracts)

1. Every fixture without tracked changes: the paragraphs, headings and table cells that
   `doccompare text` reads, in order, against LibreOffice's own text export (.docx, .odt)
   and python-hwpx's TextExtractor (.hwpx). Whitespace is squeezed; headers, footers and
   notes are left out (neither export has them in the body).
2. N random contracts (articles, amounts, dates, periods, ratios, a payment table) and an
   edited version of each (numbers changed, words changed, paragraphs inserted, deleted and
   moved, table cells changed), written by python-docx and python-hwpx and converted by
   LibreOffice to .odt and to text. Each file is read like its oracle (as in 1), and the
   changes (kind, class, old, new) between the two versions are the same whichever formats
   the two files are in: .docx, .odt, .hwpx, LibreOffice's text and LibreOffice's PDF (A4,
   and A5 pages with a header and page numbers, where paragraphs and tables break over
   pages), mixed. A PDF reads as the .docx it was made from (a one-page PDF on A5 keeps its
   header: nothing repeats to tell it from the text; compared with the .docx it was made
   from, the header is matched and left out).
Exit 0 when everything agrees; the first differences are printed otherwise.
"""
import json, os, random, re, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from make_fixtures import write_docx, write_docx_paged, write_hwpx  # noqa: E402

BODY = {'문단', '제목', '표'}


def squeeze(s):
    return re.sub(r'\s+', ' ', s.replace('﻿', '')).strip()


def ours(dc, path):
    out = subprocess.run([dc, 'text', path], check=True, capture_output=True, text=True).stdout
    lines = []
    for line in out.split('\n'):
        if not line:
            continue
        kind, _, text = line.split('\t', 2)
        if kind in BODY:
            for piece in text.split('⏎'):
                if squeeze(piece):
                    lines.append(squeeze(piece))
    return lines


def lo_text(paths, outdir):
    """LibreOffice's text export of each file (one soffice run for all)."""
    subprocess.run(['soffice', '--headless', '--convert-to', 'txt:Text (encoded):UTF8', '--outdir', outdir] + paths,
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=600)
    res = {}
    for p in paths:
        t = os.path.join(outdir, os.path.splitext(os.path.basename(p))[0] + '.txt')
        res[p] = [squeeze(l) for l in open(t, encoding='utf-8-sig').read().split('\n') if squeeze(l)]
    return res


def hwpx_text(path):
    from hwpx.tools.text_extractor import TextExtractor
    with TextExtractor(path) as t:
        return [squeeze(l) for l in t.extract_text().split('\n') if squeeze(l)]


def changes(dc, a, b):
    p = subprocess.run([dc, '--json', a, b], capture_output=True, text=True)
    if p.returncode not in (0, 1):
        raise SystemExit(f'oracle: doccompare {a} {b}: exit {p.returncode}: {p.stderr}')
    d = json.loads(p.stdout)
    return [(c['kind'], c['class'], squeeze(c['old']), squeeze(c['new'])) for c in d['changes']]


HEADER = '용역 계약서(수정안) — 대외비'  # write_docx_paged's header


def pages(pdf):
    out = subprocess.run(['pdfinfo', pdf], capture_output=True, text=True, check=True).stdout
    return int(next(l for l in out.splitlines() if l.startswith('Pages:')).split()[1])


def first_diff(x, y):
    for i, (p, q) in enumerate(zip(x, y)):
        if p != q:
            return f'line {i + 1}: {p!r} vs {q!r}'
    return f'lengths {len(x)} vs {len(y)}'


# ---- random contracts
WORDS = ('갑 을 용역 결과물 납품 검수 대금 계약 기간 지급 요청 통지 서면 상대방 의무 책임 손해 배상 비밀 정보 '
         '자료 일정 변경 협의 승인 보고 하자 보수 해지 위약금 지체 관할 법원 제출 확인 수행 범위 인력 장비').split()
TITLES = ['목적', '용역 범위', '계약 기간', '계약 금액', '대금 지급', '검수', '지체상금', '비밀 유지', '하자 보수',
          '계약 해지', '손해 배상', '권리 양도', '분쟁 해결', '기타']


def amount(r):
    return f'{r.randrange(1, 900) * 10000 * r.choice([1, 10, 100]):,}원'


def term(r):
    k = r.randrange(5)
    if k == 0:
        return amount(r)
    if k == 1:
        return f'2026년 {r.randrange(1, 13)}월 {r.randrange(1, 29)}일'
    if k == 2:
        return f'{r.choice([7, 10, 14, 30, 60, 90])}일'
    if k == 3:
        return f'{r.choice([5, 10, 15, 20, 30, 50, 70])}%'
    return f'{r.randrange(1, 12)}개월'


def sentence(r):
    words = [r.choice(WORDS) for _ in range(r.randrange(4, 12))]
    for _ in range(r.randrange(0, 3)):
        words.insert(r.randrange(len(words) + 1), term(r))
    return ' '.join(words) + r.choice(['한다.', '할 수 있다.', '하여야 한다.', '하지 아니한다.'])


def contract(r):
    blocks = [('h1', r.choice(['용역 계약서', '물품 공급 계약서', '업무 협약서']))]
    for i, t in enumerate(r.sample(TITLES, r.randrange(4, 9)), 1):
        blocks.append(('h2', f'제{i}조({t})'))
        for _ in range(r.randrange(1, 4)):
            blocks.append(('p', sentence(r)))
        if t == '대금 지급' or r.random() < 0.15:
            rows = [['회차', '지급 시기', '비율', '금액']]
            for k in range(r.randrange(1, 4)):
                rows.append([f'{k + 1}차', f'{term(r)} 이내', f'{r.choice([10, 20, 30, 40, 50])}%', amount(r)])
            blocks.append(('table', rows))
    blocks.append(('p', f'2026년 {r.randrange(1, 13)}월 {r.randrange(1, 29)}일'))
    return blocks


def edit(r, blocks):
    out = [(b[0], [list(x) for x in b[1]]) if b[0] == 'table' else b for b in blocks]
    for _ in range(r.randrange(1, 6)):
        k = r.randrange(6)
        paras = [i for i, b in enumerate(out) if b[0] == 'p']
        tables = [i for i, b in enumerate(out) if b[0] == 'table']
        if k == 0 and paras:  # a number or term changes
            i = r.choice(paras)
            m = list(re.finditer(r'[0-9][0-9,]*', out[i][1]))
            if m:
                x = r.choice(m)
                s = out[i][1]
                out[i] = ('p', s[:x.start()] + str(r.randrange(1, 99)) + s[x.end():])
        elif k == 1 and paras:  # a word changes
            i = r.choice(paras)
            w = out[i][1].split(' ')
            w[r.randrange(len(w))] = r.choice(WORDS)
            out[i] = ('p', ' '.join(w))
        elif k == 2:
            out.insert(r.randrange(1, len(out) + 1), ('p', sentence(r)))
        elif k == 3 and len(paras) > 2:
            del out[r.choice(paras)]
        elif k == 4 and len(paras) > 3:  # a paragraph moves
            i = r.choice(paras)
            b = out.pop(i)
            out.insert(r.randrange(1, len(out) + 1), b)
        elif k == 5 and tables:
            t = out[r.choice(tables)][1]
            row = r.randrange(1, len(t))
            t[row][r.choice([2, 3])] = amount(r) if r.random() < 0.5 else f'{r.choice([10, 25, 35, 45])}%'
    if out == blocks:  # the edits undid themselves (a word for the same word, a move in place)
        out.insert(r.randrange(1, len(out) + 1), ('p', sentence(r)))
    return out


def main():
    dc, fixtures, n = sys.argv[1], sys.argv[2], int(sys.argv[3])
    dc = os.path.abspath(dc)
    tmp = tempfile.mkdtemp(prefix='doccompare-oracle-')
    fails = []

    # 1. fixtures
    lo_in = sorted(os.path.join(fixtures, f) for f in os.listdir(fixtures)
                   if f.endswith(('.docx', '.odt')) and 'tracked' not in f)
    lo = lo_text(lo_in, os.path.join(tmp, 'fx'))
    hw = {os.path.join(fixtures, f): hwpx_text(os.path.join(fixtures, f))
          for f in sorted(os.listdir(fixtures)) if f.endswith('.hwpx') and 'tracked' not in f}
    fx_lines = 0
    for path, want in list(lo.items()) + list(hw.items()):
        got = ours(dc, path)
        fx_lines += len(got)
        if got != want:
            fails.append(f'{os.path.basename(path)}: read differently from its oracle, {first_diff(got, want)}')

    # 2. random contracts
    r = random.Random(int(os.environ.get('DOCCOMPARE_ORACLE_SEED', '20261209')))
    docx, hwpx, paged = [], [], []
    for i in range(n):
        v1 = contract(r)
        v2 = edit(r, v1)
        for v, blocks in ((1, v1), (2, v2)):
            d = os.path.join(tmp, f'r{i:03}-v{v}.docx')
            h = os.path.join(tmp, f'r{i:03}-v{v}.hwpx')
            write_docx(blocks, d)
            write_hwpx(blocks, h)
            docx.append(d)
            hwpx.append(h)
            # the same on A5 pages with a header and page numbers (read as pdfp)
            write_docx_paged(blocks, os.path.join(tmp, f'r{i:03}-v{v}p.docx'))
            paged.append(os.path.join(tmp, f'r{i:03}-v{v}p.docx'))
    subprocess.run(['soffice', '--headless', '--convert-to', 'odt', '--outdir', tmp] + docx,
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=900)
    subprocess.run(['soffice', '--headless', '--convert-to', 'pdf', '--outdir', tmp] + docx + paged,
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=900)
    lo_txt = lo_text(docx, os.path.join(tmp, 'txt'))
    lines = 0
    for d in docx:
        got = ours(dc, d)
        lines += len(got)
        if got != lo_txt[d]:
            fails.append(f'{os.path.basename(d)}: read differently from LibreOffice, {first_diff(got, lo_txt[d])}')
    # a PDF reads as the .docx it was made from (headers and page numbers left out)
    for d in docx:
        want = ours(dc, d)
        for pdf in (d[:-5] + '.pdf', d[:-5] + 'p.pdf'):
            got = ours(dc, pdf)
            if pdf.endswith('p.pdf') and pages(pdf) == 1 and got[:1] == [HEADER]:
                got = got[1:]
            lines += len(got)
            if got != want:
                fails.append(f'{os.path.basename(pdf)}: read differently from its .docx, {first_diff(got, want)}')
    for h in hwpx:
        got = ours(dc, h)
        if got != hwpx_text(h):
            fails.append(f'{os.path.basename(h)}: read differently from python-hwpx, {first_diff(got, hwpx_text(h))}')
    # LibreOffice's text, saved as a .txt file of its own
    for d in docx:
        with open(d[:-5] + '.txt', 'w', encoding='utf-8') as f:
            f.write('\n'.join(lo_txt[d]) + '\n')
    combos = [('docx', 'docx'), ('odt', 'odt'), ('hwpx', 'hwpx'), ('txt', 'txt'), ('docx', 'hwpx'), ('hwpx', 'odt'),
              ('odt', 'docx'), ('txt', 'hwpx'), ('pdf', 'pdf'), ('docx', 'pdf'), ('docxp', 'pdfp'), ('pdfp', 'docxp')]
    # a paged PDF against a file with no header: only when both PDFs have pages to repeat it on
    multi_combos = [('pdfp', 'hwpx'), ('pdf', 'pdfp')]

    def at(base, v, x):
        return {'pdfp': f'{base}-v{v}p.pdf', 'docxp': f'{base}-v{v}p.docx'}.get(x, f'{base}-v{v}.{x}')

    total = pairs = 0
    for i in range(n):
        base = os.path.join(tmp, f'r{i:03}')
        ref = changes(dc, f'{base}-v1.docx', f'{base}-v2.docx')
        total += len(ref)
        if not ref:
            fails.append(f'r{i:03}: the edits were not found')
        multi = pages(at(base, 1, 'pdfp')) > 1 and pages(at(base, 2, 'pdfp')) > 1
        for x, y in combos + (multi_combos if multi else []):
            got = changes(dc, at(base, 1, x), at(base, 2, y))
            pairs += 1
            if got != ref:
                fails.append(f'r{i:03} {x} -> {y}: {len(got)} changes vs {len(ref)} (docx -> docx), {first_diff(got, ref)}')
        for x, y in [('docx', 'odt'), ('docx', 'hwpx'), ('docx', 'txt'), ('docx', 'pdf'), ('docxp', 'pdfp')] + (
                [('docx', 'pdfp')] if multi else []):
            same = changes(dc, at(base, 1, x), at(base, 1, y))
            pairs += 1
            if same:
                fails.append(f'r{i:03} {x} = {y}: {len(same)} changes, {same[:2]}')

    if fails:
        print('\n'.join(fails[:20]))
        print(f'oracle: {len(fails)} disagreements (files kept in {tmp})')
        sys.exit(1)
    subprocess.run(['rm', '-rf', tmp])
    print(f'oracle: {len(lo) + len(hw)} fixtures read like LibreOffice and python-hwpx ({fx_lines} lines); '
          f'{n} random contracts in 2 versions: {len(docx) * 4} files read like LibreOffice and python-hwpx, '
          f'PDFs like their .docx '
          f'({lines} lines), {pairs} format pairs give the same {total} changes')


if __name__ == '__main__':
    main()
