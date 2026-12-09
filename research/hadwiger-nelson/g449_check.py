"""Check every cube proof of G449 with the Rust checker `unitdist` (independent of pysat).

usage: python3 g449_check.py G449.k21 WORKDIR [--jobs 4] [--bin PATH]

1. `unitdist star ... --cubes WORKDIR/cubes.txt` checks the rotation automorphism, the ring and
   that the cubes cover every coloring up to symmetry, and prints each cube's unit literals.
2. For each cube: `unitdist cnf` writes base formula + units, and
   `zcat WORKDIR/proofs/<word>.drup.gz | unitdist drup cube.cnf -` must print `s VERIFIED UNSAT`.
Results: WORKDIR/check.tsv (word, verdict, lemmas, seconds, proof sha256 of the decompressed text),
and WORKDIR/cores/<word>.core: 1-based indices of the CNF clauses the refutation uses.
"""
import argparse, hashlib, os, subprocess, sys, itertools, time
from concurrent.futures import ThreadPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from g449_cubes import canon

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('graph'); ap.add_argument('workdir')
    ap.add_argument('--jobs', type=int, default=4)
    ap.add_argument('--bin', default=os.path.join(ROOT, 'target', 'release', 'unitdist'))
    ap.add_argument('--only', default='')
    ap.add_argument('--ready-only', action='store_true', help='only cubes already solved (solve.tsv)')
    a = ap.parse_args()
    words = sorted({canon(w) for w in itertools.product((2, 3, 4), repeat=7)})
    cubes = os.path.join(a.workdir, 'cubes.txt')
    with open(cubes, 'w') as f:
        for w in words:
            f.write(''.join(map(str, w)) + '\n')
    out = subprocess.run([a.bin, 'star', a.graph, '--colors', '4', '--step', '6', '--ring-start', '9', '--cubes', cubes],
                         capture_output=True, text=True)
    print(out.stdout, end='')
    if out.returncode != 0 or 'cover: OK' not in out.stdout:
        sys.exit('cover check failed')
    units = {}
    for ln in out.stdout.splitlines():
        if ln.startswith('cube '):
            f = ln.split()
            units[f[1]] = f[2:]
    todo = sorted(units)
    if a.ready_only:
        solved = {ln.split('\t')[0] for ln in open(os.path.join(a.workdir, 'solve.tsv')) if '\tUNSAT\t' in ln}
        todo = [w for w in todo if w in solved]
    if a.only:
        todo = [w for w in todo if w in a.only.split(',')]
    done = set()
    tsv = os.path.join(a.workdir, 'check.tsv')
    if os.path.exists(tsv):
        done = {ln.split('\t')[0] for ln in open(tsv) if '\tVERIFIED' in ln}
    todo = [w for w in todo if w not in done]
    os.makedirs(os.path.join(a.workdir, 'cnf'), exist_ok=True)

    def one(w):
        cnf = os.path.join(a.workdir, 'cnf', w + '.cnf')
        with open(cnf, 'w') as f:
            subprocess.run([a.bin, 'cnf', a.graph, '--colors', '4', '--units', ' '.join(units[w])], stdout=f, check=True)
        proof = os.path.join(a.workdir, 'proofs', w + '.drup.gz')
        if not os.path.exists(proof):
            return w, 'MISSING', '', 0, ''
        t = time.time()
        z = subprocess.Popen(['zcat', proof], stdout=subprocess.PIPE)
        h = hashlib.sha256()
        os.makedirs(os.path.join(a.workdir, 'cores'), exist_ok=True)
        core = os.path.join(a.workdir, 'cores', w + '.core')
        chk = subprocess.Popen([a.bin, 'drup', cnf, '-', '--core', core], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=False)
        while True:
            b = z.stdout.read(1 << 20)
            if not b:
                break
            h.update(b)
            try:
                chk.stdin.write(b)
            except BrokenPipeError:
                break
        try:
            chk.stdin.close()
        except BrokenPipeError:
            pass
        res = chk.stdout.read().decode()
        chk.wait(); z.wait()
        os.remove(cnf)
        verdict = 'VERIFIED' if 's VERIFIED UNSAT' in res else 'FAILED'
        stats = ' '.join(l[2:] for l in res.splitlines() if l.startswith('c lemmas'))
        return w, verdict, stats, round(time.time() - t, 1), h.hexdigest()

    with ThreadPoolExecutor(a.jobs) as ex, open(tsv, 'a') as f:
        for row in ex.map(one, todo):
            f.write('\t'.join(map(str, row)) + '\n'); f.flush()
            print(*row, flush=True)
    rows = [ln.rstrip('\n').split('\t') for ln in open(tsv)]
    ok = {r[0] for r in rows if r[1] == 'VERIFIED'}
    print('verified %d of %d cubes' % (len(ok & set(units)), len(units)))
    sys.exit(0 if ok >= set(units) else 1)

if __name__ == '__main__':
    main()
