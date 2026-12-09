# Files with repeated blocks; edit occurrence i; drift the base (insert lines, drop a different copy);
# expected = edit applied to the same logical copy. Tools see stale line numbers + identical context.
import json, random, subprocess, os
R = random.Random(4)
def block(tag): return [f'    x = load({tag})', '    if x is None:', '        return 0', '    y = x + 1', '    return y', '']
cases = []
for n in range(600):
    k = R.randint(2, 4); copies = [block('a')] * k; pre = [f'# line {j}' for j in range(R.randint(0, 5))]
    A = pre[:]; starts = []
    for c in range(k): A += [f'def f{c}():']; starts.append(len(A)); A += c and copies[c] or copies[c]
    i = R.randrange(k); B = A[:]; B[starts[i] + 3] = '    y = x + 2  # fix'
    open('A', 'w').write('\n'.join(A) + '\n'); open('B', 'w').write('\n'.join(B) + '\n')
    d = subprocess.run(['diff', '-u', 'A', 'B'], capture_output=True, text=True).stdout
    # drift: unrelated insertions before/between copies, maybe drop another copy (with its def line)
    A2 = A[:]; tgt = starts[i] + 3; marks = list(range(len(A)))
    for _ in range(R.randint(1, 3)):
        p = R.randint(0, len(A2)); ins = [f'# new {R.randint(0, 99)}'] * R.randint(1, 8)
        A2[p:p] = ins; marks[p:p] = [None] * len(ins)
    if k > 2 and R.random() < .5:
        j = R.choice([c for c in range(k) if c != i]); s = marks.index(starts[j] - 1)
        del A2[s:s + 7]; del marks[s:s + 7]
    pos = marks.index(tgt); exp = A2[:]; exp[pos] = '    y = x + 2  # fix'
    cases.append({'base': '\n'.join(A2) + '\n', 'patch': d, 'expected': '\n'.join(exp) + '\n'})
json.dump(cases, open('cases.json', 'w'))
print(len(cases), 'cases')
