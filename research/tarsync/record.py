#!/usr/bin/env python3
"""Differential soundness run: generate archives, run all oracles and tarsync,
report soundness violations, and (with --write) record the oracle verdicts
that the crate's quick gate replays without the oracles.

usage: record.py [--x] [--r N] [--r-start S] [--write FILE] [--policy strict]

Soundness violation = tarsync accepts an archive but some oracle errors on it,
or some oracle lists different members than tarsync."""
import argparse, collections, json, os, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(HERE, 'oracles'))
import run as R  # noqa: E402

LETTER = {'gnu': 'g', 'python': 'p', 'go': 'o', 'rust': 'r', 'node7': '7', 'node8': '8', 'gnui': 'i'}

def digest_text(members):
    # mtime (t) is not part of the agreement claim: tar-rs ignores pax mtime
    return ''.join(f"{k}\x1f{n.encode('latin-1').hex()}\x1f{l.encode('latin-1').hex()}\x1f{s}\x1f{m}\x1f{h}"
                   f"\x1f{u}\x1f{g}\x1f{d}\x1e"
                   for k, n, l, s, m, h, u, g, t, d in members)

def digest(members):
    import hashlib
    return hashlib.sha256(digest_text(members).encode()).hexdigest()[:12]

def cargo_example(name, *args, stdin=None):
    exe = os.path.join(ROOT, 'target', 'release', 'examples', name)
    return subprocess.run([exe, *args], input=stdin, capture_output=True, text=True, check=True).stdout

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--x', action='store_true', help='all bounded-exhaustive archives')
    ap.add_argument('--r', type=int, default=0, help='number of random archives')
    ap.add_argument('--r-start', type=int, default=0)
    ap.add_argument('--write', help='write the verdict record here')
    ap.add_argument('--policy', default='ambiguity')
    ap.add_argument('--dir', default='/tmp/tarsync-gen')
    ap.add_argument('--show', type=int, default=3, help='examples per violation class')
    a = ap.parse_args()
    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'tarsync', '--examples'], cwd=ROOT, check=True)
    items = []
    if a.x:
        out = cargo_example('gen', 'x', '0', '100000000', a.dir)
        items += [l.split(' ', 2) for l in out.splitlines()]
    if a.r:
        out = cargo_example('gen', 'r', str(a.r_start), str(a.r), a.dir)
        items += [l.split(' ', 2) for l in out.splitlines()]
    paths = [p for _, _, p in items]
    t = time.time()
    res = R.run(paths)
    t_or = time.time() - t
    ts = cargo_example('listing', a.policy, stdin='\n'.join(paths) + '\n').splitlines()
    stats = collections.Counter()
    viol = collections.defaultdict(list)
    over = collections.Counter()
    rules = collections.Counter()
    lines = []
    for (s, i, p), r, tl in zip(items, res, ts):
        verdict, val, aid, *rest = tl.split()
        ts_mtimes = [int(x) for x in rest[0].split(',')] if rest and rest[0] != '-' else []
        groups = collections.defaultdict(list)
        errs = []
        for o, x in r.items():
            if 'err' in x:
                errs.append(LETTER[o])
            else:
                groups[digest(x['m'])].append(LETTER[o])
        g = ' '.join(f"{d}={''.join(v)}" for d, v in sorted(groups.items()))
        aid = aid[:12]
        if errs:
            g += ' E=' + ''.join(errs)
        lines.append(f'{s}\t{i}\t{aid}\t{g}')
        agree = len(groups) == 1 and not errs
        if verdict == 'ACCEPT':
            stats['accept'] += 1
            if errs:
                viol[('oracle-error', ''.join(errs))].append(p)
            for d, v in groups.items():
                if d != val:
                    viol[('listing-differs', ''.join(v))].append(p)
        else:
            stats['reject'] += 1
            rules[val] += 1
            if agree:
                over[val] += 1
        stats['desync' if len(groups) > 1 else 'consensus'] += 1
    n = len(items)
    print(f'archives {n}  oracle time {t_or:.1f}s ({n / max(t_or, 1e-9):.0f}/s)  policy {a.policy}')
    print(f"accepted {stats['accept']} ({100 * stats['accept'] / n:.1f}%)  rejected {stats['reject']}  "
          f"oracle desync {stats['desync']} ({100 * stats['desync'] / n:.1f}%)")
    nv = sum(len(v) for v in viol.values())
    print(f'SOUNDNESS VIOLATIONS: {nv}')
    for k, v in sorted(viol.items(), key=lambda kv: -len(kv[1])):
        print(f'  {len(v):6d} {k[0]} [{k[1]}]  e.g. ' + ' '.join(v[:a.show]))
    print('rejections by rule (and how many of them all oracles agreed on):')
    for k, c in sorted(rules.items()):
        print(f'  {k} {c:6d}  consensus {over[k]:6d}')
    if a.write:
        with open(a.write, 'w') as f:
            f.write('# tarsync oracle record v1: per archive <archive-id> <listing-digest>=<oracles>... [E=<errored>]\n')
            f.write('# oracles: g=GNU tar 1.35 p=CPython 3.13 tarfile o=Go 1.24.7 archive/tar r=tar-rs 0.4.46 '
                    '7=node-tar 7.5.24 8=node-tar 8.1.5\n')
            f.write('# regenerate: research/tarsync/record.py --x --r N --write <this file>\n')
            cur = None
            for (s, i, _), line in zip(items, lines):
                if s != cur:
                    cur = s
                    n = sum(1 for x in items if x[0] == s)
                    f.write(f'@{s} {i} {n}\n')
                f.write(line.split('\t', 2)[2] + '\n')
        print('wrote', a.write)
    sys.exit(1 if nv else 0)

if __name__ == '__main__':
    main()
