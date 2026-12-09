#!/usr/bin/env python3
"""Independent reader of KakaoTalk exports (Python `re` + `csv`), used by
`make verify-full` of crates/kakaolog as an oracle for the Rust reader.

It writes the same table as `kakaolog --tsv` without the doubt column
(line, last, date, time, sender, kind, text). It is written from SPEC.md, not
from the Rust code: regular expressions per format, the same rules for
continuation lines, day dividers that do not move forward, PC system lines,
trailing blank lines and placeholders.

usage: oracle.py FILE  (prints the table)
"""
import csv
import io
import re
import sys

SP = r"[ \u00a0\u202f]"
MON = "January|February|March|April|May|June|July|August|September|October|November|December"
ABB = "Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec"
WKO = "[월화수목금토일]요일"
WEN = "Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday"
Y = r"(?P<y>\d{4})(?!\d)"
MO = r"(?P<mo>1[0-2]|0?[1-9])(?!\d)"
D = r"(?P<d>3[01]|[12]\d|0?[1-9])(?!\d)"
AK = r"(?P<ap>오전|오후)"
AE = r"(?P<ap>[AaPp][Mm])"
H12 = r"(?P<h>1[0-2]|0?[1-9])(?!\d)"
H24 = r"(?P<h>2[0-3]|[01]?\d)(?!\d)"
MI = r"(?P<mi>[0-5]\d)(?!\d)"
SEC = r"(?::(?P<s>[0-5]\d)(?!\d))?"
NAME = r"(?P<name>.+?)"
TEXT = r"(?: (?P<text>.*))?"

def rx(*alts):
    return [re.compile("^" + a + "$", re.S) for a in alts]

DAY_KO = rf"{Y}년 {MO}월 {D}일 {WKO}"
DAY_KO_DOTS = rf"{Y}\. {MO}\. {D}\. {WKO}"
DAY_EN = rf"(?:{WEN}), (?P<mon>{MON}){SP}{D}, {Y}"
DASH = r"-{3,}"

