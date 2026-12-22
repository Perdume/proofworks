"""Check case files against the real databases (../FORMAT.md).

  python3 check.py search FILE... [--n 300] [--case ID]...    find out each conversion's verdict
  python3 check.py search --write FILE...                     and fill in verdicts and witnesses
  python3 check.py verify FILE... [--n 300]                   confirm what the files say
  python3 check.py record FILE...                             write FILE's results next to it

Every data set goes into both databases (the conversion's side in another row
order), the original runs first and then each conversion. Data on which the
original fails, or answers differently when its rows are stored in another
order, proves nothing and is skipped.
"""
import argparse
import datetime
import decimal
import itertools
import multiprocessing
import os
import random
import re
import sys
import time

import casefile
import compare
import db

DBS = {"oracle": db.Oracle, "pg": db.Pg}


# ---------------------------------------------------------------- schemas and data

def schema_dir(path):
    """The `schemas/` directory next to the case file or above it."""
    d = os.path.dirname(os.path.abspath(path))
    while d != "/":
        if os.path.isdir(os.path.join(d, "schemas")):
            return os.path.join(d, "schemas")
        d = os.path.dirname(d)
    raise SystemExit("check.py: no schemas/ above " + path)


def read(*parts):
    path = os.path.join(*parts)
    if not os.path.exists(path):
        return ""
    with open(path, encoding="utf-8") as f:
        return f.read()


def read_pool(text):
    """`table.column = lit | lit` lines."""
    out = {}
    for line in text.split("\n"):
        line = line.strip()
        if line and not line.startswith("#"):
            k, _, v = line.partition("=")
            out[k.strip()] = [casefile.value(x) for x in casefile.split_bar(v)]
    return out


D = decimal.Decimal
WORDS = ["A", "a", "B", "b", "AB", "Ab", "가", "나", "가나", "10", "9", "1.5", "0", " A", "A ", "_", "%", "a,b", "-"]
DAYS = [datetime.datetime(2026, 1, 31), datetime.datetime(2026, 2, 28), datetime.datetime(2024, 2, 29), datetime.datetime(2025, 12, 31, 23, 59, 59),
        datetime.datetime(2026, 12, 22), datetime.datetime(2026, 12, 22, 9, 30), datetime.datetime(2026, 12, 21, 12), datetime.datetime(2026, 7, 1)]


class Generator:
    """Random rows for the tables of a schema."""

    def __init__(self, catalog, pool, tables=None):
        self.cols, self.keys = catalog
        self.pool = pool
        self.tables = tables or list(self.cols)

    def value(self, rng, table, col):
        name, ty, length, prec, scale, not_null = col
        hints = self.pool.get(table + "." + name)
        if hints and rng.random() < 0.88:
            v = rng.choice(hints)
            if v is not None or not not_null:
                return v
        if not not_null and rng.random() < 0.2:
            return None
        if ty == "number":
            top = min(10 ** ((prec or 6) - (scale or 0)) - 1, 5000)
            v = D(rng.choice([0, 1, 2, 3, 5, 10, rng.randint(0, top), -1 if not hints else 1]))
            if scale and rng.random() < 0.4:
                v += D(rng.choice([1, 5, 25, 50, 45])) / 100
            v = min(v, D(top))
            return v.quantize(D(1).scaleb(-min(scale or 0, 4))).normalize() + 0 if scale else v
        if ty in ("binary_double", "binary_float", "float"):
            return D(rng.choice(["0", "0.5", "1.5", "2.5", "-0.5", "0.1", "3"]))
        if ty in ("varchar2", "char", "nvarchar2", "nchar", "clob"):
            n = 40 if ty == "clob" else length
            return rng.choice([w for w in WORDS if len(w.encode()) <= n]) if n else None
        if ty.startswith("timestamp") or ty == "date":
            v = rng.choice(DAYS) + datetime.timedelta(days=rng.choice([0, 0, 1, -1, 30]))
            return v
        return None

    def rows(self, rng):
        """[(table, row)] in a random physical order per table."""
        out = []
        for t in self.tables:
            n = rng.choice([0, 1, 1, 2, 2, 3, 3, 4, 5, 6, 8, 12])
            seen = set()
            for _ in range(n):
                row = {c[0]: self.value(rng, t, c) for c in self.cols[t]}
                keys = [tuple([i] + [row[c] for c in k]) for i, k in enumerate(self.keys.get(t, []))]
                if any(k in seen for k in keys):
                    continue
                seen.update(keys)
                out.append((t, row))
        return out


# ---------------------------------------------------------------- running

