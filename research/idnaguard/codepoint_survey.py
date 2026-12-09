#!/usr/bin/env python3
"""Per-code-point survey: `a<c>z.com` for every code point through five standards.

Usage: codepoint_survey.py IDNAGUARD_BIN

Counts, per pair of standards, the code points where both accept but the ASCII
forms differ; code points IDNA2003 turns into a dot; Python stdlib vs our
RFC 3490 implementation on single code points; and code points the `idna`
package lists as PVALID but cannot process because unicodedata is older.
"""
import subprocess, unicodedata, idna, idna.idnadata as idd, re, collections
import sys
BIN=sys.argv[1]
def run(p, inputs):
    r=subprocess.run([BIN,'batch',p],input=('\n'.join(inputs)+'\n').encode(),capture_output=True,check=True)
    return [(l.split('\t',1)[1].lower() if l.startswith('OK') else None) for l in r.stdout.decode().split('\n')[:len(inputs)]]
cps=[c for c in range(0x80,0x110000) if not 0xD800<=c<0xE000 and c not in (0x2028,0x2029,0x85)]
inp=['a'+chr(c)+'z.com' for c in cps]
res={p:run(p,inp) for p in ['browser','transitional','idna2008','idna2008-strict','idna2003']}
print("per-code-point labels a<c>z.com:", len(inp))
pairs=[('browser','idna2003'),('browser','transitional'),('browser','idna2008'),('idna2003','idna2008')]
for a,b in pairs:
    silent=[c for c,x,y in zip(cps,res[a],res[b]) if x and y and x!=y]
    print(f"  {a} vs {b}: both accept but different ASCII: {len(silent)} code points; e.g.", ' '.join('U+%04X'%c for c in silent[:8]))
acc={p:sum(1 for x in res[p] if x) for p in res}
print("  accepted:", acc)
# idna2003 dot makers
dots=[c for c,x in zip(cps,res['idna2003']) if x and x.count('.')>1 and c not in (0x3002,0xFF0E,0xFF61)]
print("  IDNA2003 splits the label (extra dot, separators excluded):", len(dots), ' '.join('U+%04X'%c for c in dots[:20]))
# python lower leak etc: python stdlib vs mine on single cp
def py(s):
    try: return s.encode('idna').decode().lower()
    except Exception: return None
diff=[(c,x,py(s)) for c,s,x in zip(cps,inp,res['idna2003']) if x != py(s)]
kinds=collections.Counter()
ex=collections.defaultdict(list)
for c,x,p in diff:
    ch=chr(c)
    k=[]
    if ch.lower()!=ch: k.append('lower')
    if unicodedata.combining(ch): k.append('ccc')
    kinds[','.join(k) or 'other']+=1
    if len(ex[','.join(k) or 'other'])<4: ex[','.join(k) or 'other'].append(('U+%04X'%c,x,p))
print("python stdlib vs RFC IDNA2003 on single code points:", len(diff), dict(kinds))
for k,v in ex.items(): print("   ",k,v)
# python idna lib: PVALID in its own 18.0 tables but unknown to unicodedata
pv=idd.codepoint_classes['PVALID']
def inr(c, ranges):
    import bisect
    from idna.intranges import intranges_contain
    return intranges_contain(c, ranges)
unknown=[c for c in cps if unicodedata.category(chr(c))=='Cn' and inr(c,pv)]
print("idna package: PVALID in its Unicode", idd.__version__, "tables but unknown to Python unicodedata", unicodedata.unidata_version, ":", len(unknown))
rej=0
for c in unknown:
    try: idna.encode('a'+chr(c)+'z')
    except Exception: rej+=1
print("   idna.encode('a<c>z') rejects", rej, "of them")
