#!/usr/bin/env python3
"""Write the icskit fixtures (crates/icskit/tests/data/) byte for byte.

    python3 -I research/icskit/make_fixtures.py crates/icskit/tests/data

Every file is synthetic: the exporter files copy the shape each calendar
app writes (property order, folding, time zone blocks) with made-up events;
the lint files each break the rules listed in their .expected file. Python's
own codecs write the CP949 file; nothing here needs a package.
"""
import os
import sys


def fold(line: str) -> str:
    """RFC 5545 folding at 75 octets, between characters (what icskit does)."""
    out, cur, limit = [], b"", 75
    for ch in line:
        b = ch.encode("utf-8")
        if len(cur) + len(b) > limit:
            out.append(cur)
            cur, limit = b"", 74
        cur += b
    out.append(cur)
    return "\r\n ".join(x.decode("utf-8") for x in out) + "\r\n"


def fold_bytes(line: str) -> bytes:
    """Folding at exactly 75 octets, cutting characters (the bug icskit reports)."""
    b = line.encode("utf-8")
    parts, i, limit = [], 0, 75
    while len(b) - i > limit:
        parts.append(b[i:i + limit])
        i += limit
        limit = 74
    parts.append(b[i:])
    return b"\r\n ".join(parts) + b"\r\n"


def ics(lines, fold_fn=fold) -> bytes:
    parts = [fold_fn(l) for l in lines]
    return b"".join(p if isinstance(p, bytes) else p.encode("utf-8") for p in parts)


SEOUL = ["BEGIN:VTIMEZONE", "TZID:Asia/Seoul", "X-LIC-LOCATION:Asia/Seoul", "BEGIN:STANDARD",
         "TZOFFSETFROM:+0900", "TZOFFSETTO:+0900", "TZNAME:KST", "DTSTART:19700101T000000",
         "END:STANDARD", "END:VTIMEZONE"]

LONG = ("2026학년도 1학기 학부모 총회를 아래와 같이 안내합니다. 학교 교육과정 설명, 담임 상담 신청 접수, "
        "방과후학교 수강 신청 안내가 있으니 많은 참석 바랍니다. 주차 공간이 좁으니 대중교통을 이용해 주세요.")

FILES = {}

FILES["export/google.ics"] = ics([
    "BEGIN:VCALENDAR", "PRODID:-//Google Inc//Google Calendar 70.9054//EN", "VERSION:2.0",
    "CALSCALE:GREGORIAN", "METHOD:PUBLISH", "X-WR-CALNAME:우리 반 일정", "X-WR-TIMEZONE:Asia/Seoul",
    *SEOUL,
    "BEGIN:VEVENT", "DTSTART;VALUE=DATE:20260302", "DTEND;VALUE=DATE:20260303",
    "DTSTAMP:20261201T010203Z", "UID:3n1q2r7e0kq4v9k6h5u2j8m1ab@google.com",
    "CREATED:20261120T050000Z", "DESCRIPTION:", "LAST-MODIFIED:20261120T050000Z", "LOCATION:",
    "SEQUENCE:0", "STATUS:CONFIRMED", "SUMMARY:개학식", "TRANSP:TRANSPARENT", "END:VEVENT",
    "BEGIN:VEVENT", "DTSTART;TZID=Asia/Seoul:20260309T150000", "DTEND;TZID=Asia/Seoul:20260309T163000",
    "RRULE:FREQ=WEEKLY;WKST=SU;COUNT=4;BYDAY=MO", "DTSTAMP:20261201T010203Z",
    "UID:7c2l1v0p9o8i7u6y5t4r3e2w1q@google.com", "CREATED:20261120T050100Z",
    "DESCRIPTION:" + LONG.replace(",", "\\,") + "\\n문의: 교무실 02-123-4567",
    "LAST-MODIFIED:20261120T050100Z", "LOCATION:본관 3층 시청각실\\, 서울 중구", "SEQUENCE:0",
    "STATUS:CONFIRMED", "SUMMARY:학부모 총회", "TRANSP:OPAQUE",
    "BEGIN:VALARM", "ACTION:DISPLAY", "DESCRIPTION:This is an event reminder", "TRIGGER:-P0DT0H30M0S",
    "END:VALARM", "END:VEVENT",
    "BEGIN:VEVENT", "DTSTART;VALUE=DATE:20260723", "DTEND;VALUE=DATE:20260827",
    "DTSTAMP:20261201T010203Z", "UID:0a9s8d7f6g5h4j3k2l1z0x9c8v@google.com", "SUMMARY:여름방학",
    "TRANSP:TRANSPARENT", "END:VEVENT",
    "END:VCALENDAR",
])

