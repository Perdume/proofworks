"""Synthetic survey exports for the surveyreport gate (P30 shape, fixed seeds).

    python3 -I gen.py OUTDIR [N]

Writes three surveys (survey1..3) of 12 questions and N respondents (default
300) in the three shapes people download:

  surveyK_utf8.csv    Google Forms CSV (UTF-8 with BOM)
  surveyK_cp949.csv   the same saved again by Excel as CSV (CP949)
  surveyK.xlsx        an .xlsx (timestamps as date cells, numbers as numbers;
                      survey2 has a title row above the header)

and truth.json: per survey the real kind of every column, the true options of
the checkbox questions (with commas inside: "기타(학원, 과외 등)" by its bracket,
"상담, 진로 지도" only because "상담" is always followed by "진로 지도"), the
typed "기타" answers, and the ten phone numbers written into free answers.

Google joins the chosen checkbox options in option order with ", " and puts a
typed "기타" answer last. Nothing here reads the engine; the oracle grades it.
"""
import csv
import datetime
import json
import os
import random
import sys

LIK = ["매우 그렇다", "그렇다", "보통이다", "그렇지 않다", "전혀 그렇지 않다"]
GRADES = ["1학년", "2학년", "3학년"]
ROLES = ["교사", "학부모", "학생", "지역 주민"]
ACT = ["독서", "운동", "코딩", "음악", "기타(학원, 과외 등)"]
SUP = ["급식", "방과후", "상담, 진로 지도", "동아리"]
NOTICE = ["알림장", "문자", "앱(하이클래스, 클래스팅)", "가정통신문"]
WORDS = ("급식이 맛있어요 시설이 낡았어요 선생님 친절 상담 시간이 부족 방과후 수업 다양 했으면 좋겠습니다 운동장 "
         "도서관 개방 연장 주차 불편 안내 문자 늦게 와요 아이가 즐거워 해요 숙제 많아요 2학기 에도 계속").split()
SURNAMES = "김 이 박 최 정 강 조 윤 장 임 한 오 서 신 권 황 안 송 류 홍".split()
GIVEN = "민준 서연 도윤 서윤 하준 지우 시우 하은 주원 지호 지유 준서 수아 예준 채원 건우 다은 현우 지민".split()

COLUMNS = [
    ("타임스탬프", "timestamp", None),
    ("이름", "personal", None),
    ("연락처", "personal", None),
    ("1. 학년", "single", GRADES),
    ("2. 응답자 구분", "single", ROLES),
    ("3. 관심 있는 활동을 모두 고르세요", "check", ACT),
    ("4. 필요한 지원을 모두 고르세요", "check", SUP),
    ("5. 학교 프로그램에 만족한다", "likert", LIK),
    ("6. 다른 학부모에게 추천할 의향(1~5)", "scale", ["1", "2", "3", "4", "5"]),
    ("7. 영역별 만족도 [수업]", "grid", LIK),
    ("7. 영역별 만족도 [급식]", "grid", LIK),
    ("7. 영역별 만족도 [시설]", "grid", LIK),
    ("8. 주당 독서 시간(시간)", "number", None),
    ("9. 가정통신문을 받는 방법", "single", NOTICE),
    ("10. 학교에 하고 싶은 말", "text", None),
]
TITLES = {1: "2026 학교 교육활동 만족도 조사", 2: "2026 학부모 수요 조사", 3: "2026 방과후학교 설문"}


