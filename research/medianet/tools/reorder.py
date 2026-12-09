#!/usr/bin/env python3
"""Reorder a straight-line min/max program to lower register pressure (OP-02).

build.rs emits the kernel ops in file order and LLVM keeps much of that order, so a program
whose values stay live for long needs more registers than the 16 of AVX2. resynth2.py's
splices left the 240-op sel7x7 with up to 51 live values (mean 33; inputs count from first
to last use) against 50 (mean 25.5) for the 250-op kernel, and that build lost 4.5% on
AVX2 f32. Greedy list scheduling (pick the ready op that frees the most values, with a
penalty w for loading a new input; 200 random tie-break seeds x 4 weights) brought it to 30
(mean 20.4) and the loss went away. The result is re-verified on the whole admissible set.

usage: reorder.py IN.mm [OUT.mm]    prints (max live, mean live) before and after
"""
import os, random, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mmlib import parse, Prog  # noqa: E402

def pressure(n, ops, outs):
    last={}
    for i,(k,a,b) in enumerate(ops):
        last[a]=i; last[b]=i
    for o in outs: last[o]=len(ops)
    cur=set(); best=0; tot=0
    for i,(k,a,b) in enumerate(ops):
        for x in (a,b):
            if x < n: cur.add(x)
        cur.add(n+i)
        best=max(best,len(cur)); tot+=len(cur)
        for x in (a,b):
            if last.get(x)==i: cur.discard(x)
    return best, tot/len(ops)

def load(path):
    p=parse(open(path).read())
    q=p.to_ssa()
    ops=[]; 
    for a,b,mn,mx in q.instrs:
        ops.append(("min" if mn is not None else "max",a,b))
    # ssa ids: inputs 0..n-1, op i defines n+i (to_ssa numbers sequentially)
    return p, q.n, ops, q.outputs

def schedule(n, ops, outs, rng=None, w=1.0):
    N=len(ops)
    deps=[[x for x in (a,b) if x>=n] for _,a,b in ops]
    users={}
    for i,(k,a,b) in enumerate(ops):
        for x in (a,b): users.setdefault(x,[]).append(i)
    remaining={x:len(set(users.get(x,[]))) for x in users}
    done=set(); order=[]; live=set()
    indeg=[len(set(d)) for d in deps]
    ready=[i for i in range(N) if indeg[i]==0]
    outset=set(outs)
    while ready:
        def score(i):
            k,a,b=ops[i]
            kill=sum(1 for x in set((a,b)) if remaining[x]==1 and x not in outset)
            new_in=sum(1 for x in set((a,b)) if x<n and x not in live)
            s = kill - new_in*w - 1
            return (s, rng.random() if rng else -i)
        i=max(ready,key=score)
        ready.remove(i); order.append(i)
        k,a,b=ops[i]
        for x in set((a,b)):
            remaining[x]-=1
            if x<n: live.add(x)
        for u in set(users.get(n+i,[])):
            indeg[u]-=1
            if indeg[u]==0: ready.append(u)
    newid={}
    out=[]
    for j,i in enumerate(order):
        newid[n+i]=n+j
    for i in order:
        k,a,b=ops[i]
        out.append((k,newid.get(a,a),newid.get(b,b)))
    return out,[newid.get(o,o) for o in outs]

if __name__=="__main__":
    p,n,ops,outs=load(sys.argv[1])
    print("before", pressure(n,ops,outs))
    best=None
    for seed in range(200):
        rng=random.Random(seed) if seed else None
        for w in (0.0,0.5,1.0,2.0):
            o2,outs2=schedule(n,ops,outs,rng,w)
            pr=pressure(n,o2,outs2)
            if best is None or pr<best[0]: best=(pr,o2,outs2,seed,w)
    print("after", best[0], "seed", best[3], "w", best[4])
    if len(sys.argv)>2:
        pr,o2,outs2,_,_=best
        instrs=[(a,b,n+j,None) if k=="min" else (a,b,None,n+j) for j,(k,a,b) in enumerate(o2)]
        q=Prog(n,instrs,outs2,p.name,p.pre,p.spec,p.comments)
        assert q.verify(), "reordered program fails"
        open(sys.argv[2],'w').write(q.to_text())
        print("wrote", sys.argv[2], q.live_ops())
