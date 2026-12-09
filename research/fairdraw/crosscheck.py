"""Records made by the fairdraw command line, re-run by the independent Python reference
(research/drawproof/drawproof_ref.py): every SPEC.md case plan with a fresh random secret,
announced, drawn from the keep file and verified by the reference; then the record with a
roster line changed must be refused by it.

    python3 -I research/fairdraw/crosscheck.py target/release/fairdraw
"""
import json
import os
import secrets
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..'))
REF = os.path.join(ROOT, 'research', 'drawproof', 'drawproof_ref.py')


def main():
    cli = sys.argv[1]
    cases = json.load(open(os.path.join(ROOT, 'crates', 'fairdraw', 'tests', 'data', 'spec-cases.json'), encoding='utf-8'))
    n = 0
    with tempfile.TemporaryDirectory() as tmp:
        for c in cases:
            plan = dict(c['plan'], secret=secrets.token_hex(16))
            p = os.path.join(tmp, 'plan.json')
            json.dump(plan, open(p, 'w', encoding='utf-8'), ensure_ascii=False)
            keep = os.path.join(tmp, 'keep.txt')
            subprocess.run([cli, 'announce', p, '--keep', keep], check=True, stdout=subprocess.DEVNULL)
            args = [cli, 'draw', keep] + (['--value', c['beacon_value']] if c['beacon_value'] else [])
            rec = subprocess.run(args, check=True, stdout=subprocess.PIPE).stdout
            rp = os.path.join(tmp, 'rec.txt')
            open(rp, 'wb').write(rec)
            subprocess.run([sys.executable, '-I', REF, 'verify', rp], check=True, stdout=subprocess.DEVNULL)
            lines = rec.decode('utf-8').split('\n')
            i = lines.index('== roster ==') + 1
            lines[i] = lines[i] + '2'
            open(rp, 'w', encoding='utf-8', newline='').write('\n'.join(lines))
            bad = subprocess.run([sys.executable, '-I', REF, 'verify', rp], stdout=subprocess.DEVNULL)
            if bad.returncode == 0:
                sys.exit('crosscheck: the reference accepted a changed roster line (%s)' % c['name'])
            n += 1
    print('crosscheck: %d fairdraw CLI records (every kind, fresh secrets) verified by the Python reference; '
          'each with a changed roster line refused by it' % n)


main()
