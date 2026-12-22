"""Random values that reach the corners: repeated letters, wide and narrow characters, halves,
month ends, format models. Every generator takes the random source and the arguments before it."""
import datetime
from decimal import Decimal

from wire import Ivl, Time, plain, time_of

LETTERS = ["a", "b", "ab", "A", "B", "x", "z", "0", "1", "7", " ", "  ", "-", ".", ",", "가", "나", "힣", "ㄱ"]
RARE = ["é", "É", "ß", "Ａ", "ｱ", "あ", "漢", "😀", "%", "_", "\\", "'", '"', "\t", "\n", "(", ")", "[", "*", "+", "?", "$", "^", "|",
        "\u3000", "\u00a0", "…", "€", "①", "Ω", "İ", "ı", "ﬁ", "가".encode().decode(), "\u1100", "\u200b", "´", "·", "※", "→"]


def text(r, prev=(), most=8):
    n = r.choice([0, 1, 1, 2, 2, 3, 3, 4, 5, 6, most])
    few = r.sample(LETTERS, r.randint(1, 4)) + (r.sample(RARE, r.choice([1, 1, 2])) if r.random() < 0.3 else [])
    return "".join(r.choice(few) for _ in range(n))


def ascii_text(r, prev=()):
    n = r.choice([0, 1, 2, 3, 4, 6, 8])
    few = r.sample("abcxyzABZ019 _-.,/#'", r.randint(1, 5))
    return "".join(r.choice(few) for _ in range(n))


def needle(r, prev=()):
    """Mostly a part of the text before."""
    s = prev[0] if prev and isinstance(prev[0], str) else ""
    if s and r.random() < 0.75:
        i = r.randrange(len(s))
        return s[i:i + r.choice([1, 1, 2, 3])]
    return text(r, (), 3)


def letters(r, prev=()):
    """A set of characters, many of them from the text before."""
    s = prev[0] if prev and isinstance(prev[0], str) else ""
    pool = list(s) + LETTERS + RARE[:4]
    return "".join(r.choice(pool) for _ in range(r.choice([0, 1, 1, 2, 3, 4])))


def letter(r, prev=()):
    s = prev[0] if prev and isinstance(prev[0], str) else ""
    pool = list(s) * 3 + LETTERS + ["", "ab"]
    return r.choice(pool)


def pattern(r, prev=()):
    """A LIKE pattern cut from the text before."""
    s = prev[0] if prev and isinstance(prev[0], str) else ""
    out = []
    for c in s:
        k = r.random()
        out.append(c if k < 0.6 else "_" if k < 0.72 else "%" if k < 0.85 else "" if k < 0.93 else r.choice(["\\%", "\\_", "\\\\", "\\a", "\\", "!%", "!_", "!!", "!", "%%"]))
    if r.random() < 0.3:
        out.insert(0, "%")
    if r.random() < 0.3:
        out.append("%")
    return "".join(out)


def pos(r, prev=()):
    return Decimal(r.choice([0, 1, 1, 2, 2, 3, 4, 5, 6, 8, 9, -1, -2, -3, -5, 12, 40]))


def frac_pos(r, prev=()):
    return pos(r) if r.random() < 0.7 else pos(r) + Decimal(r.choice(["0.5", "-0.5", "0.4", "0.9", "-0.1", "0.99"]))


def places(r, prev=()):
    return Decimal(r.choice([0, 1, 1, 2, 2, 3, 4, 6, -1, -1, -2, -3, 10, -10, 20]))


def count(r, prev=()):
    return Decimal(r.choice([1, 1, 1, 2, 2, 3, 0, -1, 4]))


def width(r, prev=()):
    return Decimal(r.choice([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 13, 20, -1]))


def whole(r, prev=()):
    k = r.random()
    if k < 0.6:
        return Decimal(r.randint(-12, 40))
    if k < 0.8:
        return Decimal(r.randint(-10**r.randint(2, 9), 10**r.randint(2, 9)))
    return Decimal(r.choice([2**31 - 1, 2**31, -2**31, -2**31 - 1, 2**63 - 1, -2**63, 10**9, 10**15, 99999, 100000, 0]))


def small(r, prev=()):
    return Decimal(r.randint(-9, 12))


