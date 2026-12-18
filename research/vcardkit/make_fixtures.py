#!/usr/bin/env python3
"""Writes vcardkit's fixture files (crates/vcardkit/tests/data/{export,lint}).

    python3 -I research/vcardkit/make_fixtures.py crates/vcardkit/tests/data

The export files have the shapes of what iPhone (iCloud), Google Contacts,
Samsung (Android) and Outlook export: the same properties, parameters,
groups, folding and quoted-printable habits, with made-up people. The lint
files each break the rules one way. The reviewed findings for each file are
in NAME.expected next to it (written by hand from `vcardkit check`, not by
this script).
"""
import base64
import os
import sys

CRLF = "\r\n"


def fold(line: str) -> str:
    """vCard 3.0 folding at 75 octets, between characters."""
    out, cur, limit = [], b"", 75
    for ch in line:
        b = ch.encode()
        if len(cur) + len(b) > limit:
            out.append(cur)
            cur, limit = b"", 74
        cur += b
    out.append(cur)
    return "\r\n ".join(x.decode() for x in out) + CRLF


def fold_bytes_at(line: bytes, width: int = 75) -> bytes:
    """Folding at exactly `width` octets, cutting characters (the bug)."""
    parts = [line[:width]]
    rest = line[width:]
    while rest:
        parts.append(rest[: width - 1])
        rest = rest[width - 1:]
    return b"\r\n ".join(parts) + b"\r\n"


def android_qp(text: str) -> str:
    """Android's VCardBuilder.encodeQuotedPrintable: every octet as =XX, a
    soft line break once 67 encoded octets are on the line (a character's
    octets may be split)."""
    out, count = [], 0
    for b in text.replace("\n", "\r\n").encode():
        out.append("=%02X" % b)
        count += 3
        if count >= 67:
            out.append("=\r\n")
            count = 0
    s = "".join(out)
    return s[:-3] if s.endswith("=\r\n") else s


def android_prop(name: str, *parts: str) -> str:
    if all(p.isascii() for p in parts):
        return f"{name}:{';'.join(parts)}" + CRLF
    return f"{name};CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:" + ";".join(android_qp(p) for p in parts) + CRLF


# A 1x1 JPEG.
JPEG = base64.b64decode(
    "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4nICIsIxwcKDcpLDAxNDQ0Hyc5"
    "PTgyPC4zNDL/wAALCAABAAEBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAACf/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AKp//2Q=="
)
B64 = base64.b64encode(JPEG).decode()


