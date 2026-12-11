#!/usr/bin/env python3
"""Python's icalendar as an independent reader (and writer) for icskit.

    oracle.py read FILE...            one line per event, as icskit's tests print them
    oracle.py write DIR N SEED        N calendars written by icalendar with random
                                      Korean text, times and rules

Each event line is tab-separated: file name, UID, SUMMARY, LOCATION,
DESCRIPTION, DTSTART, its TZID, DTEND, its TZID, DURATION in seconds, the
RRULE parts sorted, then each category. Text fields escape backslash, tab, CR
and LF; a missing value is empty. Dates are 2026-03-02, times
2026-03-02T09:00:00 (Z for UTC). crates/icskit/tests/oracle.rs prints the same
lines from icskit::read, and research/icskit/compare.sh diffs the two.

Pinned in requirements.txt (icalendar 7.3.3 on Python 3.13).
"""
import datetime
import os
import random
import sys
import zoneinfo

import icalendar


def esc(s: str) -> str:
    return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\r", "\\r").replace("\n", "\\n")


def text(ev, name: str) -> str:
    v = ev.get(name)
    if v is None:
        return ""
    if isinstance(v, list):
        v = v[0]
    return esc(str(v))


def when(ev, name: str):
    prop = ev.get(name)
    if prop is None:
        return "", ""
    v = prop.dt
    tz = prop.params.get("TZID", "")
    if isinstance(v, datetime.datetime):
        s = f"{v.year:04d}-{v.month:02d}-{v.day:02d}T{v.hour:02d}:{v.minute:02d}:{v.second:02d}"
        if v.tzinfo is not None and not tz:
            s += "Z"
        return s, tz
    return f"{v.year:04d}-{v.month:02d}-{v.day:02d}", ""


def rrule(ev) -> str:
    r = ev.get("rrule")
    if r is None:
        return ""
    if isinstance(r, list):
        r = r[0]
    parts = [p for p in r.to_ical().decode().split(";") if p]
    return ";".join(sorted(p.upper() for p in parts))


def categories(ev):
    c = ev.get("categories")
    if c is None:
        return []
    items = c if isinstance(c, list) else [c]
    return [esc(str(x)) for cat in items for x in cat.cats]


def read(paths):
    for path in paths:
        with open(path, "rb") as f:
            data = f.read()
        name = os.path.basename(path)
        for cal in icalendar.Calendar.from_ical(data, multiple=True):
            for ev in cal.walk("VEVENT"):
                s, stz = when(ev, "dtstart")
                e, etz = when(ev, "dtend")
                d = ev.get("duration")
                dur = "" if d is None else str(int(d.dt.total_seconds()))
                uid = ev.get("uid")
                row = [name, "" if uid is None else esc(str(uid)), text(ev, "summary"), text(ev, "location"),
                       text(ev, "description"), s, stz, e, etz, dur, rrule(ev)] + categories(ev)
                print("\t".join(row))


# Text that breaks careless writers: Hangul (3 octets), NFD jamo, emoji
# (4 octets), escapes, line breaks, quotes.
PIECES = ["가", "한", "글", "똠", "뷁", "학부모 총회", "본관 3층", "회의", "\u1112\u1161\u11ab", "😀", "🎄", "é",
          "a", "Z", "0", " ", ",", ";", "\\", ":", "\"", "\n", "(", ")", "~", "·", "–", "∑"]


def rand_text(rng: random.Random, n: int) -> str:
    s = "".join(rng.choice(PIECES) for _ in range(n)).strip()
    return s.replace("\n", " \n") or "제목"


def write(out_dir: str, n: int, seed: int):
    rng = random.Random(seed)
    seoul = zoneinfo.ZoneInfo("Asia/Seoul")
    os.makedirs(out_dir, exist_ok=True)
    for i in range(n):
        cal = icalendar.Calendar()
        cal.add("prodid", "-//python icalendar//oracle//KO")
        cal.add("version", "2.0")
        for j in range(rng.randint(1, 4)):
            ev = icalendar.Event()
            ev.add("uid", f"py-{seed}-{i}-{j}")
            ev.add("dtstamp", datetime.datetime(2026, 12, 1, 0, 0, 0, tzinfo=datetime.timezone.utc))
            day = datetime.date(2026, 1, 1) + datetime.timedelta(days=rng.randint(0, 700))
            kind = rng.randint(0, 3)
            if kind == 0:
                ev.add("dtstart", day)
                ev.add("dtend", day + datetime.timedelta(days=rng.randint(1, 5)))
            else:
                start = datetime.datetime(day.year, day.month, day.day, rng.randint(0, 22), rng.choice([0, 15, 30, 45]))
                end = start + datetime.timedelta(minutes=rng.choice([30, 60, 90, 600]))
                if kind == 1:
                    start, end = start.replace(tzinfo=seoul), end.replace(tzinfo=seoul)
                elif kind == 2:
                    start, end = start.replace(tzinfo=datetime.timezone.utc), end.replace(tzinfo=datetime.timezone.utc)
                ev.add("dtstart", start)
                if rng.random() < 0.3:
                    ev.add("duration", end - start)
                else:
                    ev.add("dtend", end)
            ev.add("summary", rand_text(rng, rng.randint(1, 60)))
            if rng.random() < 0.7:
                ev.add("location", rand_text(rng, rng.randint(1, 30)))
            if rng.random() < 0.7:
                ev.add("description", rand_text(rng, rng.randint(1, 120)))
            if rng.random() < 0.3:
                ev.add("categories", [rand_text(rng, 3).replace("\n", " ") for _ in range(rng.randint(1, 3))])
            if rng.random() < 0.3:
                ev.add("rrule", {"freq": rng.choice(["daily", "weekly", "monthly"]), "count": rng.randint(1, 10)})
            cal.add_component(ev)
        cal.add_missing_timezones()
        with open(os.path.join(out_dir, f"py-{seed}-{i:03d}.ics"), "wb") as f:
            f.write(cal.to_ical())


def main():
    if len(sys.argv) >= 2 and sys.argv[1] == "read":
        read(sys.argv[2:])
    elif len(sys.argv) == 5 and sys.argv[1] == "write":
        write(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
