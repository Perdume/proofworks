#!/usr/bin/env python3
"""Fresh cases for the devfacts date_format live oracle.

    python3 -I research/devfacts/datefmt/gen_live.py --seed N CORPUS_DIR OUT_DIR

Writes, into OUT_DIR, the files research/datefmt/record.sh reads, with cases
datefmt's committed corpus does not have:

- contexts.tsv: 60 instants, half of them within a week of a New Year
  (week-based years) and the rest at DST transitions and random times,
  in random zones and locales;
- patterns-ldml.txt / patterns-strftime.txt: 300 / 200 patterns made by
  joining two or three corpus patterns with a separator, so tokens meet
  neighbours they were never recorded next to;
- sweep-contexts.tsv: 150 random instants 1970-2037 in the 52 zones, with
  the corpus's everyday patterns (patterns-sweep-*.txt, copied);
- zones.txt (copied).

record.sh then runs the eight real libraries over them, and the devfacts
test tests/date_format_corpus.rs (DEVFACTS_DATEFMT_DATA=OUT_DIR) replays the
recording through the tool. Zones other than UTC are used only for instants
in 1970-2037, where every library's tz data agrees with the system's.
"""

import argparse
import calendar
import os
import random
import shutil


def lines(path):
    with open(path, encoding="utf-8") as f:
        return [l for l in f.read().split("\n") if l]


def new_year_instant(rng, zones):
    year = rng.choice(range(1584, 9999)) if rng.random() < 0.3 else rng.randrange(1971, 2037)
    day = rng.randrange(-7, 8)  # days from 1 January
    secs = calendar.timegm((year, 1, 1, 0, 0, 0)) + day * 86400 + rng.randrange(86400)
    zone = rng.choice(zones) if 1971 <= year <= 2036 else "UTC"
    return secs, zone


def transition_instant(rng, zones):
    """An instant next to a DST change of a random zone, found by bisection
    on the system tz database."""
    import time

    zone = rng.choice([z for z in zones if "/" in z and not z.startswith("Etc/")])
    os.environ["TZ"] = zone
    time.tzset()
    year = rng.randrange(2000, 2037)
    start = calendar.timegm((year, 1, 1, 0, 0, 0))
    for _ in range(4):
        a = start + rng.randrange(365 * 86400)
        b = a + 60 * 86400
        if time.localtime(a).tm_gmtoff != time.localtime(b).tm_gmtoff:
            while b - a > 1:
                mid = (a + b) // 2
                if time.localtime(mid).tm_gmtoff == time.localtime(a).tm_gmtoff:
                    a = mid
                else:
                    b = mid
            os.environ["TZ"] = "UTC"
            time.tzset()
            return b + rng.choice([-1, 0, 1800, -1800]), zone
    os.environ["TZ"] = "UTC"
    time.tzset()
    return start + rng.randrange(365 * 86400), zone


def nanos(rng):
    return rng.choice([0, 0, 500000000, 123456789, 999999999, rng.randrange(10**9), rng.randrange(1000) * 10**6])


def combos(rng, pats, seps, count):
    out = []
    seen = set(pats)
    while len(out) < count:
        k = rng.choice([2, 2, 3])
        parts = [rng.choice(pats) for _ in range(k)]
        p = parts[0]
        for q in parts[1:]:
            p += rng.choice(seps) + q
        if p not in seen and len(p) <= 120:
            seen.add(p)
            out.append(p)
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seed", type=int, required=True)
    ap.add_argument("corpus")
    ap.add_argument("out")
    a = ap.parse_args()
    rng = random.Random(a.seed)
    zones = lines(os.path.join(a.corpus, "zones.txt"))
    locales = ["en", "en-US", "en-GB"]
    os.makedirs(a.out, exist_ok=True)

    ctx = []
    for i in range(60):
        if i < 30:
            secs, zone = new_year_instant(rng, zones)
        elif i < 45:
            secs, zone = transition_instant(rng, zones)
        else:
            secs, zone = calendar.timegm((2025, 1, 1, 0, 0, 0)) + rng.randrange(-30, 12) * 365 * 86400 // 1 + rng.randrange(365 * 86400), rng.choice(zones)
        ctx.append(f"l{i + 1:02d}\t{secs}\t{nanos(rng)}\t{zone}\t{rng.choice(locales)}")
    sweep = []
    lo, hi = calendar.timegm((1970, 1, 2, 0, 0, 0)), calendar.timegm((2037, 12, 1, 0, 0, 0))
    for i in range(150):
        sweep.append(f"m{i + 1:03d}\t{rng.randrange(lo, hi)}\t{nanos(rng)}\t{rng.choice(zones)}\t{rng.choice(locales)}")

    ldml = combos(rng, lines(os.path.join(a.corpus, "patterns-ldml.txt")), [" ", "-", "/", ":", ", ", ".", ""], 300)
    strf = combos(rng, lines(os.path.join(a.corpus, "patterns-strftime.txt")), [" ", "-", "/", ":", "T", ".", ""], 200)

    def write(name, rows):
        with open(os.path.join(a.out, name), "w", encoding="utf-8", newline="\n") as f:
            f.write("".join(r + "\n" for r in rows))

    write("contexts.tsv", ctx)
    write("sweep-contexts.tsv", sweep)
    write("patterns-ldml.txt", ldml)
    write("patterns-strftime.txt", strf)
    for name in ["patterns-sweep-ldml.txt", "patterns-sweep-strftime.txt", "zones.txt"]:
        shutil.copyfile(os.path.join(a.corpus, name), os.path.join(a.out, name))
    print(f"gen_live: seed {a.seed}: {len(ldml)} LDML + {len(strf)} strftime patterns x {len(ctx)} instants; everyday patterns x {len(sweep)} instants")


if __name__ == "__main__":
    main()