def apple() -> str:
    note = "학부모 상담은 화요일\\, 목요일 오후 3시~5시에 합니다.\\n교무실 내선 123. 급한 일은 문자로 남겨 주세요."
    s = ""
    s += "BEGIN:VCARD" + CRLF + "VERSION:3.0" + CRLF + "PRODID:-//Apple Inc.//iPhone OS 18.2//EN" + CRLF
    s += "N:홍;길동;;;" + CRLF + "FN:홍길동" + CRLF + "ORG:가람초등학교;교무부;" + CRLF + "TITLE:교사" + CRLF
    s += "EMAIL;type=INTERNET;type=WORK;type=pref:gildong.hong@garam.es.kr" + CRLF
    s += "item1.TEL;type=pref:010-1234-5678" + CRLF + "item1.X-ABLabel:학교" + CRLF
    s += "TEL;type=CELL;type=VOICE:010-2345-6789" + CRLF
    s += "TEL;type=WORK;type=VOICE:02-123-4567" + CRLF
    s += fold("item2.ADR;type=WORK;type=pref:;;세종대로 110;중구;서울특별시;04524;대한민국")
    s += "item2.X-ABADR:kr" + CRLF
    s += fold("NOTE:" + note)
    s += "BDAY;X-APPLE-OMIT-YEAR=1604:1604-05-15" + CRLF
    s += "item3.URL;type=pref:https://garam.es.kr" + CRLF + "item3.X-ABLabel:_$!<HomePage>!$_" + CRLF
    s += "CATEGORIES:학교,동료" + CRLF
    s += fold("PHOTO;ENCODING=b;TYPE=JPEG:" + B64)
    s += "X-ABUID:5D3B4C2A-1F0E-4D8C-9B7A-6E5F4D3C2B1A:ABPerson" + CRLF + "END:VCARD" + CRLF
    s += "BEGIN:VCARD" + CRLF + "VERSION:3.0" + CRLF + "PRODID:-//Apple Inc.//iPhone OS 18.2//EN" + CRLF
    s += "N:남궁;민수;;;" + CRLF + "FN:남궁민수" + CRLF + "NICKNAME:하늘이 아빠" + CRLF
    s += "TEL;type=CELL;type=VOICE;type=pref:+82 10-9876-5432" + CRLF
    s += "EMAIL;type=INTERNET;type=HOME;type=pref:minsu.namgung@example.com" + CRLF
    s += "item2.EMAIL;type=INTERNET:minsu@example.org" + CRLF + "item2.X-ABLabel:_$!<Other>!$_" + CRLF
    s += "item1.X-ABRELATEDNAMES;type=pref:남궁하늘" + CRLF + "item1.X-ABLabel:_$!<Child>!$_" + CRLF
    s += "CATEGORIES:학부모" + CRLF + "END:VCARD" + CRLF
    s += "BEGIN:VCARD" + CRLF + "VERSION:3.0" + CRLF + "PRODID:-//Apple Inc.//iPhone OS 18.2//EN" + CRLF
    s += "N:;;;;" + CRLF + "FN:가람초등학교 행정실" + CRLF + "ORG:가람초등학교;행정실" + CRLF
    s += "TEL;type=WORK;type=VOICE;type=pref:02-987-6543" + CRLF
    s += "TEL;type=WORK;type=FAX:02-987-6544" + CRLF + "X-ABShowAs:COMPANY" + CRLF + "END:VCARD" + CRLF
    return s


def google() -> str:
    s = ""
    s += "BEGIN:VCARD" + CRLF + "VERSION:3.0" + CRLF + "FN:김민지" + CRLF + "N:김;민지;;;" + CRLF
    s += "EMAIL;TYPE=INTERNET;TYPE=HOME:minji.kim@example.com" + CRLF
    s += "TEL;TYPE=CELL:010-3456-7890" + CRLF + "item1.TEL:031-123-4567" + CRLF + "item1.X-ABLabel:학원" + CRLF
    s += fold("ADR;TYPE=HOME:;;판교역로 235 에이치스퀘어 N동 8층;성남시 분당구;경기도;13494;대한민국")
    s += "ORG:나래중학교" + CRLF + "TITLE:2학년 3반 담임" + CRLF + "BDAY:1985-11-03" + CRLF
    s += fold("NOTE:방과후 수업 담당. 연락은 오후 4시 이후에. 수요일은 회의가 있어서 통화가 어려워요.")
    s += "CATEGORIES:myContacts,학교" + CRLF + "END:VCARD" + CRLF
    s += "BEGIN:VCARD" + CRLF + "VERSION:3.0" + CRLF + "FN:이서준" + CRLF + "N:이;서준;;;" + CRLF
    s += "TEL;TYPE=CELL:010-4567-8901" + CRLF
    s += "item1.EMAIL;TYPE=INTERNET:seojun.lee@example.org" + CRLF + "item1.X-ABLabel:회사" + CRLF
    s += "CATEGORIES:myContacts,starred" + CRLF + "END:VCARD" + CRLF
    s += "BEGIN:VCARD" + CRLF + "VERSION:3.0" + CRLF + "FN:John Smith" + CRLF + "N:Smith;John;;;" + CRLF
    s += "TEL;TYPE=CELL:+1 202-555-0123" + CRLF + "EMAIL;TYPE=INTERNET;TYPE=WORK:john.smith@example.com" + CRLF
    s += "ORG:Example Corp." + CRLF + "CATEGORIES:myContacts" + CRLF + "END:VCARD" + CRLF
    return s