class Arena:
    """The schemas of one case-file schema in both databases, with rows loaded."""

    def __init__(self, sdir, dialect, schema, targets, tag, create=True):
        self.sdir, self.schema, self.dialect = sdir, schema, dialect
        self.src = DBS[dialect](tag)
        self.dst = {}
        self.targets = targets  # {(dialect, schema)}
        ddl = read(sdir, "%s.%s.sql" % (schema, dialect))
        if create:
            self.src.create(schema, ddl)
        for d, s in sorted(targets):
            self.dst.setdefault(d, DBS[d](tag))
            if create:
                text = read(sdir, "%s.%s.sql" % (s, d))
                if not text and schema != "none":
                    raise SystemExit("check.py: missing schemas/%s.%s.sql" % (s, d))
                self.dst[d].create(s, text)
        self.loaded = None

    def load(self, rows, src_order=None, dst_order=None):
        """Replace the data by `rows`."""
        self.src.rollback(self.schema)
        self.src.load(self.schema, src_order(rows) if src_order else rows)
        for d, s in self.targets:
            self.dst[d].rollback(s)
            self.dst[d].load(s, dst_order(rows) if dst_order else rows)

    def source(self, case, binds):
        return self._run(self.src, self.schema, case.dialect, case.sql, case, None, binds)

    def target(self, case, t, binds):
        return self._run(self.dst[t.dialect], t.schema or case.schema or "none", t.dialect, t.sql, case, t, binds)

    @staticmethod
    def _run(base, schema, dialect, sql, case, t, binds):
        settings = [s for d, s in case.session + (t.session if t else []) if d == dialect]
        undo = base.sessions(schema, settings) if settings else []
        try:
            return base.run(schema, sql, binds, case.now, case.after)
        finally:
            if undo:
                base.sessions(schema, undo)


def shuffled(seed):
    def go(rows):
        rows = list(rows)
        random.Random(seed).shuffle(rows)
        return rows
    return go


def bind_sets(case, rng=None, limit=None):
    """Parameter values to try: all combinations, or `limit` random ones."""
    names = list(case.params)
    if not names:
        return [{}]
    count = 1
    for n in names:
        count *= len(case.params[n])
    if limit is None or count <= limit:
        return [dict(zip(names, map(casefile.value, c))) for c in itertools.product(*(case.params[n] for n in names))]
    return [{n: casefile.value(rng.choice(case.params[n])) for n in names} for _ in range(limit)]


def steady(arena, case, rows, binds):
    """Whether the original answers the same for other physical row orders."""
    first = None
    for seed in (None, "reverse", 1, 2):
        arena.load(rows, (lambda r: list(reversed(r))) if seed == "reverse" else shuffled(seed) if seed else None)
        r = arena.source(case, binds)
        if first is None:
            first = r
        elif compare.differ(first, r, case.order == "list") or (first.error != r.error):
            return False
    return True


def fails_like(arena, case, t, rows, binds, how):
    """Whether these rows still tell the two statements apart in the same way."""
    arena.load(rows, None, shuffled(3))
    a = arena.source(case, binds)
    if a.error:
        return False
    return compare.differ(a, arena.target(case, t, binds), case.order == "list") == how


def shrink(arena, case, t, rows, binds, how):
    """Drop rows, then columns no statement mentions, while the difference stays."""
    rows = list(rows)
    test = lambda r: fails_like(arena, case, t, r, binds, how) and steady(arena, case, r, binds)
    for table in {x for x, _ in rows}:
        less = [r for r in rows if r[0] != table]
        if len(less) < len(rows) and test(less):
            rows = less
    changed = True
    while changed:
        changed = False
        for i in range(len(rows) - 1, -1, -1):
            less = rows[:i] + rows[i + 1:]
            if test(less):
                rows, changed = less, True
    words = {w.lower() for k, w in casefile.tokens(case.sql + " " + t.sql) if k == "word"}
    catalog = arena.src.catalog(arena.schema)[0]
    must = {(tb, c[0]) for tb, cs in catalog.items() for c in cs if c[5]}
    keep = lambda tb, c: c in words or (tb, c) in must or tb in case.after
    slim = [(tb, {c: v for c, v in row.items() if keep(tb, c)}) for tb, row in rows]
    if test(slim):
        rows = slim
    plain = [(tb, {c: v for c, v in row.items() if v is not None or keep(tb, c)}) for tb, row in rows]
    if test(plain):
        rows = plain
    return rows


# ---------------------------------------------------------------- search

