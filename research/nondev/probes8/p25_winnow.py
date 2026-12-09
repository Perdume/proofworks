# P25: 학생 과제 서로 베낀 곳 찾기 — 위노잉(Schleimer·Wilkerson·Aiken 2003, MOSS 방식) 지문으로 40명 × 약 3,000자 합성 글에서 심어 둔 베낀 구간을 찾는다.
# 보장: 정규화한 글에서 길이 ≥ w+k-1인 공통 부분 문자열은 반드시 지문 하나를 공유한다. 띄어쓰기·문장부호만 바꾼 베끼기도 찾는지, 과제 안내문(모두 공통)을 빼는지 본다.
import random, time, hashlib, unicodedata, re, itertools
K, W = 12, 8; T = W + K - 1
r = random.Random(11)
syl = [chr(0xAC00 + i) for i in r.sample(range(11172), 900)]
words = ["".join(r.choice(syl) for _ in range(r.randint(1, 4))) for _ in range(3000)]
sent = lambda: " ".join(r.choice(words) for _ in range(r.randint(5, 14))) + r.choice([".", ".", "!", "?"])
prompt = "다음 글을 읽고 자신의 생각을 논리적으로 서술하시오. 근거를 두 가지 이상 제시할 것."
docs = [prompt + " " + " ".join(sent() for _ in range(60)) for _ in range(40)]
plants = []  # (a, b, 길이, 변형)
for _ in range(30):
    a, b = r.sample(range(40), 2); L = r.choice([15, 20, 30, 60, 120, 300]); s = r.randrange(len(docs[a]) - L - 10); piece = docs[a][s:s + L]
    mut = r.choice(["그대로", "띄어쓰기", "문장부호"])
    if mut == "띄어쓰기": piece = piece.replace(" ", "")
    if mut == "문장부호": piece = piece.replace(".", ",").replace(" ", "  ")
    pos = r.randrange(len(docs[b])); docs[b] = docs[b][:pos] + " " + piece + " " + docs[b][pos:]; plants.append((a, b, L, mut, piece))
def norm(t):  # NFC, 글자·숫자만 남김(띄어쓰기·문장부호 무시), 원래 위치 표를 함께
    t = unicodedata.normalize("NFC", t); keep = [(c, i) for i, c in enumerate(t) if c.isalnum()]; return "".join(c for c, _ in keep), [i for _, i in keep]
def fingerprints(s):
    hs = [int.from_bytes(hashlib.blake2b(s[i:i + K].encode(), digest_size=8).digest(), "big") for i in range(len(s) - K + 1)]
    fp = set(); last = -1
    for i in range(len(hs) - W + 1):
        win = hs[i:i + W]; m = min(win); j = i + max(x for x in range(W) if win[x] == m)  # 오른쪽 최소
        if j != last: fp.add(hs[j]); last = j
    return fp
t0 = time.perf_counter(); N = [norm(d)[0] for d in docs]; F = [fingerprints(s) for s in N]
pn = norm(prompt)[0]; common = {int.from_bytes(hashlib.blake2b(pn[i:i + K].encode(), digest_size=8).digest(), "big") for i in range(len(pn) - K + 1)}
# 과제 안내문은 지문이 아니라 모든 k-글자 해시를 뺀다: 지문만 빼면 경계 창에서 다른 최소값이 골라져 새어 나온다(그렇게 했던 첫 시도: 268쌍 중 242쌍이 거짓 일치)
pairs = {}
for a, b in itertools.combinations(range(40), 2):
    sh = (F[a] & F[b]) - common
    if sh: pairs[(a, b)] = len(sh)
dt = time.perf_counter() - t0
found = 0; detail = {}
for a, b, L, mut, piece in plants:
    n = len(norm(piece)[0]); key = (min(a, b), max(a, b)); hit = key in pairs; detail.setdefault((n >= T), []).append(hit); found += hit
print(f"글 40개, 평균 {sum(map(len, docs))//40}자, k={K}, w={W} → 보장 길이 {T}자(정규화 후). 지문 평균 {sum(map(len, F))//40}개/글, 전체 {dt*1e3:.0f} ms")
print(f"심은 베끼기 30건: 정규화 길이 ≥ {T}자 {len(detail.get(True, []))}건 중 찾음 {sum(detail.get(True, []))}, 미만 {len(detail.get(False, []))}건 중 찾음 {sum(detail.get(False, []))}")
planted_pairs = {(min(a, b), max(a, b)) for a, b, *_ in plants}
print(f"지문을 나눈 쌍 {len(pairs)}개 중 심지 않은 쌍(우연 일치) {len(set(pairs) - planted_pairs)}개; 안내문을 안 빼면 쌍 수 {sum(1 for a, b in itertools.combinations(range(40), 2) if F[a] & F[b])}")
