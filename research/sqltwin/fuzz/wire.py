"""Values as the runner, the servers and the generators exchange them.

A value in Python is None, bool, Decimal, str, Time (microseconds since 1970), Ivl or Err.
On the wire (runner/src/main.rs) it is `~`, `b1`, `n1.50`, `stext`, `t0`, `i0,1,0`, `eDivZero`.
"""
import datetime
import subprocess
from decimal import Decimal, localcontext
from typing import NamedTuple

EPOCH = datetime.datetime(1970, 1, 1)
US = datetime.timedelta(microseconds=1)


class Time(NamedTuple):
    """A date or a timestamp without a time zone."""
    us: int

    def __str__(self):
        d = EPOCH + self.us * US
        return d.strftime("%Y-%m-%d %H:%M:%S").rjust(19, "0") + (".%06d" % d.microsecond if d.microsecond else "")


class Ivl(NamedTuple):
    months: int
    days: int
    micros: int


class Err(NamedTuple):
    """The server's error code, or the engine's reason."""
    why: str


def time_of(d):
    if not isinstance(d, datetime.datetime):
        d = datetime.datetime(d.year, d.month, d.day)
    return Time((d - EPOCH) // US)


def datetime_of(t):
    return EPOCH + t.us * US


ESC = str.maketrans({"\\": "\\\\", "\t": "\\t", "\n": "\\n", "\r": "\\r"})


def plain(d):
    """A Decimal without an exponent, its trailing zeros kept."""
    return format(d, "f")


def enc(v):
    if v is None:
        return "~"
    if isinstance(v, bool):
        return "b%d" % v
    if isinstance(v, Decimal):
        return "n" + plain(v)
    if isinstance(v, int):
        return "n%d" % v
    if isinstance(v, str):
        return "s" + v.translate(ESC)
    if isinstance(v, Time):
        return "t%d" % v.us
    if isinstance(v, Ivl):
        return "i%d,%d,%d" % v
    if isinstance(v, Err):
        return "e" + v.why
    raise TypeError(repr(v))


def unescape(s):
    if "\\" not in s:
        return s
    out, it = [], iter(s)
    for c in it:
        if c == "\\":
            c = next(it, "\\")
            c = {"t": "\t", "n": "\n", "r": "\r"}.get(c, c)
        out.append(c)
    return "".join(out)


def dec(t):
    k, r = t[:1], t[1:]
    if k == "~":
        return None
    if k == "b":
        return r == "1"
    if k == "n":
        return Decimal(r)
    if k == "s":
        return unescape(r)
    if k == "t":
        return Time(int(r))
    if k == "i":
        return Ivl(*map(int, r.split(",")))
    if k == "e":
        return Err(r)
    raise ValueError("runner: " + t)


def digits(d, n):
    """`d` to `n` significant digits."""
    with localcontext() as c:
        c.prec = n
        return +d


def same(a, b, near=0):
    """Equal values; numbers only to `near` significant digits when given."""
    if type(a) is not type(b):
        return False
    if isinstance(a, Decimal):
        if near and a != b:
            m = max(abs(a), abs(b))
            return abs(a - b) <= m.scaleb(-near)
        return a == b
    return a == b


class Runner:
    """The engine as a child process."""

    def __init__(self, path):
        self.p = subprocess.Popen([path], stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def ask(self, lines):
        """Answers to the request lines, in order."""
        out = []
        # In portions, so that neither pipe fills up while the other side waits.
        for i in range(0, len(lines), 200):
            part = lines[i:i + 200]
            self.p.stdin.write(("\n".join(part) + "\n\n").encode())
            self.p.stdin.flush()
            for _ in part:
                a = self.p.stdout.readline()
                if not a:
                    raise RuntimeError("the runner stopped")
                out.append(a[:-1].decode())
        return out

    def close(self):
        self.p.stdin.close()
        self.p.wait()