def samsung() -> str:
    note = "3학년 2반 박서연 학생 어머니.\n상담 가능 시간: 평일 저녁 7시 이후, 주말은 오전만 가능하다고 하셨음."
    s = ""
    s += "BEGIN:VCARD" + CRLF + "VERSION:2.1" + CRLF
    s += android_prop("N", "박", "지우", "", "", "")
    s += android_prop("FN", "박지우")
    s += "TEL;CELL;PREF:010-5678-9012" + CRLF + "TEL;HOME:051-123-4567" + CRLF
    s += "EMAIL;HOME:jiwoo.park@example.com" + CRLF
    s += android_prop("ORG", "다솜고등학교")
    s += android_prop("TITLE", "교감")
    s += android_prop("NOTE", note)
    s += android_prop("X-ANDROID-CUSTOM", "vnd.android.cursor.item/nickname", "지우", "1", "", "", "", "", "", "", "", "", "", "", "", "", "")
    s += "PHOTO;ENCODING=BASE64;JPEG:" + B64[:72] + CRLF
    rest = B64[72:]
    while rest:
        s += " " + rest[:72] + CRLF
        rest = rest[72:]
    s += CRLF + "END:VCARD" + CRLF
    s += "BEGIN:VCARD" + CRLF + "VERSION:2.1" + CRLF
    s += android_prop("N", "정", "하늘", "", "", "")
    s += android_prop("FN", "정하늘")
    s += "TEL;CELL:010-6789-0123" + CRLF + "TEL;WORK:070-1234-5678" + CRLF + "END:VCARD" + CRLF
    s += "BEGIN:VCARD" + CRLF + "VERSION:2.1" + CRLF
    s += android_prop("N", "", "우리은행 고객센터", "", "", "")
    s += android_prop("FN", "우리은행 고객센터")
    s += "TEL;WORK:1588-5000" + CRLF + "END:VCARD" + CRLF
    return s


def outlook() -> str:
    s = ""
    s += "BEGIN:VCARD" + CRLF + "VERSION:2.1" + CRLF
    s += "N;LANGUAGE=ko;CHARSET=utf-8:최;영희" + CRLF + "FN;CHARSET=utf-8:최영희" + CRLF
    s += "ORG;CHARSET=utf-8:한빛상사;영업부" + CRLF + "TITLE;CHARSET=utf-8:과장" + CRLF
    s += "TEL;WORK;VOICE:02-555-1234" + CRLF + "TEL;CELL;VOICE:010-7890-1234" + CRLF
    s += "TEL;WORK;FAX:02-555-1235" + CRLF
    s += "ADR;WORK;PREF;CHARSET=utf-8:;;테헤란로 152;강남구;서울특별시;06236;대한민국" + CRLF
    s += ("LABEL;WORK;PREF;ENCODING=QUOTED-PRINTABLE;CHARSET=utf-8:" + "".join("=%02X" % b for b in "테헤란로 152".encode())
          + "=0D=0A=" + CRLF + "".join("=%02X" % b for b in "강남구, 서울특별시 06236".encode()) + CRLF)
    s += "URL;WORK:https://www.hanbit.example" + CRLF
    s += "EMAIL;PREF;INTERNET:younghee.choi@hanbit.example" + CRLF
    s += "REV:20260105T020304Z" + CRLF + "END:VCARD" + CRLF
    return s