class Found:
    """What the data sets said about one conversion."""

    def __init__(self):
        self.runs = self.useful = self.nonempty = self.source_errors = self.unsteady = 0
        self.errors = 0
        self.bad = None  # (rank, rows, binds, how, error)
        self.error = None

    def merge(self, o):
        for k in ("runs", "useful", "nonempty", "source_errors", "unsteady", "errors"):
            setattr(self, k, getattr(self, k) + getattr(o, k))
        for k in ("bad", "error"):
            a, b = getattr(self, k), getattr(o, k)
            if a is None or (b is not None and b[0] > a[0]):
                setattr(self, k, b)

    def verdict(self):
        if self.bad:
            return "differs"
        if self.useful and self.errors == self.useful:
            return "rejected"
        return "fails" if self.error else "same"


def look(arena, cases, rows, rng, found, limit):
    """Run every case on one data set."""
    arena.load(rows, None, shuffled(rng.random()))
    doubts = []
    for case in cases:
        alive = [t for i, t in enumerate(case.targets) if not enough(found[case.id, i])]
        if not alive:
            continue
        for binds in bind_sets(case, rng, limit):
            a = arena.source(case, binds)
            for i, t in enumerate(case.targets):
                f = found[case.id, i]
                if enough(f):
                    continue
                f.runs += 1
                if a.error:
                    f.source_errors += 1
                    continue
                b = arena.target(case, t, binds)
                how = compare.differ(a, b, case.order == "list")
                if how:
                    doubts.append((case, i, t, binds, how, b))
                else:
                    f.useful += 1
                    f.nonempty += bool(a.rows)
    checked = {}
    for case, i, t, binds, how, b in doubts:
        f = found[case.id, i]
        if enough(f):
            continue
        key = (case.id, repr(sorted(binds.items())))
        if key not in checked:
            checked[key] = steady(arena, case, rows, binds)
        if not checked[key]:
            f.unsteady += 1
            continue
        f.useful += 1
        f.nonempty += 1
        rank = compare.RANK.index(how)
        if how == "error":
            f.errors += 1
            if f.error is None:
                f.error = (0, rows, binds, how, b.error, b.message)
        elif f.bad is None or rank > f.bad[0]:
            f.bad = (rank, rows, binds, how, "", "")


def enough(f):
    return f.bad is not None and f.bad[3] == "rows"


def groups(files, only=None):
    """{(schemas dir, dialect, schema): [(path, case)]}"""
    out = {}
    for path in files:
        for c in casefile.load(path):
            if only and c.id not in only:
                continue
            out.setdefault((schema_dir(path), c.dialect, c.schema or "none"), []).append((path, c))
    return out


def targets_of(cases):
    return {(t.dialect, t.schema or c.schema or "none") for c in cases for t in c.targets}


def worker(job):
    (sdir, dialect, schema), cases, n, seed, tag, limit = job
    arena = Arena(sdir, dialect, schema, targets_of(cases), tag)
    found = {(c.id, i): Found() for c in cases for i in range(len(c.targets))}
    pool = read_pool(read(sdir, schema + ".pool"))
    gen = Generator(arena.src.catalog(schema), pool)
    base = casefile.rows_of(read(sdir, schema + ".data.sql"))
    for k in range(n):
        rng = random.Random("%s/%s/%d" % (schema, seed, k))
        if k == 0:
            rows = base if tag.endswith("0") else []
        else:
            rows = gen.rows(rng)
        look(arena, cases, rows, rng, found, limit)
        if not gen.tables and k * limit > 400:
            break
        if all(enough(f) for f in found.values()):
            break
    return found


