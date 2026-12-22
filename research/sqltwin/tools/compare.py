"""When two results count as the same (../FORMAT.md, "같음의 기준")."""
import decimal

CLASS = {}
for cls, names in {
    "num": "number int2 int4 int8 numeric float4 float8 binary_double binary_float binary_integer",
    "text": "varchar2 char nvarchar2 nchar clob nclob long varchar text bpchar name",
    "time": "date timestamp timestamptz timestampltz",
    "ivl": "interval_ds interval_ym interval",
    "bool": "bool boolean",
    "raw": "raw blob long_raw bytea",
}.items():
    for n in names.split():
        CLASS[n] = cls

TWELVE = decimal.Context(prec=12)
RANK = ["empty", "type", "order", "rows", "error"]


def same_number(a, b):
    """Equal to 15 significant digits."""
    if a == b:
        return True
    try:
        x, y = decimal.Decimal(a), decimal.Decimal(b)
    except decimal.InvalidOperation:
        return False
    if not (x.is_finite() and y.is_finite()):
        return x == y
    return x == y or abs(x - y) <= max(abs(x), abs(y)) * decimal.Decimal("1e-15")


def cell(a, ta, b, tb):
    """None when equal, else how they differ: empty, type or rows."""
    if a is None or b is None:
        if a is b:
            return None
        return "empty" if (a or "") == (b or "") else "rows"
    if ta == tb:
        if ta == "num":
            return None if same_number(a, b) else "rows"
        return None if a == b else "rows"
    if {ta, tb} == {"num", "text"}:
        try:
            return "type" if same_number(a.strip(), b.strip()) else "rows"
        except decimal.InvalidOperation:
            return "rows"
    return "type"


def sort_key(row, classes):
    """Order rows so that equal ones meet: `''` next to NULL, numbers to 12 digits."""
    out = []
    for v, c in zip(row, classes):
        if v is None or v == "":
            out.append((0, "", ""))
        else:
            try:
                out.append((1, "", format(decimal.Decimal(v.strip()).normalize(TWELVE), "f")))
            except decimal.InvalidOperation:
                out.append((1, "", v))
    return out


def worst(kinds):
    """The most serious of several ways to differ."""
    kinds = [k for k in kinds if k]
    return max(kinds, key=RANK.index) if kinds else None


def rows_differ(ra, ca, rb, cb):
    """How two row lists of the same length differ, position by position."""
    kind = None
    for x, y in zip(ra, rb):
        if len(x) != len(y):
            return "rows"
        for i in range(len(x)):
            k = cell(x[i], ca[i], y[i], cb[i])
            if k and (kind is None or RANK.index(k) > RANK.index(kind)):
                kind = k
                if k == "rows":
                    return k
    return kind


def differ(a, b, ordered):
    """None when result `b` equals the original's result `a`, else empty, type, order, rows or error."""
    if a.error or b.error:
        return None if a.error and b.error else "error"
    ca = [CLASS.get(t, t) for _, t in a.cols]
    cb = [CLASS.get(t, t) for _, t in b.cols]
    if len(ca) != len(cb) or len(a.rows) != len(b.rows):
        return "rows"
    if a.tagged:
        ca, cb = tables(ca, a), tables(cb, b)
        kinds = []
        for t in ca:
            ra = sorted((r[1:] for r in a.rows if r[0] == t), key=lambda r: sort_key(r, ca[t]))
            rb = sorted((r[1:] for r in b.rows if r[0] == t), key=lambda r: sort_key(r, cb[t]))
            kinds.append("rows" if len(ra) != len(rb) else rows_differ(ra, ca[t], rb, cb[t]))
        return worst(kinds)
    if ordered:
        k = rows_differ(a.rows, ca, b.rows, cb)
        if k != "rows":
            return k
    ra = sorted(a.rows, key=lambda r: sort_key(r, ca))
    rb = sorted(b.rows, key=lambda r: sort_key(r, cb))
    k = rows_differ(ra, ca, rb, cb)
    return "order" if ordered and k != "rows" else k


def tables(classes, result):
    """Column classes by table for the `table.column` names of a DML result."""
    out = {}
    for (name, _), c in zip(result.cols, classes):
        out.setdefault(name.split(".")[0], []).append(c)
    return out
