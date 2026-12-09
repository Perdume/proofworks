"""An independent, literal reading of RFC 6265bis-22 §5.6 (Set-Cookie
parsing), §5.1.1 (cookie-date) and §5.6.1 to §5.6.7 (attributes), for
cross-checking cookieguard::set_cookie::parse on many inputs.

    python3 -I reference.py LINES.hex > reference.txt

One Set-Cookie line per input line (hex). One output line per input, in the
format of crates/cookieguard/examples/setcookie.rs:
    ignore                              the line is ignored (§5.6 steps 1, 5)
    N<hex name> V<hex value> {attr}     otherwise, attributes in order:
      expires=Y-M-D-h-m-s | max-age=<n clamped to the age limit, or 'expire'>
      domain=<hex> | path=<hex>|path=default | secure | httponly
      samesite=Default|None|Strict|Lax
Ignored cookie-avs are not listed.
"""
import calendar
import re
import sys

AGE_LIMIT = 400 * 86400
CTL = set(range(0x00, 0x09)) | set(range(0x0A, 0x20)) | {0x7F}
WSP = b" \t"


def is_delimiter(c):
    return c == 0x09 or 0x20 <= c <= 0x2F or 0x3B <= c <= 0x40 or 0x5B <= c <= 0x60 or 0x7B <= c <= 0x7E


TIME = re.compile(rb"([0-9]{1,2}):([0-9]{1,2}):([0-9]{1,2})(?:[^0-9].*)?", re.S)
DAY = re.compile(rb"([0-9]{1,2})(?:[^0-9].*)?", re.S)
YEAR = re.compile(rb"([0-9]{2,4})(?:[^0-9].*)?", re.S)
MONTHS = [b"jan", b"feb", b"mar", b"apr", b"may", b"jun", b"jul", b"aug", b"sep", b"oct", b"nov", b"dec"]


def cookie_date(s):
    """§5.1.1."""
    tokens, cur = [], bytearray()
    for c in s:
        if is_delimiter(c):
            if cur:
                tokens.append(bytes(cur))
                cur = bytearray()
        else:
            cur.append(c)
    if cur:
        tokens.append(bytes(cur))
    time = day = month = year = None
    for t in tokens:
        if time is None and (m := TIME.fullmatch(t)):
            time = tuple(int(g) for g in m.groups())
        elif day is None and (m := DAY.fullmatch(t)):
            day = int(m.group(1))
        elif month is None and t[:3].lower() in MONTHS:
            month = MONTHS.index(t[:3].lower()) + 1
        elif year is None and (m := YEAR.fullmatch(t)):
            year = int(m.group(1))
    if year is not None and 70 <= year <= 99:
        year += 1900
    if year is not None and 0 <= year <= 69:
        year += 2000
    if None in (time, day, month, year):
        return None
    if day < 1 or day > 31 or year < 1601 or time[0] > 23 or time[1] > 59 or time[2] > 59:
        return None
    if day > calendar.monthrange(year, month)[1]:
        return None
    return (year, month, day) + time


def max_age(v):
    """§5.6.2 steps 1 to 7, as the delta the expiry-time comes from."""
    if not v:
        return None
    if not (v[:1].isdigit() or (v[:1] == b"-" and v[1:2].isdigit())):
        return None
    if not all(0x30 <= c <= 0x39 for c in v[1:]):
        return None
    n = min(int(v), AGE_LIMIT)
    return "expire" if n <= 0 else str(n)


def strip_wsp(b):
    return b.strip(WSP)


def parse(line):
    if any(c in CTL for c in line):
        return "ignore"
    if b";" in line:
        nvp, unparsed = line[:line.index(b";")], line[line.index(b";"):]
    else:
        nvp, unparsed = line, b""
    if b"=" not in nvp:
        name, value = b"", nvp
    else:
        name, value = nvp.split(b"=", 1)
    name, value = strip_wsp(name), strip_wsp(value)
    if len(name) + len(value) > 4096:
        return "ignore"
    out = [f"N{name.hex()}", f"V{value.hex()}"]
    while unparsed:
        unparsed = unparsed[1:]
        if b";" in unparsed:
            av, unparsed = unparsed[:unparsed.index(b";")], unparsed[unparsed.index(b";"):]
        else:
            av, unparsed = unparsed, b""
        an, _, avv = av.partition(b"=")
        an, avv = strip_wsp(an), strip_wsp(avv)
        if len(avv) > 1024:
            continue
        a = an.lower()
        if a == b"expires":
            d = cookie_date(avv)
            if d is not None:
                out.append("expires=" + "-".join(str(x) for x in d))
        elif a == b"max-age":
            m = max_age(avv)
            if m is not None:
                out.append(f"max-age={m}")
        elif a == b"domain":
            d = avv[1:] if avv[:1] == b"." else avv
            out.append(f"domain={bytes(c + 32 if 0x41 <= c <= 0x5A else c for c in d).hex()}")
        elif a == b"path":
            out.append(f"path={avv.hex()}" if avv[:1] == b"/" else "path=default")
        elif a == b"secure":
            out.append("secure")
        elif a == b"httponly":
            out.append("httponly")
        elif a == b"samesite":
            e = {b"none": "None", b"strict": "Strict", b"lax": "Lax"}.get(avv.lower(), "Default")
            out.append(f"samesite={e}")
    return " ".join(out)


def main():
    out = sys.stdout
    for l in open(sys.argv[1]):
        out.write(parse(bytes.fromhex(l.strip())) + "\n")


if __name__ == "__main__":
    main()
