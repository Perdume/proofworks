#!/usr/bin/env python3
"""Real-reader leg of the bounded model check.

`cargo test --test bounded` checks, with the executable reader models of
crates/tarsync/tests/models, that every archive of the bounded space B that
tarsync accepts is read identically by the six readers. This script runs the
six real reader builds (oracles/) over the same accepted archives and
requires, for each archive and each reader,

  real reader listing == tarsync listing   (soundness on B, no models)
  real reader listing == model prediction  (the models are exact on B)

usage: bounded.py [--dir DIR] [--show N]
Exit status 1 on any difference."""
import argparse, collections, os, shutil, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(HERE, 'oracles'))
import run as R  # noqa: E402
from record import cargo_example, digest, LETTER  # noqa: E402

READERS = ['gnu', 'python', 'go', 'rust', 'node7', 'node8']  # order of `bounded models`

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--dir', default='/tmp/tarsync-bounded')
    ap.add_argument('--show', type=int, default=5, help='examples per difference class')
    a = ap.parse_args()
    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'tarsync', '--examples'], cwd=ROOT, check=True)
    shutil.rmtree(a.dir, ignore_errors=True)
    os.makedirs(a.dir)
    items = [l.split(' ', 2) for l in cargo_example('bounded', 'write', a.dir).splitlines()]
    paths = [p for _, _, p in items]
    stdin = '\n'.join(paths) + '\n'
    ts = cargo_example('listing', 'ambiguity', stdin=stdin).splitlines()
    md = cargo_example('bounded', 'models', stdin=stdin).splitlines()
    t = time.time()
    res = R.run(paths)
    secs = time.time() - t
    diff = collections.defaultdict(list)
    for (_, i, p), tl, ml, r in zip(items, ts, md, res):
        verdict, want = tl.split()[:2]
        assert verdict == 'ACCEPT', (p, tl)
        for name, model in zip(READERS, ml.split()[1:]):
            x = r[name]
            got = '-' if 'err' in x else digest(x['m'])
            why = x['err'][:60] if 'err' in x else 'other members'
            if got != want:
                diff[('reader != tarsync', LETTER[name], why)].append(i)
            if got != model:
                diff[('reader != model', LETTER[name], why)].append(i)
    n = len(items)
    print(f'bounded real readers: {n} accepted archives of B, {n * len(READERS)} reader runs '
          f'in {secs:.0f} s, {sum(len(v) for v in diff.values())} differences')
    for k, v in sorted(diff.items(), key=lambda kv: -len(kv[1])):
        print(f'  {len(v):6d}  {k[0]}  {k[1]}  {k[2]}  e.g. {" ".join(v[:a.show])}')
    if diff:
        print(f'archives kept in {a.dir} (b<index>.tar)')
        sys.exit(1)
    shutil.rmtree(a.dir, ignore_errors=True)

if __name__ == '__main__':
    main()
