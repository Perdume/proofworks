#!/usr/bin/env python3
"""Oracle for copycheck: what it reads from a file against other readers, and whether a class
gives the same pairs whatever format each essay is in.

usage: oracle.py COPYCHECK CLASS_DIR N   (needs soffice and python-hwpx, see requirements.txt;
                                          COPYCHECK_ORACLE_SEED picks other classes)

1. Every class fixture: the non-empty lines `copycheck --text` reads, against LibreOffice's own
   text export (.docx, .odt), python-hwpx's TextExtractor (.hwpx) and the source text (.hwp,
   CP949, LibreOffice's .html), whitespace squeezed; a PDF against the text it was made from, letters only (a PDF
   holds lines, which copycheck joins into paragraphs).
2. N random essays (the class's own words, shuffled into new sentences) with copies planted
   between pairs (as written, spaces removed, other punctuation) and an assignment sheet every
   essay quotes, written as text and converted by LibreOffice to .docx, .odt, PDF and .html and
   by python-hwpx to .hwpx: the pairs (who, shared characters, chain) are the same in every
   format and in a mix of formats, the sheet left out; every planted copy is found.
Exit 0 when everything agrees; the first differences are printed otherwise.
"""
import json, os, random, re, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from make_fixtures import write_hwpx  # noqa: E402

NAMES = ['handout'] + [f's{i:02d}' for i in range(1, 9)]


def squeeze(s):
    return re.sub(r'\s+', ' ', s.replace('\ufeff', '')).strip()


def lines_of(text):
    return [squeeze(l) for l in text.split('\n') if squeeze(l)]


def letters(text):
    return ''.join(c for c in text if c.isalnum()).lower()


def ours(cc, path):
    p = subprocess.run([cc, '--text', path], capture_output=True, text=True)
    if p.returncode != 0:
        raise SystemExit(f'oracle: copycheck --text {path}: exit {p.returncode}: {p.stderr}')
    return p.stdout


def lo_text(paths, outdir):
    """LibreOffice's text export of each file (one soffice run for all)."""
    subprocess.run(['soffice', '--headless', '--convert-to', 'txt:Text (encoded):UTF8', '--outdir', outdir] + paths,
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=600)
    return {p: open(os.path.join(outdir, os.path.splitext(os.path.basename(p))[0] + '.txt'), encoding='utf-8-sig').read()
            for p in paths}


def hwpx_text(path):
    from hwpx.tools.text_extractor import TextExtractor
    with TextExtractor(path) as t:
        return t.extract_text()


def readers(cc, d, tmp):
    checked = 0
    bad = []
    lo_dir = os.path.join(tmp, 'lo')
    os.makedirs(lo_dir)
    lo = lo_text([os.path.join(d, f'{n}.{e}') for n in NAMES for e in ('docx', 'odt')], lo_dir)
    for n in NAMES:
        src = open(os.path.join(d, n + '.txt'), encoding='utf-8').read()
        for ext, want in [('docx', lines_of(lo[os.path.join(d, n + '.docx')])), ('odt', lines_of(lo[os.path.join(d, n + '.odt')])),
                          ('hwpx', lines_of(hwpx_text(os.path.join(d, n + '.hwpx')))), ('hwp', lines_of(src)),
                          ('cp949.txt', lines_of(src)), ('html', lines_of(src))]:
            got = lines_of(ours(cc, os.path.join(d, f'{n}.{ext}')))
            checked += 1
            if got != want:
                bad.append(f'{n}.{ext}: {got[:3]} … vs {want[:3]} …')
        got = letters(ours(cc, os.path.join(d, n + '.pdf')))
        checked += 1
        if got != letters(src):
            bad.append(f'{n}.pdf: the letters differ from {n}.txt')
    return checked, bad


def sentence(rng, words, punct='.'):
    return ' '.join(rng.choice(words) for _ in range(rng.randint(5, 11))) + punct


