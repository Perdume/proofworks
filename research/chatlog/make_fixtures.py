#!/usr/bin/env python3
"""Write the synthetic KakaoTalk export fixtures of apps/chatlog/tests/fixtures.

    python3 -I research/chatlog/make_fixtures.py

Every name, number and message is made up. Real exports are personal data and
never go into the repository. The shapes follow the R5-05 kakaolog SPEC
(PC `[이름] [오후 3:04] 내용` under day dividers, Android
`2024년 1월 1일 오후 3:04, 이름 : 내용`, iPhone `2024. 1. 1. 오후 3:04, 이름 : 내용`,
the English PC export, the PC/Mac `.csv`).

Each fixture has a hand-written expected table next to it
(`<name>.expected.tsv`): what `chatlog --list` prints. Those are not written
here; this script only makes the inputs, so the expectations stay independent.
"""
import pathlib
import zipfile

OUT = pathlib.Path(__file__).resolve().parents[2] / "apps" / "chatlog" / "tests" / "fixtures"

PC_KO = """﻿산악회 단톡 ⛰ 님과 카카오톡 대화
저장한 날짜 : 2024-03-05 21:10:44

--------------- 2024년 3월 1일 금요일 ---------------
[박[총무]] [오전 8:58] 오늘 새 회원이 들어와요
김민수님이 들어왔습니다.
[김민수] [오전 9:00] 안녕하세요, 새로 들어온 김민수입니다
[박[총무]] [오전 9:02] 반가워요 민수 님!
[박[총무]] [오전 9:03] 3월 회비 3만원 입금 부탁드려요
계좌: 국민 123456-78-901234 박총무
[이: 서연] [오후 12:00] 사진
[이: 서연] [오후 12:00] 점심 산행 사진이에요 🏔️
[김민수] [오후 12:30] 회비 입금했습니다
[정하늘] [오후 11:59] 내일 집합 시간이 언제죠?
--------------- 2024년 3월 2일 토요일 ---------------
[박[총무]] [오전 12:00] 오전 7시 정문 앞이에요
[박[총무]] [오전 12:01] 늦으면 010-2345-6789 로 문자 주세요
[정하늘] [오전 7:05] 파일: 산행코스.pdf
[김민수] [오전 7:10] 이모티콘
[이: 서연] [오후 1:15] 삭제된 메시지입니다.
[김민수] [오후 3:04] 어제 공지 붙여 둘게요
[박[총무]] [오전 9:03] 3월 회비 3만원 입금 부탁드려요
[김민수] [오후 3:05] 위에 거 보고 입금하세요
정하늘님이 나갔습니다.
[이: 서연] [오후 6:00] 다음 달에 봬요
여러 줄 메시지
  들여쓴 줄
"""

ANDROID_KO = """회사 3팀 님과 카카오톡 대화
저장한 날짜 : 2024년 5월 10일 오후 6:30

2024년 5월 9일 목요일
2024년 5월 9일 오전 9:00, 최팀장 : 오늘 회의 10시입니다
2024년 5월 9일 오전 9:01, 한 지민 : 네 알겠습니다
2024년 5월 9일 오전 9:05, 최팀장님이 오 세훈님을 초대했습니다.
2024년 5월 9일 오전 9:06, 오 세훈 : 안녕하세요 :)
2024년 5월 9일 오후 12:00, 최팀장 : 점심 같이 해요
메뉴 : 김치찌개
2024년 5월 9일 오후 12:01, 한 지민 : 사진 3장
2024년 5월 9일 오후 6:40, 최팀장 : 오늘 회의록 붙입니다
2024년 5월 8일 오후 5:00, 박부장 : 내일 보고서 꼭 내세요
2024년 5월 9일 오후 6:41, 오 세훈 : 동영상
2024년 5월 10일 금요일
2024년 5월 10일 오전 12:00, 한 지민 : 음성메시지
2024년 5월 10일 오전 8:30, 오 세훈님이 나갔습니다.
"""

