#!/usr/bin/env python3
"""Re-runs probe p10 (research/nondev/probes3/p10_wdiff.py) through the wdiff command line tool.

The probe's own texts (same code, same seed) go to `wdiff --json`; the check is that exactly the
three edits come back, with their classes, and how long Python difflib and wdiff take.

usage: p10_check.py WDIFF_BINARY
"""
import difflib, json, os, random, re, subprocess, sys, tempfile, time

def probe_texts():
    random.seed(2)
    base = ['제{}조(대금) 갑은 을에게 용역 대금으로 금 {}원(부가세 별도)을 {}까지 지급한다. 지급은 계좌 이체로 하며 세금계산서 발행일로부터 30일 이내로 한다.'.format(i, f'{random.randrange(1,99)*100000:,}', f'2026. {random.randrange(1,12)}. {random.randrange(1,28)}.') for i in range(1, 301)]
    new = base[:]
    new[41] = new[41].replace('30일', '60일'); new[150] = re.sub(r'금 [\d,]+원', '금 9,900,000원', new[150]); new[222] = new[222].replace('계좌 이체로', '현금으로')
    return '\n'.join(base), '\n'.join(new), base, new

def main():
    exe = sys.argv[1]
    a, b, base, new = probe_texts()
    with tempfile.TemporaryDirectory() as d:
        pa, pb = os.path.join(d, 'old.txt'), os.path.join(d, 'new.txt')
        open(pa, 'w', encoding='utf-8').write(a)
        open(pb, 'w', encoding='utf-8').write(b)
        t = time.time()
        out = subprocess.run([exe, '--json', pa, pb], capture_output=True)
        t_cli = time.time() - t
    assert out.returncode == 1, out
    res = json.loads(out.stdout)
    got = [(h['class'], h['a_line'], h['old'], h['new']) for h in res['hunks']]
    want = [('period', 42, '30일', '60일'), ('amount', 151, base[150].split('금 ')[1].split('(')[0], '9,900,000원'), ('text', 223, '계좌 이체로', '현금으로')]
    assert got == want, got
    # Python difflib on whitespace tokens, as in the probe.
    wa = ' \n '.join(base).split(' '); wb = ' \n '.join(new).split(' ')
    t = time.time(); ops = [o for o in difflib.SequenceMatcher(None, wa, wb, autojunk=False).get_opcodes() if o[0] != 'equal']; t_py = time.time() - t
    print(f'p10: wdiff finds the 3 edits with their classes ({", ".join(f"{c} {o} -> {n}" for c, _, o, n in got)}); '
          f'command line incl. process start {t_cli*1000:.0f} ms, Python difflib word diff alone {t_py*1000:.0f} ms ({len(ops)} hunks)')

if __name__ == '__main__':
    main()