FORMATS = {
    "pc-ko": dict(
        msg=rx(rf"\[{NAME}\] \[{AK}{SP}{H12}:{MI}\]{TEXT}"),
        sys=[],
        day=rx(rf"{DASH}{SP}{Y}년 {MO}월 {D}일 {WKO}{SP}{DASH}")),
    "pc-en": dict(
        msg=rx(rf"\[{NAME}\] \[{H12}:{MI}{SP}{AE}\]{TEXT}"),
        sys=[],
        day=rx(rf"{DASH}{SP}(?:{WEN}), (?P<mon>{MON}){SP}{D}, {Y}{SP}{DASH}")),
    "android-ko": dict(
        msg=rx(rf"{Y}년 {MO}월 {D}일 {AK}{SP}{H12}:{MI}, {NAME} :{TEXT}"),
        sys=rx(rf"{Y}년 {MO}월 {D}일 {AK}{SP}{H12}:{MI}, (?P<text>.*)"),
        day=rx(DAY_KO)),
    "android-en": dict(
        msg=rx(rf"(?P<mon>{MON}){SP}{D}, {Y}, {H12}:{MI}{SP}{AE}, {NAME} :{TEXT}"),
        sys=rx(rf"(?P<mon>{MON}){SP}{D}, {Y}, {H12}:{MI}{SP}{AE}, (?P<text>.*)"),
        day=rx(DAY_EN)),
    "ios-ko": dict(
        msg=rx(rf"{Y}\. {MO}\. {D}\. {AK}{SP}{H12}:{MI}{SEC}, {NAME} :{TEXT}",
               rf"{Y}\. {MO}\. {D}\. {H24}:{MI}{SEC}, {NAME} :{TEXT}"),
        sys=rx(rf"{Y}\. {MO}\. {D}\. {AK}{SP}{H12}:{MI}{SEC}: (?P<text>.*)",
               rf"{Y}\. {MO}\. {D}\. {H24}:{MI}{SEC}: (?P<text>.*)",
               rf"{Y}\. {MO}\. {D}\. {AK}{SP}{H12}:{MI}{SEC}, (?P<text>.*)",
               rf"{Y}\. {MO}\. {D}\. {H24}:{MI}{SEC}, (?P<text>.*)"),
        day=rx(DAY_KO, DAY_KO_DOTS)),
    "ios-en": dict(
        msg=rx(rf"(?P<abb>{ABB}){SP}{D}, {Y} at {H12}:{MI}{SP}{AE}, {NAME} :{TEXT}",
               rf"(?P<abb>{ABB}){SP}{D}, {Y}{SP}{H24}:{MI}, {NAME} :{TEXT}"),
        sys=rx(rf"(?P<abb>{ABB}){SP}{D}, {Y} at {H12}:{MI}{SP}{AE}: (?P<text>.*)",
               rf"(?P<abb>{ABB}){SP}{D}, {Y}{SP}{H24}:{MI}: (?P<text>.*)",
               rf"(?P<abb>{ABB}){SP}{D}, {Y} at {H12}:{MI}{SP}{AE}, (?P<text>.*)",
               rf"(?P<abb>{ABB}){SP}{D}, {Y}{SP}{H24}:{MI}, (?P<text>.*)"),
        day=rx(DAY_EN)),
    "mobile-ko-dash": dict(
        msg=rx(rf"{Y}-(?P<mo>1[0-2]|0[1-9])-(?P<d>3[01]|[12]\d|0[1-9]){SP}{AK}{SP}{H12}:{MI}, {NAME} :{TEXT}"),
        sys=rx(rf"{Y}-(?P<mo>1[0-2]|0[1-9])-(?P<d>3[01]|[12]\d|0[1-9]){SP}{AK}{SP}{H12}:{MI}, (?P<text>.*)"),
        day=rx(DAY_KO)),
}
ORDER = ["pc-ko", "pc-en", "android-ko", "android-en", "ios-ko", "ios-en", "mobile-ko-dash"]
CSV_DATES = rx(
    rf"{Y}-(?P<mo>1[0-2]|0[1-9])-(?P<d>3[01]|[12]\d|0[1-9]){SP}{H24}:{MI}{SEC}",
    rf"{Y}-(?P<mo>1[0-2]|0[1-9])-(?P<d>3[01]|[12]\d|0[1-9]){SP}{AK}{SP}{H12}:{MI}{SEC}",
    rf"{Y}\. {MO}\. {D}\. {AK}{SP}{H12}:{MI}{SEC}",
    rf"{Y}\. {MO}\. {D}\. {H24}:{MI}{SEC}")

EXACT = {"사진": "photo", "<사진 읽지 않음>": "photo", "Photo": "photo", "Photos": "photo",
         "동영상": "video", "<동영상 읽지 않음>": "video", "Video": "video",
         "음성메시지": "voice", "음성 메시지": "voice", "Voice Message": "voice",
         "이모티콘": "emoticon", "(이모티콘)": "emoticon", "Emoticon": "emoticon", "Emoticons": "emoticon",
         "삭제된 메시지입니다.": "deleted", "메시지가 삭제되었습니다.": "deleted",
         "This message was deleted.": "deleted", "The message has been deleted.": "deleted"}
SYS_SUFFIX = ["님이 들어왔습니다.", "님이 나갔습니다.", "님을 내보냈습니다.", "님을 초대했습니다.",
              "님이 퇴장하셨습니다.", "메시지를 가렸습니다.", " joined this chatroom.", " left this chatroom."]


def kind_of(t):
    if "\n" in t:
        return "text"
    if t in EXACT:
        return EXACT[t]
    if (t.startswith("파일: ") or t.startswith("File: ")) and len(t.encode()) > 6:
        return "file"
    if re.fullmatch(r"사진 \d+장", t) or re.fullmatch(r"\d+ photos", t):
        return "photo"
    return "text"


