# collect_solutions.py CNF CUBES SECONDS OUT: random cubes + blocking clauses, one solution per line (rows joined by ;)
import sys, json, time, random, itertools, collections
from pysat.formula import CNF
from pysat.solvers import Solver
cnf=CNF(from_file=sys.argv[1]); meta=json.load(open(sys.argv[1]+".map"))
cubes=[[int(t) for t in l.split()] for l in open(sys.argv[2])]
lim=float(sys.argv[3]); out=open(sys.argv[4],"w")
N,v=meta["N"],meta["v"]; X=meta["x"]
xs=sorted(X.values())
s=Solver(name='cadical195', bootstrap_with=cnf.clauses)
random.seed(1); t0=time.time(); n=0
while time.time()-t0<lim:
    c=random.choice(cubes)
    if not s.solve(assumptions=c): continue
    m=s.get_model(); val=lambda var: m[var-1]>0
    rows=[list(range(v))]
    for r in range(1,N):
        cnt=[0]*v
        for a in range(v):
            for b in range(a+1,v):
                if val(X[f"{r},{a},{b}"]): cnt[b]+=1
                else: cnt[a]+=1
        rows.append(sorted(range(v),key=lambda e:cnt[e]))
    out.write(";".join(" ".join(map(str,r)) for r in rows)+"\n"); out.flush(); n+=1
    s.add_clause([-m[var-1] for var in xs])
print("collected",n)
