#!/usr/bin/env python3
"""Independent check of the JSON that JavaScript callers (the 문서 비교 app) read.

Random Korean documents (words, numbers, units, brackets, every kind of white space, emoji
outside the BMP so UTF-16 offsets differ from code points) are revised at random in Python,
compared with `wdiff --json --exact`, and the answer is replayed in Python on UTF-16 code units:
- hunks sorted and disjoint on both sides, `old`/`new` equal to the UTF-16 slices,
- byte offsets and UTF-16 offsets name the same text,
- old text with every hunk replaced by its new text is the new text exactly,
- parts lie inside their hunk (moves: inside the moved paragraphs), move halves link back,
- stats count what the hunks say.

usage: json_check.py WDIFF_BINARY [CASES] [SEED]
"""
import json, os, random, subprocess, sys, tempfile

PIECES = ['갑은', '을에게', '대금으로', '금', '9,400,000원', '(부가세', '별도)을', '2026.', '12.', '9.까지', '30일', '이내로',
          '제5조', '①', '10%의', '한다.', '계좌', '이체로', '현금으로', '👍', '𝄞', '漢字', 'ABC', '１２', '3.50', '1000000원', '“인용”']
SPACES = [' '] * 12 + ['  ', '　', '\t', ' ', '​']

def doc(r, n):
    paras = []
    for _ in range(n):
        words = [r.choice(PIECES) for _ in range(r.randint(1, 15))]
        paras.append(''.join(w + r.choice(SPACES) for w in words).rstrip())
    return paras

def revise(r, paras):
    p = paras[:]
    for _ in range(r.randint(0, 6)):
        if not p:
            p.append(' '.join(doc(r, 1)))
            continue
        k = r.randrange(len(p)); op = r.randrange(6)
        if op == 0: p[k] = p[k].replace(r.choice(PIECES), r.choice(PIECES), 1)
        elif op == 1: p.insert(k, ' '.join(r.choice(PIECES) for _ in range(r.randint(1, 8))))
        elif op == 2: del p[k]
        elif op == 3 and len(p) > 3: p.insert(r.randrange(len(p)), p.pop(k))
        elif op == 4: p[k] = p[k].replace(' ', r.choice(SPACES), 1)
        else: p[k] = p[k] + ' ' + r.choice(PIECES)
    return p

def u16(s):
    return s.encode('utf-16-le')

def sl(b, r):
    return b[2 * r[0]: 2 * r[1]].decode('utf-16-le')

def check(a, b, res):
    A, B = u16(a), u16(b)
    ab, bb = a.encode(), b.encode()
    out, cur, pb = [], 0, 0
    hunks = res['hunks']
    for k, h in enumerate(hunks):
        a16, b16 = h['a16'], h['b16']
        assert a16[0] >= cur and b16[0] >= pb, ('order', k)
        assert sl(A, a16) == h['old'] == ab[h['a'][0]:h['a'][1]].decode(), ('old', k)
        assert sl(B, b16) == h['new'] == bb[h['b'][0]:h['b'][1]].decode(), ('new', k)
        assert sl(A, (cur, a16[0])) == sl(B, (pb, b16[0])), ('unchanged text differs', k)
        out.append(sl(A, (cur, a16[0]))); out.append(h['new'])
        cur, pb = a16[1], b16[1]
        if h['kind'] == 'move':
            o = hunks[h['pair']]
            assert o['kind'] == 'move' and o['pair'] == k, ('pair', k)
        else:
            for p in h['parts']:
                assert a16[0] <= p['a16'][0] <= p['a16'][1] <= a16[1], ('part a', k)
                assert b16[0] <= p['b16'][0] <= p['b16'][1] <= b16[1], ('part b', k)
                assert sl(A, p['a16']) == ab[p['a'][0]:p['a'][1]].decode(), ('part bytes', k)
    out.append(sl(A, (cur, len(A) // 2)))
    assert ''.join(out) == b, 'apply'
    s = res['stats']
    kinds = [h['kind'] for h in hunks]
    assert s['insert'] == kinds.count('insert') and s['delete'] == kinds.count('delete') and s['replace'] == kinds.count('replace')
    assert s['move'] * 2 == kinds.count('move')

def main():
    exe = sys.argv[1]
    cases = int(sys.argv[2]) if len(sys.argv) > 2 else 1000
    r = random.Random(int(sys.argv[3]) if len(sys.argv) > 3 else 1)
    hunks = moves = 0
    with tempfile.TemporaryDirectory() as d:
        pa, pb = os.path.join(d, 'a.txt'), os.path.join(d, 'b.txt')
        for case in range(cases):
            pa_ = doc(r, r.randint(0, 12))
            a = '\n'.join(pa_)
            b = '\n'.join(revise(r, pa_))
            open(pa, 'w', encoding='utf-8', newline='').write(a)
            open(pb, 'w', encoding='utf-8', newline='').write(b)
            out = subprocess.run([exe, '--json', '--exact', pa, pb], capture_output=True)
            assert out.returncode in (0, 1), out.stderr
            res = json.loads(out.stdout)
            try:
                check(a, b, res)
            except AssertionError as e:
                print('case', case, e, repr(a), repr(b)); raise
            hunks += len(res['hunks']); moves += res['stats']['move']
    print(f'json: {cases} random revisions replayed in Python on UTF-16 offsets: old/new slices, byte and UTF-16 '
          f'offsets agree, apply == new, parts inside hunks, move pairs linked ({hunks} hunks, {moves} moves)')

if __name__ == '__main__':
    main()