def survey(k, n):
    R = random.Random(1000 + k)
    rows, stamps = [], []
    # the respondent kinds: "지역 주민" only 3 people (a small group)
    roles = ["지역 주민"] * 3 + [R.choice(ROLES[:3]) for _ in range(n - 3)]
    R.shuffle(roles)
    phone_rows = set(R.sample(range(n), 10))
    other_rows = R.sample(range(n), 2)
    phones = []
    start = datetime.datetime(2026, 3 + k, 2, 8, 0, 0)
    for i in range(n):
        t = start + datetime.timedelta(seconds=R.randint(0, 14 * 86400))
        stamps.append(t)
        h = t.hour % 12 or 12
        ts = f"{t.year}. {t.month}. {t.day} {'오후' if t.hour >= 12 else '오전'} {h}:{t.minute:02d}:{t.second:02d}"
        name = R.choice(SURNAMES) + R.choice(GIVEN)
        tel = f"010-{R.randint(2000, 9999)}-{R.randint(1000, 9999)}"
        row = [ts, name, tel]
        for title, kind, opts in COLUMNS[3:]:
            if kind != "text" and R.random() < 0.05:
                row.append("")
                continue
            if title.startswith("2."):
                row.append(roles[i])
            elif kind in ("single", "likert", "grid", "scale"):
                w = list(range(len(opts), 0, -1)) if k != 2 else list(range(1, len(opts) + 1))
                row.append(R.choices(opts, weights=w)[0])
            elif kind == "check":
                picked = sorted(R.sample(opts, R.randint(1, 3)), key=opts.index)
                cell = ", ".join(picked)
                if title.startswith("3.") and i in other_rows:
                    cell += ", " + ("피아노 학원" if i == other_rows[0] else "수영 강습")
                row.append(cell)
            elif kind == "number":
                row.append(str(R.randint(0, 20)))
            else:
                if i in phone_rows:
                    p = f"010-{R.randint(2000, 9999)}-{R.randint(1000, 9999)}"
                    phones.append(p)
                    row.append(R.choice(["상담 부탁드립니다 ", "연락 주세요 ", "담임 선생님과 통화 원해요 "]) + p)
                elif R.random() < 0.2:
                    row.append(R.choice(["없음", "없습니다", "", "좋아요"]))
                else:
                    row.append(" ".join(R.sample(WORDS, R.randint(2, 6))) + R.choice([".", ", 감사합니다.", "!", ""]))
        rows.append(row)
    return rows, stamps, phones, [r[5] for r in rows], other_rows


def write(out, k, n):
    import openpyxl

    rows, stamps, phones, _, other_rows = survey(k, n)
    header = [c[0] for c in COLUMNS]
    base = os.path.join(out, f"survey{k}")
    with open(base + "_utf8.csv", "w", encoding="utf-8-sig", newline="") as f:
        csv.writer(f).writerows([header] + rows)
    with open(base + "_cp949.csv", "w", encoding="cp949", newline="") as f:
        csv.writer(f).writerows([header] + rows)
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "설문지 응답 시트1"
    if k == 2:
        ws.append([TITLES[k] + " 응답 결과"])
    ws.append(header)
    for r, t in zip(rows, stamps):
        cells = list(r)
        cells[0] = t
        num = [i for i, c in enumerate(COLUMNS) if c[1] == "number"][0]
        if cells[num] != "":
            cells[num] = int(cells[num])
        ws.append(cells)
    for row in ws.iter_rows(min_row=3 if k == 2 else 2, max_col=1):
        row[0].number_format = "yyyy-mm-dd hh:mm:ss"
    wb.save(base + ".xlsx")
    return {
        "title": TITLES[k],
        "rows": n,
        "header_row": 1 if k == 2 else 0,
        "columns": [{"title": t, "kind": kind, "options": opts} for t, kind, opts in COLUMNS],
        "phones": phones,
        "other": ["피아노 학원", "수영 강습"],
        "other_rows": other_rows,
        "period": [min(stamps).strftime("%Y-%m-%d"), max(stamps).strftime("%Y-%m-%d")],
    }


def main():
    out = sys.argv[1]
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 300
    os.makedirs(out, exist_ok=True)
    truth = {f"survey{k}": write(out, k, n) for k in (1, 2, 3)}
    with open(os.path.join(out, "truth.json"), "w", encoding="utf-8") as f:
        json.dump(truth, f, ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main()
