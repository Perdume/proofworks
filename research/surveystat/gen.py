# surveystat 시험 설문 생성기 (10회차 P30 생성기를 넓힘).
#
#   python3 -I gen.py OUT [N=30] [SEED=30]
#
# 구글 설문지 CSV 내보내기 모양(UTF-8 BOM, 타임스탬프 `2026. 3. 5 오후 2:07:33`, 체크박스는 고른 보기를
# 보기 순서대로 ", "로 이음, 그리드는 `질문 [행]` 열)의 설문 N개와 정답 truth.json을 쓴다.
# P30에서 넓힌 것:
#   - 쉼표가 든 체크박스 보기 9가지(괄호 안 쉼표 5, 괄호 없는 쉼표 4)
#   - 구글 '기타' 직접 입력: 체크박스는 고른 보기 뒤에, 객관식은 값으로(쉼표가 든 것도)
#   - 날짜 문항(두 모양), 소수 숫자 문항, 0~10 척도, 숫자 그리드
#   - 교차표용 그룹 문항(학년 등)을 모든 설문 맨 앞에
# 정답(truth.json)은 채점에만 쓴다: 문항 유형, 보기 목록, 행마다 고른 보기와 직접 입력.
import sys, os, csv, json, random

LIK = ["매우 그렇다", "그렇다", "보통이다", "그렇지 않다", "전혀 그렇지 않다"]
SAT = ["매우 만족", "만족", "보통", "불만족", "매우 불만족"]
GROUP = [("학년", ["1학년", "2학년", "3학년"]), ("응답자", ["교사", "학부모", "학생"]), ("성별", ["남", "여"]),
         ("학년", ["1학년", "2학년", "3학년", "4학년", "5학년", "6학년"])]
OPT = [["1학년", "2학년", "3학년"], ["남", "여"], ["교사", "학부모", "학생", "지역 주민"], ["예", "아니오"],
       ["버스", "도보", "자전거", "자가용"]]
CHK = [["독서", "운동", "코딩", "음악", "기타(학원, 과외 등)"],
       ["급식", "방과후", "상담, 진로 지도", "동아리"],
       ["알림장", "문자", "앱(하이클래스, 클래스팅)", "가정통신문"],
       ["주중(월~금)", "주말(토, 일)", "방학 중"],
       ["글쓰기, 토론", "수학, 과학 탐구", "예체능", "진로 체험"],
       ["박물관", "체험학습(농장, 숲)", "도서관", "공연, 전시 관람"],
       ["안전(교통, 학교폭력)", "건강", "학습 지원", "돌봄(아침, 저녁)"]]
TXT = ("급식이 맛있어요 시설이 낡았어요 선생님 친절 상담 시간이 부족 방과후 수업 다양 했으면 좋겠습니다 운동장 도서관 "
       "개방 연장 주차 불편 안내 문자 늦게 와요 아이가 즐거워 해요 숙제 많아요 2학기 에도 계속").split()
HOBBY = ("피아노 수영 태권도 바이올린 줄넘기 미술 보드게임 요리 사진 드론 발레 합창 축구 농구 배드민턴 탁구 바둑 "
         "체스 서예 도예 목공 코바늘 뜨개질 마술 연극 뮤지컬 우쿨렐레 드럼 클라이밍 스케이트 승마 펜싱 골프 등산 "
         "낚시 캠핑 천체관측 곤충채집 식물기르기 레고 큐브 종이접기 캘리그라피 웹툰 영상편집 작곡 랩 댄스").split()


def typed_pool(R):
    """Typed '기타' answers for one question: every one, and every comma piece, used once."""
    h = HOBBY[:]
    R.shuffle(h)
    out = []
    while len(h) >= 2:
        if R.random() < .3:
            out.append(f"{h.pop()}, {h.pop()}")  # a typed answer with a comma
        else:
            out.append(f"{h.pop()} {R.choice(['학원', '교실', '수업', '연습', '모임'])}")
    return out