def num(r, prev=()):
    k = r.random()
    if k < 0.25:
        return Decimal(r.randint(-12, 40))
    if k < 0.65:
        s = r.choice([1, 1, 2, 2, 3, 4])
        return Decimal(r.randint(-3000, 9000)).scaleb(-s)
    if k < 0.78:
        return Decimal(r.choice([-1, 1]) * (r.randint(0, 40) * 10 + 5)).scaleb(-r.choice([1, 2, 3]))
    if k < 0.9:
        return Decimal(r.randint(-10**r.randint(3, 15), 10**r.randint(3, 15))).scaleb(-r.choice([0, 0, 1, 2, 5, 9]))
    return Decimal(r.choice(["0", "0.00", "1.0", "1.50", "100", "1000", "9999.995", "0.005", "-0.005", "0.0001", "0.000001", "1e-10", "0.3333333333", "99999999999999999999",
                             "1e20", "12345678901234567890.12345", "0.1", "-0.1", "999.9999", "3.14159265358979", "0.045", "2.675", "1.005"]))


def positive(r, prev=()):
    return abs(num(r))


def tame(r, prev=()):
    return Decimal(r.randint(-400, 400)).scaleb(-r.choice([0, 0, 1, 2]))


FIRST, LAST = time_of(datetime.date(1, 1, 1)).us, time_of(datetime.date(9999, 12, 31)).us


def day(r, prev=()):
    t = some_day(r, prev)
    return Time(min(max(t.us, FIRST), LAST))