def search(files, n, only, jobs, seed, write, verify):
    """Print each conversion's verdict; with `write` store it, with `verify` compare it."""
    t0 = time.time()
    wrong = total = 0
    changed = {}
    for key, items in groups(files, only).items():
        cases = [c for _, c in items]
        work = [(key, cases, max(2, n // jobs), "%s.%d" % (seed, w), "_w%d" % w, 4) for w in range(jobs)]
        with multiprocessing.Pool(jobs) as pool:
            parts = pool.map(worker, work)
        found = parts[0]
        for p in parts[1:]:
            for k in found:
                found[k].merge(p[k])
        arena = Arena(key[0], key[1], key[2], targets_of(cases), "_w0", create=False)
        for path, case in items:
            for i, t in enumerate(case.targets):
                f = found[case.id, i]
                total += 1
                verdict = f.verdict()
                note = "%d/%d useful, %d nonempty" % (f.useful, f.runs, f.nonempty)
                if f.unsteady:
                    note += ", %d unsteady" % f.unsteady
                hit = f.bad or f.error
                if f.useful == 0:
                    verdict, hit = "?", None
                if hit:
                    note += "; %s %s %s" % (hit[3], hit[4], hit[5])
                flag = " " if verdict == t.verdict else "*"
                if verdict != t.verdict:
                    wrong += 1
                print("%s %-34s to/%d %-9s was %-9s %s" % (flag, case.id, i + 1, verdict, t.verdict or "-", note))
                if write and hit and verdict in ("differs", "fails") and (t.verdict in ("", "?") or verdict == t.verdict) and t.witness is None:
                    rows = shrink(arena, case, t, hit[1], hit[2], hit[3])
                    t.witness = casefile.Data("\n".join(casefile.insert_of(tb, r) + ";" for tb, r in rows),
                                              {k: casefile.literal(v) for k, v in hit[2].items()})
                    t.how = hit[3]
                    changed.setdefault(path, {})[case.id] = case
                if write and not t.verdict:
                    t.verdict = verdict
                    changed.setdefault(path, {})[case.id] = case
    for path, by_id in changed.items():
        cases = [by_id.get(c.id, c) for c in casefile.load(path)]
        with open(path, "w", encoding="utf-8") as out:
            out.write(casefile.dump(cases))
    print("%d conversions, %d not as written, %.0f s" % (total, wrong, time.time() - t0))
    return 1 if verify and wrong else 0


# ---------------------------------------------------------------- record

def escaped(v):
    """A cell of a results file."""
    if v is None:
        return "\\N"
    return v.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "\\r")


def block(case, data, who, binds, r):
    """One `%% result` block."""
    out = ["%%%% result %s %s %s" % (case.id, data, who)]
    out += ["%%%% bind %s %s" % (k, casefile.literal(v)) for k, v in binds.items()]
    if r.error:
        return out + ["%%%% error %s %s" % (r.error, r.message)]
    out.append("%% cols " + " ".join("%s:%s" % (re.sub(r"\s+", "_", c), t) for c, t in r.cols))
    return out + ["\t".join(map(escaped, row)) for row in r.rows]


def record_schema(job):
    """The result blocks of one schema's cases: {case id: [lines]}."""
    key, cases, tag = job
    arena = Arena(key[0], key[1], key[2], targets_of(cases), tag)
    base = casefile.rows_of(read(key[0], key[2] + ".data.sql"))
    out = {}
    for case in cases:
        lines = out.setdefault(case.id, [])
        arena.load(base)
        for binds in bind_sets(case)[:6]:
            lines += block(case, "base", "from", binds, arena.source(case, binds))
            for i, t in enumerate(case.targets):
                lines += block(case, "base", "to/%d" % (i + 1), binds, arena.target(case, t, binds))
        for i, t in enumerate(case.targets):
            if t.witness is None:
                continue
            binds = {k: casefile.value(v) for k, v in t.witness.binds.items()}
            arena.load(casefile.rows_of(t.witness.sql))
            a, b = arena.source(case, binds), arena.target(case, t, binds)
            how = compare.differ(a, b, case.order == "list")
            if a.error or how != t.how:
                raise SystemExit("check.py: %s to/%d: the witness gives %s, not %s" % (case.id, i + 1, a.error or how, t.how))
            lines += block(case, "witness/%d" % (i + 1), "from", binds, a)
            lines += block(case, "witness/%d" % (i + 1), "to/%d" % (i + 1), binds, b)
    return out


def record(files, jobs):
    """Write FILE's results next to it as <name>.results."""
    work = [(key, [c for _, c in items], "_r%d" % i) for i, (key, items) in enumerate(groups(files).items())]
    with multiprocessing.Pool(min(jobs, len(work))) as pool:
        parts = pool.map(record_schema, work, chunksize=1)
    lines = {}
    for p in parts:
        lines.update(p)
    for path in files:
        out = ["%% sqltwin-results 1"] + ["%%%% db %s %s" % (d, DBS[d]("").version()) for d in ("oracle", "pg")]
        for c in casefile.load(path):
            out += lines[c.id]
        dst = re.sub(r"\.case$", "", path) + ".results"
        with open(dst, "w", encoding="utf-8") as f:
            f.write("\n".join(out) + "\n")
        print(dst)
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("mode", choices=["search", "verify", "record"])
    ap.add_argument("files", nargs="+")
    ap.add_argument("--n", type=int, default=300, help="data sets per schema")
    ap.add_argument("--case", action="append", help="only these cases")
    ap.add_argument("--jobs", type=int, default=3)
    ap.add_argument("--seed", default="1")
    ap.add_argument("--write", action="store_true", help="fill in verdicts and witnesses that are missing")
    a = ap.parse_args()
    if a.mode == "record":
        return record(a.files, a.jobs)
    return search(a.files, a.n, a.case, a.jobs, a.seed, a.write, a.mode == "verify")


if __name__ == "__main__":
    sys.exit(main())