FILES["export/apple.ics"] = ics([
    "BEGIN:VCALENDAR", "METHOD:PUBLISH", "VERSION:2.0", "X-WR-CALNAME:가족", "PRODID:-//Apple Inc.//macOS 15.1//EN",
    "X-APPLE-CALENDAR-COLOR:#1BADF8", "X-WR-TIMEZONE:Asia/Seoul", "CALSCALE:GREGORIAN",
    "BEGIN:VTIMEZONE", "TZID:Asia/Seoul", "BEGIN:DAYLIGHT", "TZOFFSETFROM:+0900",
    "RRULE:FREQ=YEARLY;UNTIL=19880507T150000Z;BYMONTH=5;BYDAY=2SU", "DTSTART:19870510T020000",
    "TZNAME:GMT+9", "TZOFFSETTO:+1000", "END:DAYLIGHT", "BEGIN:STANDARD", "TZOFFSETFROM:+1000",
    "DTSTART:19881009T030000", "TZNAME:GMT+9", "TZOFFSETTO:+0900", "END:STANDARD", "END:VTIMEZONE",
    "BEGIN:VEVENT", "TRANSP:OPAQUE", "DTEND;TZID=Asia/Seoul:20261224T200000",
    "UID:4F2C9A7E-1B3D-4E5F-8A9B-0C1D2E3F4A5B", "DTSTAMP:20261201T120000Z",
    "LOCATION:서울특별시 중구 세종대로 110\\n서울시청",
    'X-APPLE-STRUCTURED-LOCATION;VALUE=URI;X-ADDRESS="서울특별시 중구 세종대로 110";X-APPLE-RADIUS=70.5;X-TITLE=서울시청:geo:37.566535,126.977969',
    "SEQUENCE:0", "SUMMARY:크리스마스 이브 저녁 🎄", "LAST-MODIFIED:20261201T120000Z", "CREATED:20261201T115900Z",
    "DTSTART;TZID=Asia/Seoul:20261224T180000",
    "BEGIN:VALARM", "X-WR-ALARMUID:9D0E1F2A-3B4C-4D5E-8F6A-7B8C9D0E1F2A", "UID:9D0E1F2A-3B4C-4D5E-8F6A-7B8C9D0E1F2A",
    "TRIGGER:-PT1H", "ATTACH;VALUE=URI:Chord", "ACTION:AUDIO", "END:VALARM", "END:VEVENT",
    "BEGIN:VEVENT", "TRANSP:TRANSPARENT", "DTEND;VALUE=DATE:19900516", "UID:5A6B7C8D-9E0F-4A1B-9C2D-3E4F5A6B7C8D",
    "DTSTAMP:20261201T120000Z", "SUMMARY:엄마 생신", "DTSTART;VALUE=DATE:19900515", "RRULE:FREQ=YEARLY",
    "CATEGORIES:가족,기념일", "END:VEVENT",
    "END:VCALENDAR",
])

FILES["export/outlook.ics"] = ics([
    "BEGIN:VCALENDAR", "PRODID:-//Microsoft Corporation//Outlook 16.0 MIMEDIR//EN", "VERSION:2.0",
    "METHOD:PUBLISH", "X-CALSTART:20260310T010000Z", "X-CALEND:20260310T020000Z", "X-WR-CALNAME:일정",
    "BEGIN:VTIMEZONE", "TZID:Korea Standard Time", "BEGIN:STANDARD", "DTSTART:16010101T000000",
    "TZOFFSETFROM:+0900", "TZOFFSETTO:+0900", "END:STANDARD", "END:VTIMEZONE",
    "BEGIN:VEVENT", "CLASS:PUBLIC", "CREATED:20261201T013000Z",
    "DESCRIPTION:안건: 예산 검토\\, 일정 조율\\n장소는 바뀔 수 있습니다.\\n",
    "DTEND;TZID=Korea Standard Time:20260310T110000", "DTSTAMP:20261201T013000Z",
    "DTSTART;TZID=Korea Standard Time:20260310T100000", "LAST-MODIFIED:20261201T013000Z",
    "LOCATION:본사 5층 회의실", "PRIORITY:5", "SEQUENCE:0", "SUMMARY;LANGUAGE=ko:주간 회의", "TRANSP:OPAQUE",
    "UID:040000008200E00074C5B7101A82E00800000000A0B1C2D3E4F5A60100000000000000001000000012345678",
    "X-ALT-DESC;FMTTYPE=text/html:<html><body><p>안건</p></body></html>",
    "X-MICROSOFT-CDO-BUSYSTATUS:BUSY", "X-MICROSOFT-CDO-IMPORTANCE:1",
    "BEGIN:VALARM", "TRIGGER:-PT15M", "ACTION:DISPLAY", "DESCRIPTION:Reminder", "END:VALARM", "END:VEVENT",
    "BEGIN:VEVENT", "CLASS:PUBLIC", "DTSTART;VALUE=DATE:20260505", "DTEND;VALUE=DATE:20260506",
    "DTSTAMP:20261201T013000Z", "SUMMARY;LANGUAGE=ko:어린이날", "TRANSP:TRANSPARENT",
    "UID:040000008200E00074C5B7101A82E00800000000A0B1C2D3E4F5A60100000000000000001000000087654321",
    "X-MICROSOFT-CDO-ALLDAYEVENT:TRUE", "END:VEVENT",
    "END:VCALENDAR",
])