def some_day(r, prev):
    k = r.random()
    if k < 0.35:
        y, m = r.randint(2019, 2028), r.randint(1, 12)
        last = (datetime.date(y + m // 12, m % 12 + 1, 1) - datetime.timedelta(1)).day
        return time_of(datetime.date(y, m, r.choice([1, last, last, last - 1, min(last, 30), 28, 15, 16])))
    if k < 0.8:
        return time_of(datetime.date(r.randint(1995, 2035), r.randint(1, 12), r.randint(1, 28)))
    if k < 0.9 and prev and isinstance(prev[0], Time):
        return Time(prev[0].us + r.choice([-400, -366, -365, -31, -30, -29, -28, -1, 0, 0, 1, 28, 31, 365]) * 86_400_000_000)
    return time_of(datetime.date(*r.choice([(1970, 1, 1), (1969, 12, 31), (2000, 2, 29), (1900, 1, 1), (1900, 2, 28), (9999, 12, 31), (2100, 2, 28), (1899, 12, 31), (1999, 12, 31),
                                            (2024, 2, 29), (2023, 2, 28), (1950, 1, 1), (1949, 12, 31), (2049, 12, 31), (2050, 1, 1), (1600, 3, 1), (2024, 12, 30), (2020, 12, 31), (2021, 1, 3)])))


def clock(r):
    k = r.random()
    if k < 0.35:
        return 0
    if k < 0.6:
        return r.choice([43200, 86399, 43199, 1, 3600, 46800, 86370, 41400, 1770, 1800, 30, 29, 84600])
    return r.randint(0, 86399)


def second(r, prev=()):
    """To the second, as Oracle's DATE holds it."""
    return Time(day(r, prev).us + clock(r) * 1_000_000)


def stamp(r, prev=()):
    return Time(second(r, prev).us + r.choice([0, 0, 0, 500_000, 499_999, 999_999, 1, 123_456, 100_000, 50_000, r.randint(0, 999_999)]))


def ivl(r, prev=()):
    k = r.random()
    m = r.choice([0, 0, 1, -1, 12, 13, 25, -14, r.randint(-40, 40)]) if k < 0.6 else 0
    d = r.choice([0, 0, 1, -1, 30, 31, 45, r.randint(-60, 60)]) if k > 0.3 else 0
    u = r.choice([0, 0, 3_600_000_000, -1_000_000, 1_500_000, 90_000_000_000, r.randint(-10**11, 10**11)]) if r.random() < 0.6 else 0
    return Ivl(m, d, u)


FMT_BOTH = ["YYYYMMDD", "YYYY-MM-DD", "YYYY/MM/DD HH24:MI:SS", "YYYYMM", "YYYY", "MM", "DD", "HH24MISS", "HH24:MI", "YYYYMMDDHH24MISS", "YYYY-MM", "MMDD", "YY/MM/DD", "RRRR-MM-DD",
            "DD-MON-YYYY", "DD Month YYYY", "Mon DD, YYYY", "D", "DY", "DAY", "Day", "day", "Dy", "Q", "WW", "IW", "W", "DDD", "J", "IYYY-IW", "YYYY\"년\" MM\"월\" DD\"일\"", "HH:MI AM", "AM HH:MI:SS",
            "HH12:MI PM", "SSSSS", "FMMM/DD", "FMYYYY-MM-DD", "FMDD FMMM", "FMMonth DD", "YYYY-MM-DD HH24:MI:SS.FF3", "YYYY-MM-DD HH24:MI:SS.FF6", "yyyy-mm-dd", "yyyy-MM-dd hh24:mi:ss",
            "YYYY.MM.DD", "YYYY\"Q\"Q", "YYYY-Q", "MONTH", "MON", "month", "mon", "Month", "YYYY-DDD", "HH24", "MI", "SS", "HH", "hh", "am", "A.M.", "p.m.", "YYY", "Y", "IYY", "I", "IY", "RR", "RRMMDD", "CC", "BC",
            "YYYY MM DD", "DDMMYYYY", "MM/DD/YYYY", "YYYY-MM-DD DY", "YYYYMMDD HH24", "HH24 MI SS", "YYYY-MM-DD\"T\"HH24:MI:SS"]
FMT_PART = ["YYYY", "YY", "RR", "MM", "DD", "HH24", "HH12", "HH", "MI", "SS", "MON", "Mon", "DY", "D", "Q", "W", "WW", "IW", "IYYY", "DDD", "J", "AM", "PM", "SSSSS", "FF3", "FF6", "FF1", "Month", "Day", "RM", "CC",
            "-", "/", ":", " ", ".", ",", "FM", "\"x\"", "\"\"", "TH", "SP", "Y,YYY", "SYYYY", "AD", "X", "FF", "MS", "US", "TZ", "ID", "WW", "DS", "DL", "TS", "FX", ";", "_", "#", "년", "\\", "\\\"", "a", "T", "Z", "th", "DDTH", "DDSP", "E", "YEAR", "year"]


def date_fmt(r, prev=()):
    if r.random() < 0.6:
        return r.choice(FMT_BOTH)
    return "".join(r.choice(FMT_PART) for _ in range(r.randint(1, 5)))


NUM_FMT = ["9", "99", "999", "0", "000", "990", "9990", "0999", "09", "9,999", "999,999", "9,999,999", "999,999,999", "9G999", "999D99", "9.9", "9.99", "0.00", "990.00", "9990.99", "999.99", "999.00", ".99", "9.", "99,999.99",
           "FM999,999", "FM999,990.00", "FM9990.99", "FM0000", "FM000000", "FM999", "FM990.0", "FM999.99", "FM.99", "S999", "999S", "S0.00", "999MI", "MI999", "999PR", "FMS99", "$999", "$9,999.99", "L999", "FML9,999", "B999", "9EEEE", "9.99EEEE", "XXX", "xx", "0XXX",
           "FMXXXX", "RN", "rn", "FMRN", "TM", "TM9", "TME", "99V99", "999V9", "C999", "U999", "9999999999999999", "FM99999999999999999990.099", "0,000", "00,000", "0,000.00", "9,9,9", ",999", "999,", "SG999", "PL999", "9 9", "99%", "FM9,999.0", "000.000", "FM00.00", "fm999", "9.9.9", "9d9"]


def num_fmt(r, prev=()):
    if r.random() < 0.75:
        return r.choice(NUM_FMT)
    a = "".join(r.choice("999000,") for _ in range(r.randint(1, 6)))
    b = r.choice(["", "", ".", ".9", ".99", ".90", ".00", ".09", "D99"])
    return r.choice(["", "", "FM", "S", "$", "FMS"]) + a + b + r.choice(["", "", "", "MI", "S", "PR"])


NUM_TEXT = ["", " ", "1", " 12 ", "-3", "+5", "1.5", ".5", "5.", "-.5", "1e3", "1E-2", "1e", "1,234", "1 2", "- 3", "--3", "0x10", "0b101", "0o17", "1_000", "NaN", "nan", "Infinity", "-inf", "inf", "１２", "1a", "a", "가", "000123", "1.50", "0.0",
            "1.", ".", "+", "-", "+.5", "1.2.3", "$5", "5-", "<5>", "12\n", "\t7", "9223372036854775808", "2147483648", "1e400", "1e-400", "0", "-0", "1.5e2", "1f", "1d", "1.0E+2", " - 5", "(5)", "1'234", "\u00a05", "5\u3000", "٣"]


def num_text(r, prev=()):
    k = r.random()
    if k < 0.45:
        return r.choice(NUM_TEXT)
    t = plain(num(r))
    if k < 0.6:
        t = r.choice(["", " ", "  ", "+", "\t"]) + t + r.choice(["", " ", "\n", "x", "-", "."])
    return t


DATE_TEXT = ["2024-02-29", "2023-02-29", "2024-13-01", "2024-1-5", "20240229", "240229", "2024/02/29", "2024.02.29", "2024-02-29 13:45:10", "2024-02-29 13:45", "2024-02-29T13:45:10", "2024-02-29 24:00:00", "2024-02-29 25:00:00", "13:45:10", "2024-02",
             "2024", "", " ", "29-FEB-2024", "29-FEB-24", "Feb 29, 2024", "February 29 2024", "2024-02-29 1:45 PM", "2024년 02월 29일", "0000-00-00", "0001-01-01", "9999-12-31", "10000-01-01", "2024-02-29 13:45:10.123456", "2024-02-29 13:45:10.5", "2024-060", "2024-02-30",
             "20240229134510", "202402291345", "2/29/2024", "29/2/2024", "2024-02-29 ", " 2024-02-29", "2024 02 29", "2024--02-29", "2024-02-29x", "now", "today", "infinity", "epoch", "2024-02-29 13:60:00", "2024-02-29 13:45:60", "2024-02-29 13:45:10+09", "24-02-29", "4-2-29", "99-12-31", "50-01-01", "49-01-01", "2024W09", "20240230"]


def date_text(r, prev=()):
    return r.choice(DATE_TEXT)


TO_FMT = ["YYYYMMDD", "YYYY-MM-DD", "YYYY/MM/DD", "YYYY-MM-DD HH24:MI:SS", "YYYYMMDDHH24MISS", "YYYYMM", "YYYY", "YYYY-MM", "RR/MM/DD", "YY/MM/DD", "RRMMDD", "YYMMDD", "DD-MON-YYYY", "DD-MON-RR", "HH24:MI:SS", "HH24MISS", "HH24:MI", "YYYY-MM-DD HH24:MI", "MM/DD/YYYY",
          "YYYY-MM-DD HH:MI AM", "YYYY-MM-DD HH12:MI:SS PM", "YYYY.MM.DD", "YYYY\"년\" MM\"월\" DD\"일\"", "RRRR-MM-DD", "RRRRMMDD", "YYYY-DDD", "J", "MM", "DD", "YYYY-MM-DD\"T\"HH24:MI:SS", "FXYYYY-MM-DD", "fmYYYY-MM-DD", "YYYYMMDD HH24", "Month DD, YYYY", "MON DD YYYY", "SSSSS", "YYYYMMDD SSSSS",
          "YYYY MM DD", "DDMMYYYY", "MMDD", "HH24", "MI", "YYYY-MM-DD HH24:MI:SS.FF3", "YYYY-MM-DD HH24:MI:SS.FF6", "YYYY-MM-DD HH24:MI:SS.FF", "yyyy-mm-dd", "IYYY-IW", "Q", "D", "DY", "DAY DD MON YYYY", "YYYYMMDDHH24MI", "Y", "YYY", "RR", "RRRR"]
MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]


def time_fmt(r, prev=()):
    return r.choice(TO_FMT)


def by_fmt(r, fmt):
    """A text that nearly follows the model."""
    if r.random() < 0.15:
        return r.choice(DATE_TEXT)
    t = stamp(r)
    from wire import datetime_of
    d = datetime_of(t)
    out, i, up = [], 0, fmt.upper()
    parts = [("YYYY", "%04d" % d.year), ("RRRR", "%04d" % d.year), ("IYYY", "%04d" % d.isocalendar()[0]), ("SSSSS", "%05d" % (d.hour * 3600 + d.minute * 60 + d.second)), ("MONTH", MONTHS[d.month - 1]), ("HH24", "%02d" % d.hour), ("HH12", "%02d" % ((d.hour + 11) % 12 + 1)),
             ("YYY", "%03d" % (d.year % 1000)), ("MON", MONTHS[d.month - 1][:3]), ("DDD", "%03d" % d.timetuple().tm_yday), ("DAY", d.strftime("%A")), ("FF3", "%03d" % (d.microsecond // 1000)), ("FF6", "%06d" % d.microsecond), ("FF", "%06d" % d.microsecond), ("YY", "%02d" % (d.year % 100)),
             ("RR", "%02d" % (d.year % 100)), ("MM", "%02d" % d.month), ("MI", "%02d" % d.minute), ("DD", "%02d" % d.day), ("DY", d.strftime("%a")), ("HH", "%02d" % ((d.hour + 11) % 12 + 1)), ("SS", "%02d" % d.second), ("AM", "AM" if d.hour < 12 else "PM"), ("PM", "AM" if d.hour < 12 else "PM"),
             ("IW", "%02d" % d.isocalendar()[1]), ("Y", "%d" % (d.year % 10)), ("Q", "%d" % ((d.month + 2) // 3)), ("D", "%d" % (d.isoweekday() % 7 + 1)), ("J", "%d" % (d.toordinal() + 1721425))]
    while i < len(fmt):
        if up.startswith(("FM", "FX"), i):
            i += 2
            continue
        if fmt[i] == '"':
            j = fmt.find('"', i + 1)
            out.append(fmt[i + 1:j])
            i = j + 1
            continue
        for k, v in parts:
            if up.startswith(k, i):
                q = r.random()
                out.append(v if q < 0.86 else v.lstrip("0") or "0" if q < 0.92 else v[1:] if q < 0.95 else r.choice(["", "99", "0", "00", "13", " " + v, v + "0"]))
                i += len(k)
                break
        else:
            q = r.random()
            out.append(fmt[i] if q < 0.9 else r.choice(["", "/", "-", " ", ".", "  ", ":"]))
            i += 1
    if r.random() < 0.06:
        out.append(r.choice([" ", "x", "0", " 00", "-"]))
    return "".join(out)


RE_ATOM = ["a", "b", ".", "[a-c]", "[^a]", "[0-9]", "\\d", "\\w", "\\s", "[[:alpha:]]", "[[:digit:]]", "[[:space:]]", "(a)", "(ab)", "(a|b)", "(a|ab)", "가", "[가-힣]", " ", "-", ",", "[,-]", "[^,]", "\\.", "\\-", "x", "0", "1", "[[:punct:]]", "\\D", "\\W", "\\S", "(b)", "[[:upper:]]", "[[:alnum:]]", "()"]


def regex(r, prev=()):
    out = []
    if r.random() < 0.2:
        out.append("^")
    for _ in range(r.choice([1, 1, 2, 2, 3, 4])):
        a = r.choice(RE_ATOM)
        if prev and isinstance(prev[0], str) and prev[0] and r.random() < 0.3:
            c = r.choice(prev[0])
            a = c if c.isalnum() or c in " ,-" else "\\" + c if ord(c) < 128 and not c.isspace() else a
        out.append(a + r.choice(["", "", "", "", "*", "+", "?", "{2}", "{1,2}", "*?", "+?", "{0,1}", "{2,}"]))
    if r.random() < 0.2:
        out.append("$")
    if r.random() < 0.1:
        out.append("|" + r.choice(["a", "b", "^", "$", ""]))
    return "".join(out)


def regex_to(r, prev=()):
    return "".join(r.choice(["", "-", "x", "\\1", "\\2", "[\\1]", "가", "\\0", "\\\\", "&", "$1", "\\&", "\\"]) for _ in range(r.choice([0, 1, 1, 2])))


def regex_flag(r, prev=()):
    return r.choice(["i", "c", "g", "gi", "n", "m", "x", "", "ic", "ig"])


def bool_text(r, prev=()):
    return r.choice(["t", "f", "true", "false", "TRUE", "y", "n", "yes", "no", "on", "off", "0", "1", "tr", "fal", " true ", "2", "", "of", "o", "ye", "T", "F", "Y", "N"])


def ivl_text(r, prev=()):
    k = r.random()
    if k < 0.3:
        return r.choice(["1 day", "1 month", "-1 day", "3 days 02:00:00", "1 year 2 months", "1-2", "1 12:30", "12:30", "12:30:15.5", "-12:30", "1.5 days", "1.5 months", "0.5 year", "2 weeks", "90 minutes", "1 day ago", "P1D", "PT2H", "", " ", "1", "5 sec", "1 mon -1 day", "1 mons", "1 hour 30 mins",
                         "1 day 1", "abc", "1 dayx", "1.5 hours", "1 decade", "+1 day", "- 1 day", "1 day -02:00", "1:2:3", "100:00", "1 millisecond", "1 us", "1 h", "2 m", "3 s", "1 y", "1 d", "1 w", "0.1 day", "1.5 weeks", "1 quarter", "@ 1 day"])
    return " ".join("%s %s" % (r.choice(["1", "2", "-1", "-3", "10", "0", "1.5", "0.25", "+2"]), r.choice(["day", "days", "month", "months", "mon", "year", "years", "hour", "hours", "minute", "min", "second", "secs", "week", "weeks"])) for _ in range(r.randint(1, 3)))