IOS_KO = """학부모 모임 (12명)과 카카오톡 대화
저장한 날짜 : 2024. 6. 1. 오후 9:00

2024년 5월 31일 금요일
2024. 5. 31. 오전 11:59, 윤 선생님 : 내일 현장학습 준비물 안내드려요
도시락, 물, 모자
2024. 5. 31. 오후 12:00, 강하나 엄마 : 감사합니다 🙏
2024. 5. 31. 오후 12:00: 송민호 아빠님이 들어왔습니다.
2024. 5. 31. 13:30, 송민호 아빠 : 늦게 들어왔어요. 연락처 010-9876-5432
2024. 5. 31. 오후 11:59, 강하나 엄마 : 이모티콘
2024년 6월 1일 토요일
2024. 6. 1. 오전 12:00, 윤 선생님 : <사진 읽지 않음>
2024. 6. 1. 오전 12:05, 강하나 엄마 : 삭제된 메시지입니다.
"""

PC_KO_CP949 = """동아리 님과 카카오톡 대화
저장한 날짜 : 2024-02-01 10:00:00

--------------- 2024년 1월 31일 수요일 ---------------
[가람] [오후 3:00] 내일 동아리 모임 있어요
[나래] [오후 3:01] 몇 시예요?
[가람] [오후 3:02] 오후 4시요
"""

PC_EN = """KakaoTalk Chats with Book Club 📚
Date Saved : 2024-04-03 20:45:12

--------------- Monday, April 1, 2024 ---------------
[Mina Park] [9:00 AM] Next book is The Overstory
Sora Lee joined this chatroom.
[Sora Lee] [9:02 AM] Hi everyone, new here!
[Mina Park] [9:03 AM] Welcome Sora 👋
[Jun] [12:30 PM] Photo
[Jun] [12:31 PM] chapter list for June
1-3 by Friday
[Sora Lee] [11:59 PM] my number is 010-3456-7890 if needed
--------------- Tuesday, April 2, 2024 ---------------
[Mina Park] [12:00 AM] File: schedule.pdf
[Jun] [7:15 AM] Emoticon
[Sora Lee] [8:00 PM] This message was deleted.
[Jun] [8:05 PM] copying what Mina said
[Mina Park] [9:03 AM] Welcome Sora 👋
[Jun] [8:06 PM] see above
Sora Lee left this chatroom.
"""

# the PC/Mac "CSV로 저장": quoted fields, seconds, a deleted row without sender
CSV = """﻿Date,User,Message
2024-07-01 09:00:00,"한별","이번 주 당번 정리해요"
2024-07-01 09:00:41,"서준 (총무)","월: 한별, 화: 서준 ""확정""\"
2024-07-01 09:01:10,"한별","확인했어요
수요일은 제가 할게요"
2024-07-01 12:00:00,"서준 (총무)","사진"
2024-07-01 18:30:05,"윤아","연락처 010-5555-1234 입니다"
,,"삭제된 메시지입니다."
2024-07-02 07:45:00,"윤아","[오후 3:04] 이런 줄도
2024년 7월 1일 오후 3:04, 한별 : 그대로 글자예요"
2024-07-02 08:00:00,"서준 (총무)","파일: 당번표.xlsx"
"""

NOT_CHAT = """3월 회의록
1. 안건: 봄 산행
2. 참석: 7명
"""


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    files = {
        "pc-ko.txt": PC_KO.encode("utf-8"),
        "android-ko.txt": ANDROID_KO.encode("utf-8"),
        "ios-ko.txt": IOS_KO.encode("utf-8"),
        "pc-ko-cp949.txt": PC_KO_CP949.encode("cp949"),
        "pc-en.txt": PC_EN.encode("utf-8"),
        "pc.csv": CSV.encode("utf-8"),
        "not-chat.txt": NOT_CHAT.encode("utf-8"),
    }
    for name, data in files.items():
        (OUT / name).write_bytes(data)
    # what a phone saves with "모든 메시지 내부 저장소에 저장": the chat text and media
    with zipfile.ZipFile(OUT / "android-ko.zip", "w", zipfile.ZIP_DEFLATED) as z:
        for name, data in (("KakaoTalkChats.txt", files["android-ko.txt"]), ("20240509_120100.jpg", b"\xff\xd8\xff\xe0 not a real photo \xff\xd9")):
            info = zipfile.ZipInfo(name, date_time=(2024, 5, 10, 18, 30, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, data)
    for p in sorted(OUT.iterdir()):
        print(f"{p.relative_to(OUT.parents[3])}: {p.stat().st_size} bytes")


if __name__ == "__main__":
    main()