def make_class(rng, words, n):
    sheet = [sentence(rng, words) for _ in range(3)]
    essays = [[sentence(rng, words, rng.choice('.?!')) for _ in range(rng.randint(10, 16))] for _ in range(n)]
    order = list(range(n))
    rng.shuffle(order)
    plants = []
    for a, b in zip(order[0::2], order[1::2]):
        if rng.random() < 0.4:
            continue
        k = rng.randrange(len(essays[a]) - 2)
        piece = ' '.join(essays[a][k:k + 2])
        kind = rng.randrange(3)
        if kind == 1:
            piece = piece.replace(' ', '')
        elif kind == 2:
            piece = piece.replace('.', ',').replace('?', '…').replace('!', ';')
        essays[b].insert(rng.randrange(len(essays[b]) + 1), piece)
        plants.append((min(a, b), max(a, b)))
    texts = []
    for e in essays:
        lines = [sheet[0]]  # everyone opens with the prompt
        for i in range(0, len(e), 4):
            lines.append(' '.join(e[i:i + 4]))
        if rng.random() < 0.5:
            lines.insert(rng.randrange(1, len(lines) + 1), rng.choice(words) + ' ' + rng.choice(sheet))
        texts.append('\n'.join(lines) + '\n')
    return '\n'.join(sheet) + '\n', texts, plants


def pairs(cc, files, sheet):
    p = subprocess.run([cc, '--json', '--exclude', sheet] + files, capture_output=True, text=True)
    if p.returncode not in (0, 1):
        raise SystemExit(f'oracle: copycheck: exit {p.returncode}: {p.stderr}')
    d = json.loads(p.stdout)
    who = lambda i: re.search(r'e\d\d', d['docs'][i]['name']).group(0)
    if d['skipped'] or d['handouts_skipped']:
        raise SystemExit(f"oracle: not read: {d['skipped']} {d['handouts_skipped']}")
    return [(who(q['a']), who(q['b']), q['shared_chars'], None if q['via'] is None else who(q['via'])) for q in d['pairs']]


def classes(cc, d, n, tmp):
    rng = random.Random(int(os.environ.get('COPYCHECK_ORACLE_SEED', '8004')))
    words = sorted({w.strip('.,?!…;:"“”‘’()') for name in NAMES for w in open(os.path.join(d, name + '.txt'), encoding='utf-8').read().split()} - {''})
    sheet, texts, plants = make_class(rng, words, n)
    cd = os.path.join(tmp, 'class')
    os.makedirs(cd)
    names = [f'e{i:02d}' for i in range(n)] + ['sheet']
    for name, t in zip(names, texts + [sheet]):
        open(os.path.join(cd, name + '.txt'), 'w', encoding='utf-8').write(t)
        write_hwpx([l for l in t.split('\n') if l.strip()], os.path.join(cd, name + '.hwpx'))
    srcs = [os.path.join(cd, name + '.txt') for name in names]
    conv = os.path.join(tmp, 'conv')
    for fmt in ('docx', 'odt', 'pdf', 'html'):
        subprocess.run(['soffice', '--headless', '--infilter=Text (encoded):UTF8,LF,,,', '--convert-to', fmt, '--outdir', conv] + srcs,
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=900)
    for f in os.listdir(conv):
        shutil.move(os.path.join(conv, f), os.path.join(cd, f))
    want = pairs(cc, [os.path.join(cd, f'{x}.txt') for x in names[:-1]], os.path.join(cd, 'sheet.txt'))
    found = {(int(a[1:]), int(b[1:])) for a, b, _, _ in want}
    bad = [f'planted copy e{a:02d}-e{b:02d} not found' for a, b in plants if (a, b) not in found]
    sets = 0
    for ext in ('docx', 'odt', 'pdf', 'html', 'hwpx', 'mixed'):
        files = [os.path.join(cd, f"{x}.{rng.choice(['txt', 'docx', 'odt', 'pdf', 'html', 'hwpx']) if ext == 'mixed' else ext}") for x in names[:-1]]
        sx = rng.choice(['docx', 'odt', 'pdf', 'html', 'hwpx', 'txt'])
        got = pairs(cc, files, os.path.join(cd, f'sheet.{sx}'))
        sets += 1
        if got != want:
            bad.append(f'{ext} (sheet .{sx}): {got} vs text {want}')
    return len(want), len(plants), sets, bad


def main():
    cc, d, n = os.path.abspath(sys.argv[1]), sys.argv[2], int(sys.argv[3])
    with tempfile.TemporaryDirectory() as tmp:
        checked, bad = readers(cc, d, tmp)
        found, planted, sets, bad2 = classes(cc, d, n, tmp)
    bad += bad2
    for b in bad[:10]:
        print('oracle:', b)
    if bad:
        sys.exit(f'oracle: {len(bad)} differences')
    print(f'oracle: {checked} class files read as LibreOffice, python-hwpx and the source texts read them; '
          f'{n} random essays ({planted} planted copies, all found; {found} pairs) the same in .docx, .odt, PDF, .html, .hwpx '
          f'and mixed ({sets} sets), the sheet in another format each time')


main()