def form(R, i, out):
    g = R.choice(GROUP)
    qs = [dict(title="타임스탬프", kind="timestamp"), dict(title=f"1. {g[0]}을(를) 고르세요", kind="single", options=g[1], group=True)]
    for k in range(R.randint(6, 12)):
        n = k + 2
        t = R.choice(["single", "single", "check", "check", "likert", "scale", "grid", "number", "text", "date", "scale10", "ngrid"])
        if t == "single":
            o = R.choice(OPT)
            qs.append(dict(title=f"{n}. 해당하는 것을 고르세요({o[0]} 등)", kind="single", options=o, typed=R.random() < .4))
        elif t == "check":
            qs.append(dict(title=f"{n}. 관심 있는 것을 모두 고르세요", kind="check", options=R.choice(CHK), typed=R.random() < .5))
        elif t == "likert":
            qs.append(dict(title=f"{n}. 프로그램에 만족한다", kind="likert", options=R.choice([LIK, SAT])))
        elif t == "scale":
            qs.append(dict(title=f"{n}. 추천 의향(1~5)", kind="scale", options=[str(x) for x in range(1, 6)]))
        elif t == "scale10":
            qs.append(dict(title=f"{n}. 친구에게 추천할 가능성(0~10)", kind="scale", options=[str(x) for x in range(0, 11)]))
        elif t == "grid":
            o = R.choice([LIK, SAT])
            qs += [dict(title=f"{n}. 영역별 만족도 [{row}]", kind="grid", options=o) for row in ("수업", "급식", "시설")]
        elif t == "ngrid":
            qs += [dict(title=f"{n}. 과목별 흥미(1~5) [{row}]", kind="grid", options=[str(x) for x in range(1, 6)]) for row in ("국어", "수학")]
        elif t == "number":
            if R.random() < .5:
                qs.append(dict(title=f"{n}. 주당 독서 시간(시간)", kind="number", decimals=False))
            else:
                qs.append(dict(title=f"{n}. 통학 시간(시간)", kind="number", decimals=True))
        elif t == "date":
            qs.append(dict(title=f"{n}. 상담 희망 날짜", kind="date", fmt=R.choice(["dots", "iso"])))
        else:
            qs.append(dict(title=f"{n}. 하고 싶은 말", kind="text"))
    pools = {j: typed_pool(R) for j, q in enumerate(qs) if q.get("typed")}
    rows, truth_rows = [], []
    for _ in range(R.randint(40, 300)):
        row = [f"2026. {R.randint(3, 11)}. {R.randint(1, 28)} {R.choice(['오전', '오후'])} {R.randint(1, 12)}:{R.randint(0, 59):02d}:{R.randint(0, 59):02d}"]
        tr = [None]
        for j, q in enumerate(qs[1:], 1):
            t, o = q["kind"], q.get("options")
            if R.random() < .05 and not q.get("group"):
                row.append(""); tr.append(None); continue
            if q.get("group") and R.random() < .03:
                row.append(""); tr.append(None); continue
            if t in ("single", "likert", "grid", "scale"):
                if q.get("typed") and R.random() < .07 and pools[j]:
                    v = pools[j].pop(); row.append(v); tr.append({"typed": v})
                else:
                    v = R.choices(o, weights=range(len(o), 0, -1))[0]; row.append(v); tr.append(v)
            elif t == "check":
                picked = sorted(R.sample(o, R.randint(1, 3)), key=o.index)  # 구글은 보기 순서대로 ", "로 잇는다
                typed = None
                if q.get("typed") and R.random() < .1 and pools[j]:
                    typed = pools[j].pop()
                    if R.random() < .3:
                        picked = []  # 기타만 고름
                row.append(", ".join(picked + ([typed] if typed else []))); tr.append({"chosen": picked, "typed": typed})
            elif t == "number":
                if q["decimals"]:
                    v = R.choice(["0.5", "1", "1.5", "0.25", "0.75", "2", "1.25", "3", "0.1", "0.2", "0.3"])
                else:
                    v = str(R.randint(0, 20))
                row.append(v); tr.append(v)
            elif t == "date":
                m, d = R.randint(3, 12), R.randint(1, 28)
                row.append(f"2026. {m}. {d}" if q["fmt"] == "dots" else f"2026-{m:02d}-{d:02d}"); tr.append(f"2026-{m:02d}")
            else:
                v = R.choice(["없음", "좋아요"]) if R.random() < .2 else " ".join(R.sample(TXT, R.randint(2, 6))) + R.choice([".", ", 감사합니다.", "!", ""])
                row.append(v); tr.append(v)
        rows.append(row); truth_rows.append(tr)
    name = f"form{i:02d}.csv"
    with open(os.path.join(out, name), "w", encoding="utf-8-sig", newline="") as f:
        w = csv.writer(f, lineterminator="\r\n"); w.writerow([q["title"] for q in qs]); w.writerows(rows)
    return dict(file=name, group=1, columns=qs, rows=truth_rows)


def main():
    out = sys.argv[1]
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 30
    seed = int(sys.argv[3]) if len(sys.argv) > 3 else 30
    os.makedirs(out, exist_ok=True)
    R = random.Random(seed)
    forms = [form(R, i, out) for i in range(n)]
    with open(os.path.join(out, "truth.json"), "w", encoding="utf-8") as f:
        json.dump(dict(seed=seed, forms=forms), f, ensure_ascii=False)
    q = sum(len(f["columns"]) for f in forms)
    print(f"surveystat: {n} surveys, {q} columns, {sum(len(f['rows']) for f in forms)} respondents written (seed {seed})")


if __name__ == "__main__":
    main()
