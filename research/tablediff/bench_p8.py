#!/usr/bin/env python3
"""The probe behind tablediff's speed gate (research/nondev/probes2/p8_tablediff.py), with a
row count: a keyed diff of two N-row x 8-column staff lists in Python dicts (added, removed,
changed cells), best of 3 runs. crates/tablediff/tests/perf.rs builds the same shape.

  bench_p8.py [N ...]      default 50000 500000
"""
import random
import sys
import time


def tables(n, seed=5):
    random.seed(seed)

    def row(i):
        return [f'E{i:06d}', f'이름{i}', random.choice(['인사', '재무', '영업', '개발']),
                f'010-{random.randrange(1000, 9999)}-{random.randrange(1000, 9999)}',
                str(random.randrange(3000, 9000) * 10000), random.choice(['정규', '계약']),
                f'2020-0{random.randrange(1, 9)}-1{random.randrange(0, 9)}', '']
    old = [row(i) for i in range(n)]
    new = [r[:] for r in old if random.random() > .01]
    for r in random.sample(new, n // 25):
        r[random.randrange(1, 8)] += '*'
    new += [row(i) for i in range(n, n + n * 12 // 1000)]
    random.shuffle(new)
    return old, new


def diff(old, new):
    o = {r[0]: r for r in old}
    n = {r[0]: r for r in new}
    added = [k for k in n if k not in o]
    removed = [k for k in o if k not in n]
    changed = [(k, c) for k in n if k in o for c in range(8) if n[k][c] != o[k][c]]
    return added, removed, changed


def main():
    sizes = [int(x) for x in sys.argv[1:]] or [50000, 500000]
    base = None
    for n in sizes:
        old, new = tables(n)
        best = float('inf')
        for _ in range(3):
            t = time.perf_counter()
            added, removed, changed = diff(old, new)
            best = min(best, time.perf_counter() - t)
        ms = best * 1000
        note = f'; {n // sizes[0]}x the rows took {ms / base:.1f}x the time' if base else ''
        base = base or ms
        print(f'python dicts: {n:,} x 8: added {len(added)}, removed {len(removed)}, changed cells {len(changed)}: {ms:.1f} ms{note}')


if __name__ == '__main__':
    main()
