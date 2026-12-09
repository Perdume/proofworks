#!/usr/bin/env python3
"""Mutation run for crates/rostermodel: plant deliberate bugs in src/encode.rs one at a time
and require the random gate (tests/random.rs) to fail on each. The file is restored after
the run, also when it is interrupted."""
import os
import subprocess
import sys

os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
src = "crates/rostermodel/src/encode.rs"
orig = open(src).read()
muts=[
 ("max_run last window", "while t + k < days {", "while t + k + 1 < days {"),
 ("fair: no hi->any", "            self.emit(any, None);\n", ""),
 ("fair: no all->lo", "            self.emit(every, None);\n", ""),
 ("totalizer up drops sum 1", "if sum == 0 || sum > want {", "if sum <= 1 || sum > want {"),
 ("rest_after history", "let mut d = self.known(p).max(-len);", "let mut d = self.known(p).max(1 - len);"),
 ("forbid history", "let mut t = self.known(p).max(1 - len);", "let mut t = self.known(p).max(0);"),
 ("soft max units", "for j in x + 1..=n {", "for j in x + 2..=n {"),
 ("in_set sign", "c.lits.push(-self.x(p, d, comp.trailing_zeros() as usize));", "c.lits.push(self.x(p, d, comp.trailing_zeros() as usize));"),
 ("direction swap", "let (up, down) = if neg { (sound, complete) } else { (complete, sound) };", "let (up, down) = if neg { (complete, sound) } else { (sound, complete) };"),
 ("soft counter one-way", "let c = self.counter(set_side, comp_side, 1, kmax, true, true);", "let c = self.counter(set_side, comp_side, 1, kmax, true, false);"),
 ("cover ignores grade", "                        if m.applies(r, p) {\n                            let (x, y) = self.sides(p, d, *shifts);", "                        if r.people.as_ref().is_none_or(|l| l.contains(&p)) {\n                            let (x, y) = self.sides(p, d, *shifts);"),
 ("history off by one", "let s = h[(h.len() as i64 + d) as usize];", "let s = h[((h.len() as i64 + d) as usize).saturating_sub(1)];"),
 ("hard limit too small", "let lim_comp = (n + 1).saturating_sub(kmin);", "let lim_comp = n.saturating_sub(kmin);"),
]
caught = 0
try:
    for name, a, b in muts:
        if a not in orig:
            sys.exit(f"mutants: the pattern for '{name}' is no longer in {src}; update this script")
        open(src, "w").write(orig.replace(a, b, 1))
        r = subprocess.run(["cargo", "test", "-q", "--release", "-p", "rostermodel", "--test", "random"], capture_output=True, text=True)
        ok = r.returncode != 0
        caught += ok
        where = [l.split("panicked at ")[-1] for l in (r.stdout + r.stderr).splitlines() if "panicked at " in l][:1]
        print(("caught  " if ok else "MISSED  ") + name + (f"  ({where[0]})" if where else ""))
finally:
    open(src, "w").write(orig)
print(f"rostermodel mutants: {caught}/{len(muts)} caught")
sys.exit(0 if caught == len(muts) else 1)