def caps(m):
    g = m.groupdict()
    if g.get("mon"):
        mo = MON.split("|").index(g["mon"]) + 1
    elif g.get("abb"):
        mo = ABB.split("|").index(g["abb"]) + 1
    else:
        mo = int(g["mo"]) if g.get("mo") else 0
    y = int(g["y"]) if g.get("y") else None
    d = int(g["d"]) if g.get("d") else 0
    h = int(g["h"]) if g.get("h") else 0
    ap = g.get("ap")
    if ap:
        h = h % 12 + (12 if ap in ("오후", "PM", "pm", "Pm", "pM") else 0)
    mi = int(g["mi"]) if g.get("mi") else 0
    s = int(g["s"]) if g.get("s") else None
    return y, mo, d, h, mi, s, g.get("name"), g.get("text") or ""


def first(pats, line):
    for p in pats:
        m = p.match(line)
        if m:
            return m
    return None


def lines_of(text):
    sep = "\r" if "\n" not in text and "\r" in text else "\n"
    if not text:
        return []
    body = text[:-1] if text.endswith(sep) else text
    out = body.split(sep)
    if sep == "\n":
        out = [l[:-1] if l.endswith("\r") else l for l in out]
    return out


def title(line):
    for suf in (" 님과 카카오톡 대화", "님과 카카오톡 대화", "과 카카오톡 대화"):
        if line.endswith(suf) and len(line) > len(suf):
            return line[: -len(suf)]
    for pre in ("KakaoTalk Chats with ", "Chat with "):
        if line.startswith(pre) and len(line) > len(pre):
            return line[len(pre):]
    return None


def saved(line):
    for pre in ("저장한 날짜 : ", "저장한 날짜: ", "저장한 날짜 :", "Date Saved : ", "Date Saved: ", "Date Saved :"):
        if line.startswith(pre):
            return line[len(pre):]
    return None


def detect(text):
    head = text.split("\n", 1)[0].rstrip("\r")
    if [c.strip().strip('"').lower() for c in head.split(",")] == ["date", "user", "message"]:
        return "csv"
    ls = lines_of(text)[:4000]
    best, fmt = 0, "unknown"
    for f in ORDER:
        sp = FORMATS[f]
        n = sum(1 for l in ls if first(sp["msg"] + sp["sys"] + sp["day"], l))
        if n > best:
            best, fmt = n, f
    return fmt


def read_txt(text, fmt):
    sp = FORMATS[fmt]
    dated = not fmt.startswith("pc-")
    msgs, unparsed = [], []
    room = sv = None
    seen_content = False
    cur = None
    ls = lines_of(text)
    for no, line in enumerate(ls, 1):
        if not msgs:
            if not line.strip():
                continue
            if not seen_content and room is None and sv is None and title(line) is not None:
                room = title(line)
                continue
            if not seen_content and sv is None and saved(line) is not None:
                sv = saved(line)
                continue
        m = first(sp["day"], line)
        if m:
            y, mo, d, *_ = caps(m)
            if cur is None or (y, mo, d) > cur:
                cur = (y, mo, d)
                seen_content = True
                continue
            if msgs:
                msgs[-1]["text"] += "\n" + line
                msgs[-1]["last"] = no
            elif line.strip():
                unparsed.append(no)
            continue
        m = first(sp["msg"], line)
        system = False
        if not m:
            m = first(sp["sys"], line)
            system = True
        if m:
            y, mo, d, h, mi, s, name, t = caps(m)
            date = (y, mo, d) if y is not None else (cur or (0, 0, 0))
            msgs.append(dict(line=no, last=no, at=(*date, h, mi), sec=s, timed=True,
                             sender="" if system else name, kind="system" if system else None, text=t))
            seen_content = True
            continue
        if not dated and any(line.endswith(x) and len(line) > len(x) for x in SYS_SUFFIX):
            day = cur or (0, 0, 0)
            at = msgs[-1]["at"] if msgs and msgs[-1]["at"][:3] == day else (*day, 0, 0)
            msgs.append(dict(line=no, last=no, at=at, sec=None, timed=False, sender="", kind="system", text=line))
            seen_content = True
            continue
        if msgs:
            msgs[-1]["text"] += "\n" + line
            msgs[-1]["last"] = no
        elif line.strip():
            unparsed.append(no)
        seen_content = True
    for m in msgs:
        while m["text"].endswith("\n"):
            m["text"] = m["text"][:-1]
            m["last"] -= 1
        if m["kind"] is None:
            m["kind"] = kind_of(m["text"])
    return dict(format=fmt, room=room, saved=sv, msgs=msgs, unparsed=unparsed, lines=len(ls))


