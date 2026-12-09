# P15: 카톡 내보내기 형식을 "데이터 표"로 두고 판독할 때의 함정과 속도 (합성 대화만, 실제 대화 없음)
import random, re, time
FMT = {  # 형식 이름 → (날짜 머리줄 틀, 메시지 줄 틀). 판독용 정규식은 표에서 만든다
 "pc":      ("--------------- {y}년 {m}월 {d}일 {wd} ---------------", "[{name}] [{ampm} {h}:{mi:02d}] {text}"),
 "android": ("{y}년 {m}월 {d}일 {wd}",                                "{y}년 {m}월 {d}일 {ampm} {h}:{mi:02d}, {name} : {text}"),
 "ios":     ("{y}년 {m}월 {d}일 {wd}",                                "{y}. {m}. {d}. {ampm} {h}:{mi:02d}, {name} : {text}"),
}
RX = {
 "pc":      re.compile(r"^\[(?P<name>.+?)\] \[(?P<ampm>오전|오후) (?P<h>\d{1,2}):(?P<mi>\d\d)\] (?P<text>.*)$"),
 "android": re.compile(r"^(?P<y>\d{4})년 (?P<m>\d{1,2})월 (?P<d>\d{1,2})일 (?P<ampm>오전|오후) (?P<h>\d{1,2}):(?P<mi>\d\d), (?P<name>.+?) : (?P<text>.*)$"),
 "ios":     re.compile(r"^(?P<y>\d{4})\. (?P<m>\d{1,2})\. (?P<d>\d{1,2})\. (?P<ampm>오전|오후) (?P<h>\d{1,2}):(?P<mi>\d\d), (?P<name>.+?) : (?P<text>.*)$"),
}
NAMES = ["김민수", "이 서연", "박[팀장]", "최: 지우", "Jay", "😀하늘"]
WD = "월화수목금토일"
def gen(n, seed):
    rnd = random.Random(seed); out = []
    for i in range(n):
        h24 = rnd.choice([0, 11, 12, 13, rnd.randrange(24)])
        text = rnd.choice(["안녕", "내일 3시 : 회의", "[사진]", "줄1\n줄2 : 둘째 줄", "ㅋㅋ [오후 3:04] 흉내", "😀"])
        out.append(dict(y=2024, m=1 + i // 400 % 12, d=1 + i // 40 % 28, h24=h24, mi=rnd.randrange(60), name=rnd.choice(NAMES), text=text))
    return out
def ampm(h24): return ("오전" if h24 < 12 else "오후"), (h24 % 12 or 12)
def write(fmt, msgs):
    head, line = FMT[fmt]; lines = []; last = None
    for m in msgs:
        if (m["y"], m["m"], m["d"]) != last:
            last = (m["y"], m["m"], m["d"]); lines.append(head.format(**m, wd=WD[(m["d"]) % 7] + "요일"))
        ap, h = ampm(m["h24"]); lines.append(line.format(**m, ampm=ap, h=h))
    return "\n".join(lines)
def parse(fmt, s):
    rx = RX[fmt]; out = []
    for ln in s.split("\n"):
        g = rx.match(ln)
        if g:
            h = int(g["h"]) % 12 + (12 if g["ampm"] == "오후" else 0)
            out.append([g["name"], h, int(g["mi"]), g["text"]])
        elif out and not re.match(r"^(-{5,} )?\d{4}년 \d{1,2}월 \d{1,2}일 .요일", ln): out[-1][3] += "\n" + ln  # 여러 줄 메시지
    return out
for fmt in FMT:
    msgs = gen(20000, 7); s = write(fmt, msgs)
    t0 = time.perf_counter(); got = parse(fmt, s); dt = time.perf_counter() - t0
    exp = [[m["name"], m["h24"], m["mi"], m["text"]] for m in msgs]
    bad = sum(a != b for a, b in zip(got, exp)) + abs(len(got) - len(exp))
    print(f"{fmt:8s} {len(s.encode())/1e6:5.2f} MB  {len(got)} msgs  mismatches={bad:5d}  {len(s.encode())/1e6/dt:5.1f} MB/s")
    if bad:
        i = next(i for i, (a, b) in enumerate(zip(got, exp)) if a != b); print("   first mismatch:", got[i], "!=", exp[i])
# 함정: 형식에 이스케이프가 없다. 메시지 안에 다른 대화를 붙여 넣으면 그 줄은 진짜 메시지 줄과 구별할 수 없다(모호한 형식).
print("-- 붙여 넣은 대화가 든 메시지 1%")
for fmt in FMT:
    msgs = gen(20000, 9); rnd = random.Random(1)
    for m in msgs:
        if rnd.random() < 0.01:
            fake = dict(m, name="김민수", text="전달된 말", h24=15, mi=4); ap, h = ampm(15)
            m["text"] = "아래 봐\n" + FMT[fmt][1].format(**fake, ampm=ap, h=h)
    s = write(fmt, msgs); got = parse(fmt, s)
    print(f"{fmt:8s} expected {len(msgs)} msgs, parsed {len(got)} (+{len(got)-len(msgs)} 가짜 메시지)")