# A school site's generator: LF line ends, long lines never folded.
FILES["export/school-site.ics"] = "\n".join([
    "BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//school//calendar 1.0//KO", "X-WR-CALNAME:○○초 학사일정",
    "BEGIN:VEVENT", "UID:20260302-1@school.example", "DTSTAMP:20260201T000000Z",
    "DTSTART;VALUE=DATE:20260302", "DTEND;VALUE=DATE:20260303", "SUMMARY:입학식 및 시업식",
    "DESCRIPTION:" + LONG.replace(",", "\\,"), "END:VEVENT",
    "BEGIN:VEVENT", "UID:20260501-1@school.example", "DTSTAMP:20260201T000000Z",
    "DTSTART;VALUE=DATE:20260501", "DTEND;VALUE=DATE:20260506", "SUMMARY:재량휴업일(5.1.~5.5.)", "END:VEVENT",
    "END:VCALENDAR", ""]).encode("utf-8")

# A byte-counting folder (many PHP and spreadsheet macros): cuts Hangul in two.
FILES["lint/split-utf8.ics"] = ics([
    "BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//macro//1//KO",
    "BEGIN:VEVENT", "UID:a1", "DTSTAMP:20260201T000000Z", "DTSTART;VALUE=DATE:20260302",
    "SUMMARY:" + "학부모 상담 주간 안내 (1학년 담임 선생님과 개별 상담 일정을 잡아 주세요)",
    "DESCRIPTION:" + LONG, "END:VEVENT", "END:VCALENDAR",
], fold_bytes)

FILES["lint/cp949.ics"] = "\r\n".join([
    "BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//old//exporter//KO",
    "BEGIN:VEVENT", "UID:c1", "DTSTAMP:20260201T000000Z", "DTSTART;VALUE=DATE:20260302",
    "SUMMARY:개학식", "LOCATION:강당", "END:VEVENT", "END:VCALENDAR", ""]).encode("cp949")

FILES["lint/dates.ics"] = ics([
    "BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//t//dates//KO",
    # 6: ISO date with dashes
    "BEGIN:VEVENT", "UID:d1", "DTSTAMP:20260201T000000Z", "DTSTART:2026-03-02", "SUMMARY:대시 날짜", "END:VEVENT",
    # 12: all-day DTEND equal to DTSTART (the classic exclusive-end bug)
    "BEGIN:VEVENT", "UID:d2", "DTSTAMP:20260201T000000Z", "DTSTART;VALUE=DATE:20260302",
    "DTEND;VALUE=DATE:20260302", "SUMMARY:하루짜리", "END:VEVENT",
    # 19: end before start
    "BEGIN:VEVENT", "UID:d3", "DTSTAMP:20260201T000000Z", "DTSTART:20260302T150000", "DTEND:20260302T140000",
    "SUMMARY:거꾸로", "END:VEVENT",
    # 26: date start, date-time end
    "BEGIN:VEVENT", "UID:d4", "DTSTAMP:20260201T000000Z", "DTSTART;VALUE=DATE:20260303",
    "DTEND:20260303T100000Z", "SUMMARY:섞임", "END:VEVENT",
    # 33: DTEND and DURATION
    "BEGIN:VEVENT", "UID:d5", "DTSTAMP:20260201T000000Z", "DTSTART:20260304T090000Z", "DTEND:20260304T100000Z",
    "DURATION:PT1H", "SUMMARY:둘 다", "END:VEVENT",
    # 41: February 30th, a time without seconds, a bad duration
    "BEGIN:VEVENT", "UID:d6", "DTSTAMP:20260201T000000Z", "DTSTART;VALUE=DATE:20260230", "SUMMARY:없는 날",
    "END:VEVENT",
    "BEGIN:VEVENT", "UID:d7", "DTSTAMP:20260201T000000Z", "DTSTART:20260305T0900", "SUMMARY:초 없음", "END:VEVENT",
    "BEGIN:VEVENT", "UID:d8", "DTSTAMP:20260201T000000Z", "DTSTART:20260306T090000Z", "DURATION:1H",
    "SUMMARY:기간 틀림", "END:VEVENT",
    # 60: RRULE problems: COUNT with UNTIL, UNTIL a date-time on an all-day event, no FREQ
    "BEGIN:VEVENT", "UID:d9", "DTSTAMP:20260201T000000Z", "DTSTART;VALUE=DATE:20260309",
    "RRULE:FREQ=WEEKLY;COUNT=3;UNTIL=20260401", "SUMMARY:반복1", "END:VEVENT",
    "BEGIN:VEVENT", "UID:d10", "DTSTAMP:20260201T000000Z", "DTSTART;VALUE=DATE:20260310",
    "RRULE:FREQ=WEEKLY;UNTIL=20260401T000000Z", "SUMMARY:반복2", "END:VEVENT",
    "BEGIN:VEVENT", "UID:d11", "DTSTAMP:20260201T000000Z", "DTSTART;TZID=Asia/Seoul:20260311T090000",
    "RRULE:BYDAY=MO", "SUMMARY:반복3", "END:VEVENT",
    # 81: floating times, a missing DTSTART, a missing DTSTAMP
    "BEGIN:VEVENT", "UID:d12", "DTSTART:20260312T090000", "DTEND:20260312T100000", "SUMMARY:시간대 없음", "END:VEVENT",
    "BEGIN:VEVENT", "UID:d13", "DTSTAMP:20260201T000000Z", "SUMMARY:시작 없음", "END:VEVENT",
    "END:VCALENDAR",
])

