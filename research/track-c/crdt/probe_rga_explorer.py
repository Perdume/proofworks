"""Probe C3: exhaustive bounded convergence checker for an RGA sequence CRDT.
R replicas each make K concurrent local inserts (every choice of anchor), then every replica
integrates all R*K ops under EVERY per-origin-FIFO delivery order. Convergence = all orders agree.
Also runs a mutant (tiebreak ignores replica id) to time first counterexample.
Usage: python3 -I probe_rga_explorer.py R K"""
import itertools, sys, time
def integrate(doc, op, buggy):
    new, ref = op[0], op[1]
    i = 0 if ref is None else next(j for j, e in enumerate(doc) if e[0] == ref) + 1
    key = (lambda x: x[0]) if buggy else (lambda x: x)          # mutant compares Lamport counter only
    while i < len(doc) and key(doc[i][0]) > key(new): i += 1
    doc.insert(i, (new, op[2]))
def local_histories(r, k, init):                                   # all ways replica r can do k inserts
    def go(doc, n):
        if n == k: yield []; return
        for ref in [None] + [e[0] for e in doc]:
            op = ((n + 1, r), ref, f'{r}{n}'); d = list(doc); integrate(d, op, False)
            for rest in go(d, n + 1): yield [op] + rest
    return list(go(init, 0))
def interleavings(seqs):                                            # merges preserving each origin's order
    if all(not s for s in seqs): yield []; return
    for i, s in enumerate(seqs):
        if s:
            for rest in interleavings(seqs[:i] + [s[1:]] + seqs[i + 1:]): yield [s[0]] + rest
def check(R, K, buggy, stop_first):
    init = [((0, -1), 'a'), ((0, -2), 'b')]; runs = 0; t0 = time.time()
    orders = None
    for combo in itertools.product(*[local_histories(r, K, init) for r in range(R)]):
        ref = None
        for order in interleavings(list(combo)):
            doc = list(init)
            for op in order: integrate(doc, op, buggy)
            runs += 1; s = ''.join(c for _, c in doc)
            if ref is None: ref = s
            elif s != ref:
                if stop_first: return runs, time.time() - t0, (combo, ref, s)
                break
    return runs, time.time() - t0, None
R, K = int(sys.argv[1]), int(sys.argv[2])
n, dt, cex = check(R, K, False, True)
print(f'RGA R={R} K={K}: {n} executions, counterexample={cex is not None}, {dt:.2f}s, {n / dt:.0f} exec/s')
n, dt, cex = check(R, K, True, True)
print(f'mutant (tiebreak w/o replica id): counterexample after {n} executions, {dt * 1e3:.1f} ms -> {cex[1]!r} vs {cex[2]!r}' if cex else 'mutant: no cex')