def lint_files() -> dict:
    f = {}
    # Korean Outlook: CP949 octets, CHARSET=ks_c_5601-1987.
    cp = lambda t: t.encode("cp949")
    f["outlook-cp949.vcf"] = (
        b"BEGIN:VCARD\r\nVERSION:2.1\r\nN;LANGUAGE=ko;CHARSET=ks_c_5601-1987:" + cp("최;영희") + b"\r\n"
        + b"FN;CHARSET=ks_c_5601-1987:" + cp("최영희") + b"\r\nORG;CHARSET=ks_c_5601-1987:" + cp("한빛상사;영업부")
        + b"\r\nTEL;WORK;VOICE:02-555-1234\r\nTEL;CELL;VOICE:010-7890-1234\r\n"
        + b"LABEL;WORK;PREF;ENCODING=QUOTED-PRINTABLE;CHARSET=ks_c_5601-1987:"
        + "".join("=%02X" % b for b in cp("테헤란로 152")).encode() + b"\r\n"
        + b"EMAIL;PREF;INTERNET:younghee.choi@hanbit.example\r\nEND:VCARD\r\n"
    )
    # A 3.0 file saved in CP949 by a spreadsheet macro.
    f["not-utf8.vcf"] = (
        b"BEGIN:VCARD\r\nVERSION:3.0\r\nN:" + cp("김;철수;;;") + b"\r\nFN:" + cp("김철수") + b"\r\n"
        + b"TEL;TYPE=CELL:010-1111-2222\r\nNOTE:" + cp("1반 학부모") + b"\r\nEND:VCARD\r\n"
    )
    # Folded at exactly 75 octets: Hangul syllables cut in two.
    note = "NOTE:" + "학부모 총회 안내: 3월 9일 오후 3시 본관 3층 시청각실에서 열립니다. 참석 여부를 알려 주세요."
    f["split-utf8.vcf"] = (
        b"BEGIN:VCARD\r\nVERSION:3.0\r\nN:\xec\x9d\xb4;\xec\x88\x98\xec\x95\x84;;;\r\nFN:" + "이수아".encode() + b"\r\n"
        + b"TEL;TYPE=CELL:010-3333-4444\r\n" + fold_bytes_at(note.encode()) + b"END:VCARD\r\n"
    )
    # Card structure: lines before the first card, a card without END, a
    # garbled line, VERSION missing or wrong, END without BEGIN.
    f["structure.vcf"] = (
        "연락처 내보내기 2026-01-05\r\n"
        "BEGIN:VCARD\r\nVERSION:3.0\r\nN:박;민준;;;\r\nFN:박민준\r\nTEL;TYPE=CELL:010-1212-3434\r\n"
        "BEGIN:VCARD\r\nN:오;지민;;;\r\nFN:오지민\r\nTEL;TYPE=CELL:010-5656-7878\r\n이 줄은 형식이 틀렸어요\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:3.1\r\nN:한;유진;;;\r\nFN:한유진\r\nEND:VCARD\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:3.0\r\nN:윤;서아;;;\r\nFN:윤서아\r\nTEL;TYPE=CELL:010-9090-8080\r\n"
    ).encode()
    f["not-vcard.vcf"] = (
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//x//y//KO\r\nBEGIN:VEVENT\r\nSUMMARY:학부모 총회\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    ).encode()
    f["empty.vcf"] = b""
    # Names: none at all, FN or N missing, an empty card.
    f["names.vcf"] = (
        "BEGIN:VCARD\r\nVERSION:3.0\r\nTEL;TYPE=CELL:010-2468-1357\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:3.0\r\nN:강;도윤;;;\r\nTEL;TYPE=CELL:010-1357-2468\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:신예린\r\nTEL;TYPE=CELL:010-9753-8642\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:조하준\r\nTEL;TYPE=cell:010-8642-9753\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:3.0\r\nN:;;;;\r\nFN:\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:2.1\r\nN:;;;;\r\nEMAIL;INTERNET:someone@example.com\r\nEND:VCARD\r\n"
    ).encode()
    # Numbers people type that a phone cannot call, and the same mobile
    # number in two contacts.
    f["phones.vcf"] = (
        "BEGIN:VCARD\r\nVERSION:3.0\r\nN:임;채원;;;\r\nFN:임채원\r\n"
        "TEL;TYPE=CELL:010-1234-567\r\nTEL;TYPE=HOME:123-4567\r\nTEL;TYPE=WORK:모름\r\n"
        "TEL;TYPE=CELL:010-1234-5678\r\nTEL;TYPE=WORK:099-123-4567\r\nTEL;TYPE=CELL:001-1-202-555-0123\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:3.0\r\nN:임;채원;;;\r\nFN:임채원(2)\r\nTEL;TYPE=CELL:+82 10 1234 5678\r\n"
        "TEL;TYPE=WORK:02-123-4567 내선 12\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:3.0\r\nN:문;지호;;;\r\nFN:문지호\r\nTEL;TYPE=CELL:01098765432\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:3.0\r\nN:문;지호;;;\r\nFN:문지호\r\nTEL;TYPE=CELL:010.9876.5432\r\nEND:VCARD\r\n"
    ).encode()
    # vCard 2.1 problems: Korean without CHARSET, bad quoted-printable, a
    # soft line break inside a character.
    f["v21.vcf"] = (
        "BEGIN:VCARD\r\nVERSION:2.1\r\nN:송;지아;;;\r\nFN:송지아\r\nTEL;CELL:010-4321-8765\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:2.1\r\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=EB=B0=B0;=EC=9C=A4=EC=84=9C;;;\r\n"
        "FN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=EB=B0=B0=EC=9C=A4=EC=84=9C\r\n"
        "NOTE;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=EC=B2=AB =ZZ=EC=A4=84\r\n"
        "TEL;CELL:010-2222-3333\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:2.1\r\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=EB=B0=B1;=EB=8B=A4=\r\n=EC=9D=80;;;\r\n"
        "FN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=EB=B0=B1=EB=8B=A4=EC=\r\n=9D=80\r\n"
        "TEL;CELL:010-4444-5555\r\nNOTE;ENCODING=QUOTED-PRINTABLE:first line=0D=0Asecond line=\r\nEND:VCARD\r\n"
    ).encode()
    # A 3.0 file written the 2.1 way and other slips: quoted-printable,
    # bare TYPE values, an escape the standard has not, a raw comma, a
    # control character, a date phones cannot read, a broken address.
    f["v30-slips.vcf"] = (
        "BEGIN:VCARD\r\nVERSION:3.0\r\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=EC=9C=A0;=EB=82=98=EC=9D=80;;;\r\n"
        "FN:유나은\r\nTEL;CELL:010-6543-2109\r\nURL:http\\://blog.example.com\r\n"
        "NOTE:학원 차량 기사님, 오후 2시 출발\r\nTITLE:기사\x01님\r\nBDAY:1990.05.15\r\n"
        "EMAIL;TYPE=INTERNET:nae un@example.com\r\nEND:VCARD\r\n"
    ).encode()
    # Layout: a byte order mark, LF line ends, a line over 75 octets.
    f["layout.vcf"] = (
        "﻿BEGIN:VCARD\nVERSION:3.0\nN:배;수빈;;;\nFN:배수빈\nTEL;TYPE=CELL:010-7777-8888\n"
        "NOTE:" + "수빈이는 알레르기가 있어서 견과류를 먹지 않아요. 체험학습 때 꼭 확인해 주세요." + "\nEND:VCARD\n"
    ).encode()
    # UTF-16 with a byte order mark, as old macOS Address Book exported
    # vCards and as Notepad saves "유니코드" (here big-endian, as the Mac did).
    f["utf16.vcf"] = b"\xfe\xff" + (
        "BEGIN:VCARD\r\nVERSION:3.0\r\nN:송;하은;;;\r\nFN:송하은\r\nORG:다솜피아노학원;\r\n"
        "TEL;type=CELL;type=VOICE;type=pref:010-2468-1357\r\nEND:VCARD\r\n"
        "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Kim;Jisoo;;;\r\nFN:Jisoo Kim\r\n"
        "EMAIL;type=INTERNET;type=HOME:jisoo.kim@example.com\r\nEND:VCARD\r\n"
    ).encode("utf-16-be")
    return f


def main():
    root = sys.argv[1] if len(sys.argv) > 1 else "crates/vcardkit/tests/data"
    exp = os.path.join(root, "export")
    lint = os.path.join(root, "lint")
    os.makedirs(exp, exist_ok=True)
    os.makedirs(lint, exist_ok=True)
    for name, text in [("apple.vcf", apple()), ("google.vcf", google()), ("samsung.vcf", samsung()),
                       ("outlook.vcf", outlook())]:
        with open(os.path.join(exp, name), "wb") as fh:
            fh.write(text.encode())
    for name, data in lint_files().items():
        with open(os.path.join(lint, name), "wb") as fh:
            fh.write(data)


if __name__ == "__main__":
    main()
