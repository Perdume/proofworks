#!/usr/bin/env python3
"""Write the 생기부 점검기 fixtures (apps/saenggibu/tests/fixtures).

    python3 research/saenggibu/make_fixtures.py

Needs openpyxl (verify-full environment). The files are committed; the quick
gate never runs this. Every name and sentence is made up.

  class-high.xlsx   a 고등학교 class: a title row above the header, 번호·이름,
                    a 세특 column named by subject (국어), 행동특성 및 종합의견,
                    진로활동; clean cells, an over-limit cell, line breaks,
                    기재 금지 의심 표현 (TOEIC, 교외 대회 수상, 대학명, 부모 직업,
                    학교명), an empty cell, a second hidden sheet.
  class-middle.csv  a 중학교 class in CP949 (as NEIS and old Excel save it):
                    번호, 성명, 자율활동, 동아리활동, 행특.
  texts.json        single-text cases for the golden file: area, level, text.
"""
import json
import pathlib

from openpyxl import Workbook

ROOT = pathlib.Path(__file__).resolve().parents[2]
FIX = ROOT / "apps" / "saenggibu" / "tests" / "fixtures"

LONG = (
    "문학 작품 속 인물의 심리 변화를 분석하는 활동에서 시대적 배경과 연결하여 설득력 있게 발표함. "
    "모둠 토의에서 다른 친구의 의견을 경청하고 근거를 들어 자신의 생각을 정리하는 태도가 돋보임. "
)

def high():
    wb = Workbook()
    ws = wb.active
    ws.title = "2학년 3반"
    ws.append(["2024학년도 2학년 3반 국어·행특·진로 (점검용 예시)"])
    ws.append(["번호", "이름", "국어 세특", "행동특성 및 종합의견", "진로활동"])
    rows = [
        (1, "김하늘",
         "시의 화자가 처한 상황을 파악하고 비유적 표현의 효과를 탐구함. 수업 중 질문을 통해 해석의 근거를 넓혀 감.",
         "책임감이 강하고 맡은 일을 끝까지 해내는 성실한 학생임. 학급 행사에서 친구들의 의견을 조율함.",
         "환경 공학자를 꿈꾸며 미세먼지 저감 기술을 조사하여 발표함."),
        (2, "이도윤",
         "TOEIC 900점을 받을 만큼 영어 실력이 뛰어나며 영어 원서를 읽고 감상문을 씀.",
         "아버지가 의사여서 생명 존중의 가치를 일찍 깨달았다고 말하며 봉사에 열심임.",
         "서울대학교 견학 프로그램에 참여한 뒤 의생명 분야로 진로를 구체화함."),
        (3, "박서준",
         (LONG * 6).strip(),
         "교외 대회에서 수상한 경험을 바탕으로 자신감을 얻음.\n수업 태도가 바르고 질문이 많음.",
         ""),
        (4, "최유나",
         "한빛고등학교 축제에서 국어 동아리 부스를 운영하며 시 낭송회를 기획함.",
         "친구의 어려움을 먼저 살피는 따뜻한 마음을 지님.\n학급 회의에서 규칙 개정을 제안함.",
         "논문을 읽고 인공지능 윤리에 관한 탐구 보고서를 작성함."),
        (5, "정민재",
         "영어 시간에 토론을 주도하고 교과서 지문을 재구성하여 친구들에게 설명함.",
         "수학 학습 도우미로 활동하며 친구들의 질문에 친절히 답함.",
         "모의고사 성적 향상을 목표로 학습 계획을 세움."),
    ]
    for r in rows:
        ws.append(list(r))
    hidden = wb.create_sheet("메모")
    hidden.append(["담임 메모"])
    hidden.sheet_state = "hidden"
    wb.save(FIX / "class-high.xlsx")

def middle():
    rows = [
        ["번호", "성명", "자율활동", "동아리활동", "행특"],
        ["1", "한지우", "학급 자치 회의에서 서기를 맡아 회의록을 꼼꼼히 정리함.", "과학 탐구 동아리에서 물로켓을 만들어 발사 각도와 비행 거리의 관계를 탐구함.", "밝고 긍정적인 태도로 친구들과 잘 어울림."],
        ["2", "윤시우", "교내 과학탐구대회에서 금상을 받음.", "방송 동아리에서 학교 소식을 전하는 영상을 제작함.", "한자능력검정 3급을 취득할 만큼 성실함."],
        ["3", "오다은", "학급 환경 정리 활동에 꾸준히 참여함.", "", "어머니가 운영하시는 회사에서 일을 도우며 경제에 관심을 가짐."],
    ]
    text = "\r\n".join(",".join('"' + c.replace('"', '""') + '"' if ("," in c or '"' in c) else c for c in r) for r in rows) + "\r\n"
    (FIX / "class-middle.csv").write_bytes(text.encode("cp949"))

def texts():
    cases = [
        {"name": "clean", "level": "high", "area": "subject_note", "text": "시의 화자가 처한 상황을 파악하고 비유적 표현의 효과를 탐구함."},
        {"name": "language-test", "level": "high", "year": 2024, "area": "subject_note", "text": "TOEFL 110점을 받았으며 영어 토론에서 논리적으로 주장함."},
        {"name": "newline", "level": "high", "area": "behavior", "text": "성실함.\r\n배려심이 깊음.\n질문이 많음."},
        {"name": "newline-2", "level": "high", "area": "behavior", "newline": 2, "text": "성실함.\r\n배려심이 깊음.\n질문이 많음."},
        {"name": "over", "level": "high", "area": "volunteer", "text": ("지역 아동센터에서 초등학생의 학습을 도우며 눈높이에 맞춘 설명 방법을 고민함. " * 6).strip()},
        {"name": "mixed", "level": "high", "area": "career", "text": "KAIST 교수의 특강을 듣고, 특허 출원 과정을 조사함. 삼성전자 견학 후 반도체 공정에 흥미를 느낌 😀"},
        {"name": "award-area", "level": "high", "area": "award_name", "text": "교내 과학탐구대회 금상"},
        {"name": "middle-contest", "level": "middle", "area": "club", "text": "교내 수학경시대회에 참가하여 은상을 받음."},
        {"name": "middle-mock", "level": "middle", "area": "subject_note", "text": "모의고사 문제를 풀며 개념을 복습함."},
        {"name": "elementary", "level": "elementary", "area": "behavior", "text": "친구를 배려하고 수업에 적극적으로 참여함. 영어 학원에서 배운 표현을 발표함."},
        {"name": "school-own", "level": "high", "area": "club", "text": "가람제 공연을 기획함."},
        {"name": "symbols", "level": "high", "area": "subject_note", "text": "‘공감’과 “소통”을 주제로 한 글쓰기 — 3·1 운동 ① 자료 분석 (A+)"},
    ]
    (FIX / "texts.json").write_text(json.dumps(cases, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")

if __name__ == "__main__":
    FIX.mkdir(parents=True, exist_ok=True)
    high()
    middle()
    texts()
    for p in sorted(FIX.iterdir()):
        print(p.relative_to(ROOT), p.stat().st_size)