FILES["lint/structure.ics"] = b"\xef\xbb\xbf" + ics([
    "BEGIN:VCALENDAR",
    "X-WR-CALNAME:구조",
    "BEGIN:VEVENT", "UID:same", "DTSTAMP:20260201T000000Z", "DTSTART;VALUE=DATE:20260302",
    "SUMMARY:회의, 2층; 자료 준비", "END:VEVENT",
    "BEGIN:VEVENT", "UID:same", "DTSTAMP:20260201T000000Z", "DTSTART;VALUE=DATE:20260303",
    "SUMMARY:같은 UID", "END:VEVENT",
    "BEGIN:VEVENT", "DTSTAMP:20260201T000000Z", "DTSTART;TZID=Korea Time:20260304T090000",
    "SUMMARY:UID 없음\\: 시간대 이름이 이상함", "END:VEVENT",
    "BEGIN:VEVENT", "UID:x3", "DTSTAMP:20260201T000000Z", "DTSTART;TZID=Asia/Tokyo:20260305T090000",
    "DESCRIPTION:제어\x07문자", "END:VEVENT",
    "this line has no colon",
    "BEGIN:VTODO", "UID:todo1", "DTSTAMP:20260201T000000Z", "SUMMARY:할 일", "END:VTODO",
    "BEGIN:VEVENT", "UID:x4", "DTSTAMP:20260201T000000Z", "DTSTART;VALUE=DATE:20260306", "SUMMARY:끝 없음",
    "END:VCALENDAR",
    "X-AFTER:stray",
])

FILES["lint/not-calendar.ics"] = ics(["BEGIN:VCARD", "VERSION:3.0", "FN:홍길동", "TEL:010-1234-5678", "END:VCARD"])

FILES["lint/loose-events.ics"] = ics([
    "BEGIN:VEVENT", "UID:l1", "DTSTAMP:20260201T000000Z", "DTSTART;VALUE=DATE:20260302", "SUMMARY:달력 밖", "END:VEVENT",
])

FILES["lint/no-events.ics"] = ics(["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//t//empty//KO", *SEOUL, "END:VCALENDAR"])

FILES["lint/vcalendar10.ics"] = ics([
    "BEGIN:VCALENDAR", "VERSION:1.0", "PRODID:-//old phone//KO", "BEGIN:VEVENT", "UID:v1",
    "DTSTAMP:20260201T000000Z", "DTSTART:20260302T090000Z", "DTEND:20260302T100000Z", "SUMMARY:옛 형식",
    "AALARM:20260302T085000Z", "END:VEVENT", "END:VCALENDAR",
])


def main():
    out = sys.argv[1]
    for name, data in FILES.items():
        path = os.path.join(out, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(data)
    print(f"make_fixtures: wrote {len(FILES)} files under {out}")


if __name__ == "__main__":
    main()