def read_csv(text):
    nlines = len(lines_of(text))
    msgs, unparsed = [], []
    # csv module with newline-preserving reader; track physical lines ourselves
    rows = list(csv.reader(io.StringIO(text, newline="")))
    # physical line numbers: re-scan quotes
    starts, ends = [], []
    line, i, n = 1, 0, len(text)
    while i < n:
        starts.append(line)
        q = False
        while i < n:
            c = text[i]
            if c == '"':
                q = not q
            elif c == "\n":
                if not q:
                    break
                line += 1
            i += 1
        ends.append(line)
        if i < n:
            i += 1
            line += 1
    for k, row in enumerate(rows):
        f0, l0 = starts[k], min(ends[k], nlines) if k < len(ends) else nlines
        if k == 0 and [c.strip().strip('"').lower() for c in row] == ["date", "user", "message"]:
            continue
        if len(row) <= 1 and (not row or not row[0].strip()):
            continue
        if len(row) < 3:
            unparsed.extend(range(f0, l0 + 1))
            continue
        row = [c.replace("\r\n", "\n") for c in row]
        date, user = row[0].strip(), row[1]
        message = row[2] if len(row) == 3 else ",".join(row[2:])
        if not date:
            prev = msgs[-1] if msgs else None
            kind = kind_of(message)
            if kind == "text" and not user.strip():
                kind = "system"
            msgs.append(dict(line=f0, last=l0, at=prev["at"] if prev else (0, 0, 0, 0, 0),
                             sec=prev["sec"] if prev else None, timed=False, sender=user, kind=kind, text=message))
            continue
        m = first(CSV_DATES, date)
        if not m:
            unparsed.extend(range(f0, l0 + 1))
            continue
        y, mo, d, h, mi, s, _, _ = caps(m)
        msgs.append(dict(line=f0, last=l0, at=(y, mo, d, h, mi), sec=s, timed=True, sender=user,
                         kind=kind_of(message), text=message))
    return dict(format="csv", room=None, saved=None, msgs=msgs, unparsed=unparsed, lines=nlines)


def esc(s):
    return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "\\r")


def main():
    data = open(sys.argv[1], "rb").read()
    if data.startswith(b"\xef\xbb\xbf"):
        text = data[3:].decode("utf-8", "replace")
    elif data.startswith(b"\xff\xfe"):
        text = data[2:].decode("utf-16-le", "replace")
    elif data.startswith(b"\xfe\xff"):
        text = data[2:].decode("utf-16-be", "replace")
    else:
        text = data.decode("utf-8", "replace")
    if text.startswith("\ufeff"):
        text = text[1:]
    fmt = detect(text)
    chat = read_csv(text) if fmt == "csv" else read_txt(text, fmt) if fmt != "unknown" else None
    out = sys.stdout
    if chat is None:
        out.write("# format: unknown\n")
        return
    out.write(f"# format: {chat['format']}\n# room: {esc(chat['room'] or '')}\n# saved: {esc(chat['saved'] or '')}\n")
    out.write("# unparsed:" + "".join(f" {u}" for u in chat["unparsed"]) + "\n")
    out.write("line\tlast\tdate\ttime\tsender\tkind\ttext\n")
    for m in chat["msgs"]:
        y, mo, d, h, mi = m["at"]
        t = ("" if m["timed"] else "~") + f"{h:02d}:{mi:02d}" + (f":{m['sec']:02d}" if m["sec"] is not None else "")
        out.write(f"{m['line']}\t{m['last']}\t{y:04d}-{mo:02d}-{d:02d}\t{t}\t{esc(m['sender'])}\t{m['kind']}\t{esc(m['text'])}\n")


if __name__ == "__main__":
    main()
