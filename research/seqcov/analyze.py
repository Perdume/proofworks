# analyze.py FILE: pair splits, triple multiplicity patterns, row distances of arrays (one per line, rows joined by ;)
import sys, itertools, collections
for line in open(sys.argv[1]):
    rows=[list(map(int,r.split())) for r in line.strip().split(";")]
    N=len(rows); v=len(rows[0]); pos=[{e:i for i,e in enumerate(r)} for r in rows]
    split=collections.Counter()
    for a,b in itertools.combinations(range(v),2):
        k=sum(p[a]<p[b] for p in pos); split[min(k,N-k)]+=1
    pat=collections.Counter()
    for T in itertools.combinations(range(v),3):
        m=collections.Counter(tuple(sorted(T,key=lambda e:p[e])) for p in pos)
        pat[tuple(sorted(m.values(),reverse=True))]+=1
    d=[sum((pos[r][a]<pos[r][b])!=(pos[s][a]<pos[s][b]) for a,b in itertools.combinations(range(v),2)) for r,s in itertools.combinations(range(N),2)]
    firsts=collections.Counter(r[0] for r in rows); lasts=collections.Counter(r[-1] for r in rows)
    print("split",dict(sorted(split.items())),"pat",{''.join(map(str,k)):c for k,c in pat.items()},"d[min,max]",min(d),max(d),"maxfirst",max(firsts.values()),"maxlast",max(lasts.values()))
