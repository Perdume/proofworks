# P30's own 30 surveys (seed 30, research/nondev/probes10/p30_survey.py) through the surveystat CLI: kinds vs P30's truth.
#   python3 -I p30_kinds.py <p30_survey.py> <surveystat binary> <out dir>   (run from a scratch directory)
import sys, json, subprocess, runpy
p30, bin_, out = sys.argv[1], sys.argv[2], sys.argv[3]
sys.argv = [p30, out]
g = runpy.run_path(p30, run_name="p30")  # defines form() with R = Random(30)
ok = total = 0
for i in range(30):
    p, qs = g["form"](i)
    o = json.loads(subprocess.run([bin_, "--json", p], capture_output=True, text=True).stdout)
    want = [{"ts": "timestamp"}.get(t, t) for _, t, _ in qs]
    got = [q["kind"] for q in o["questions"]]
    total += len(want); ok += sum(a == b for a, b in zip(got, want))
    for a, b, (title, _, _) in zip(got, want, qs):
        if a != b: print("  differs:", p, title, "ours", a, "P30", b)
print(f"P30 forms: kinds {ok}/{total}")
