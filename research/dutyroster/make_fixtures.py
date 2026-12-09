#!/usr/bin/env python3
"""Write the three fixture wards for the dutyroster gate (deterministic).

  ward-enough.json  20 nurses: room for every rule
  ward-tight.json   16 nurses: needed shifts within 4% of what people can work, requests
  ward-short.json   12 nurses: 68+ shifts more than people can work while keeping days off

January 2027 (starts on a Friday; 1 Jan is a public holiday). Names are made up.
usage: make_fixtures.py OUT_DIR
"""
import json, os, random, sys

FAMILY = "김이박최정강조윤장임한오서신권황안송류홍"
GIVEN = ["민지", "서연", "지우", "하은", "수빈", "예린", "다은", "유진", "가영", "소희",
         "나연", "보람", "지혜", "은지", "혜원", "슬기", "하린", "채원", "윤아", "세영"]

RULES = {
    "cover_min": {"on": True, "hard": False, "weight": 100},
    "cover_max": {"on": True, "hard": False, "weight": 20},
    "skill": {"on": True, "hard": False, "weight": 60},
    "forbid": {"on": True, "hard": True, "weight": 50, "patterns": ["N-D", "N-E", "E-D", "N-O-D"]},
    "night_row": {"on": True, "hard": True, "weight": 50, "max": 3},
    "off_after_night": {"on": True, "hard": False, "weight": 30, "days": 2},
    "work_row": {"on": True, "hard": True, "weight": 40, "max": 5},
    "off_count": {"on": True, "hard": False, "weight": 20, "min": 11, "max": 13},
    "night_count": {"on": True, "hard": False, "weight": 20, "max": 7},
    "requests": {"on": True, "weight": 10},
    "fair_nights": {"on": True, "weight": 3},
    "fair_weekends": {"on": True, "weight": 2},
    "fair_holidays": {"on": True, "weight": 2},
}

def ward(n, cover, seed, hard_leave, soft_offs):
    rnd = random.Random(seed)
    people = []
    for i in range(n):
        grade = 2 if i < max(3, n // 4) else (0 if i >= n - 3 else 1)
        p = {"name": FAMILY[i % len(FAMILY)] + GIVEN[i % len(GIVEN)], "grade": grade}
        if i == n - 1:
            p["cannot"] = ["N"]  # e.g. pregnant: no nights
        prev = rnd.choice([["D", "D", "O"], ["N", "N", "O"], ["E", "E", "E"], ["O", "N", "N"], ["D", "E", "O"], ["N", "O", "O"]])
        p["prev"] = prev
        people.append(p)
    requests = []
    for who, start, length in hard_leave:
        for d in range(start, start + length):
            requests.append({"who": who, "day": d, "code": "O", "hard": True})
    for _ in range(soft_offs):
        requests.append({"who": rnd.randrange(n), "day": rnd.randrange(1, 32), "code": "O", "hard": False})
    return {
        "start": "2027-01-01",
        "days": 31,
        "holidays": [1],
        "shifts": [{"code": "D", "name": "낮"}, {"code": "E", "name": "저녁"}, {"code": "N", "name": "밤", "night": True}],
        "off": {"code": "O", "name": "휴무"},
        "grades": ["신규", "일반", "책임"],
        "people": people,
        "cover": cover,
        "skill": [{"shift": s, "grade": 2, "min": 1} for s in ("D", "E", "N")],
        "requests": requests,
        "pins": [],
        "rules": RULES,
    }

def main():
    out = sys.argv[1]
    big = {"D": {"min": 4, "max": 5, "weekend_min": 3, "weekend_max": 4},
           "E": {"min": 4, "max": 5, "weekend_min": 3, "weekend_max": 4},
           "N": {"min": 3, "max": 4, "weekend_min": 3, "weekend_max": 3}}
    mid = {"D": {"min": 4, "max": 5, "weekend_min": 3, "weekend_max": 4},
           "E": {"min": 4, "max": 5, "weekend_min": 3, "weekend_max": 4},
           "N": {"min": 3, "max": 3, "weekend_min": 2, "weekend_max": 3}}
    wards = {
        "ward-enough.json": ward(20, big, 1, [(4, 11, 4)], 8),
        "ward-tight.json": ward(16, mid, 2, [(2, 18, 5), (9, 4, 3)], 12),
        "ward-short.json": ward(12, mid, 3, [(5, 25, 4)], 6),
    }
    for name, w in wards.items():
        with open(os.path.join(out, name), "w", encoding="utf-8") as f:
            json.dump(w, f, ensure_ascii=False, indent=1)
            f.write("\n")
    print("wrote", ", ".join(wards))

main()
