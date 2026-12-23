#!/usr/bin/env python3
"""An independent reading of research/treeflat/README.md (the spec of
treeflat), in Python: JSON through the standard `json` module (numbers kept
as written with parse_int/parse_float/parse_constant), XML through
`xml.etree.ElementTree` (expat). It finds the record list, flattens it in
the three array modes and works out the column kinds, and prints the same
"dump" lines as crates/treeflat/tests/common/mod.rs, so the two can be
compared line for line.

    oracle.py dump FILE...           the dump of each file (name = last path part)
    oracle.py gen DIR N SEED         N random answers (JSON and XML) into DIR, and
                                     N more (JSON) in no known shape
    oracle.py pandas FILE...         pandas.json_normalize against this flattener
                                     on the JSON files where its rules are the same
"""

import io
import json
import os
import random
import re
import sys
import xml.etree.ElementTree as ET

MAX_EXPLODE = 10_000
XML_NS = "http://www.w3.org/XML/1998/namespace"
WS = " \t\n\r"


class Num(str):
    """A JSON number exactly as written."""


class Obj(list):
    """A JSON object or XML element: (key, value) pairs in document order."""


class Fail(Exception):
    pass


# ---------------------------------------------------------------- reading


def decode(b):
    if b.startswith(b"\xef\xbb\xbf"):
        text = b[3:].decode("utf-8")
    elif b.startswith(b"\xff\xfe"):
        text = b[2:].decode("utf-16-le", "replace")
    elif b.startswith(b"\xfe\xff"):
        text = b[2:].decode("utf-16-be", "replace")
    elif len(b) >= 4 and b[0] == 0 and b[1] != 0 and b[2] == 0 and b[1] < 0x80:
        text = b.decode("utf-16-be", "replace")
    elif len(b) >= 4 and b[0] != 0 and b[1] == 0 and b[3] == 0 and b[0] < 0x80:
        text = b.decode("utf-16-le", "replace")
    else:
        text = b.decode("utf-8")  # UnicodeDecodeError: not UTF-8
    return text[1:] if text.startswith("\ufeff") else text


def parse_json(text, notes):
    def const(s):
        notes.add("non-standard-number")
        return Num(s)

    def pairs(ps):
        keys = [k for k, _ in ps]
        if len(set(keys)) != len(keys):
            notes.add("duplicate-key")
        return Obj(ps)

    return json.loads(text, parse_int=Num, parse_float=Num, parse_constant=const,
                      object_pairs_hook=pairs, strict=False)


def parse_xml(text):
    if re.match(r"[ \t\r\n]*(<\?xml[^>]*\?>[ \t\r\n]*)?(<!--.*?-->[ \t\r\n]*)*<!DOCTYPE[ \t\r\n]+html", text, re.I | re.S):
        raise Fail("html")
    parser = ET.XMLPullParser(events=("start", "start-ns"))
    parser.feed(text)
    parser.close()
    prefix_of = {XML_NS: "xml"}
    root = None
    for ev, x in parser.read_events():
        if ev == "start-ns":
            prefix_of.setdefault(x[1], x[0])
        elif root is None:
            root = x

    def qname(n):
        if n.startswith("{"):
            uri, local = n[1:].split("}", 1)
            p = prefix_of[uri]
            return p + ":" + local if p else local
        return n

    def conv(el):
        attrs = [("@" + qname(k), v) for k, v in el.attrib.items()]
        kids = list(el)
        text = (el.text or "") + "".join(c.tail or "" for c in kids)
        if not attrs and not kids:
            return text
        out = Obj(attrs)
        groups = {}
        for c in kids:
            groups.setdefault(qname(c.tag), []).append(conv(c))
        for k, vs in groups.items():
            out.append((k, vs[0] if len(vs) == 1 else list(vs)))
        if text.strip(WS):
            out.append(("#text", text if not kids else text.strip(WS)))
        return out

    name = qname(root.tag)
    if name.lower() == "html":
        raise Fail("html")
    return Obj([(name, conv(root))])


def read_doc(b):
    """(format, tree, notes) or raises: not UTF-8, not JSON/XML, a syntax error."""
    text = decode(b)
    body = text.lstrip(WS)
    notes = set()
    if not body:
        raise Fail("empty")
    if body[0] == "<":
        return "xml", parse_xml(text), notes
    if body[0] in "{[":
        return "json", parse_json(text, notes), notes
    raise Fail("not json or xml")


# ---------------------------------------------------------------- tree


def entries(n):
    """Each key once, first place, last value."""
    if not isinstance(n, Obj):
        return []
    out, at = [], {}
    for k, v in n:
        if k in at:
            out[at[k]] = (k, v)
        else:
            at[k] = len(out)
            out.append((k, v))
    return out


def get(n, k):
    if isinstance(n, Obj):
        for kk, v in reversed(n):
            if kk == k:
                return v
    return None


def has(n, k):
    return isinstance(n, Obj) and any(kk == k for kk, _ in n)


def scalar_text(v):
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, str):
        return v
    return None


def is_ws(v):
    return isinstance(v, str) and not isinstance(v, Num) and v.strip(WS) == ""


def show_path(p):
    if not p:
        return "$"
    out = []
    for i, s in enumerate(p):
        if isinstance(s, int):
            out.append("[%d]" % s)
            continue
        k = "".join("\\" + c if c in ".[]\\" or (i == 0 and j == 0 and c == "$") else c for j, c in enumerate(s))
        out.append(("." if i > 0 else "") + k)
    return "".join(out)


def find(root, p):
    at = root
    for s in p:
        if isinstance(s, int):
            if not isinstance(at, list) or isinstance(at, Obj) or s >= len(at):
                return None
            at = at[s]
        else:
            if not isinstance(at, Obj) or not has(at, s):
                return None
            at = get(at, s)
    return at


def is_arr(v):
    return isinstance(v, list) and not isinstance(v, Obj)


# ---------------------------------------------------------------- records

RECORD_NAMES = set("item items row rows record records list data result results entry entries".split())
WRAPPERS = set("response body msgbody content contents payload output".split())
COUNTS = set("""totalcount listtotalcount totcount totalcnt totcnt total count currentcount matchcount itemcount
    pageablecount page pageno pagenum pageindex currentpage pagecount totalpage totalpages startpage perpage pagesize
    numofrows countperpage display start isend datatype apiversion querytime lastbuilddate""".split())
RESULTS = set("resultcode resultmsg resultmessage headercd headermsg errorcode errormessage err errmsg".split())


def bare_name(k):
    return "".join(c.lower() if c.isascii() else c for c in k.split(":")[-1] if c not in "@_")


def record_name(k):
    return bare_name(k) in RECORD_NAMES or bare_name(k).endswith("list")


def record_path(root, p):
    if len(entries(root)) == 1:
        p = p[1:]
    return not p or (record_name(p[-1]) and all(record_name(k) or bare_name(k) in WRAPPERS for k in p[:-1]))


def is_value(v):
    t = scalar_text(v)
    return t is not None and t.strip(WS) != ""


def well(v):
    t = scalar_text(v).strip(WS)
    return set(t) == {"0"} or t in ("INFO-000", "200") or t.lower() in ("ok", "success", "true")


def about_answer(pairs, k, v, strict=False):
    """Is the value `v` of `k`, one of an object's `pairs`, about the answer?"""
    k = bare_name(k)
    if k in COUNTS or k in RESULTS:
        return True
    codes = [x for y, x in pairs if bare_name(y) in ("code", "status") and is_value(x)]
    if k in ("message", "msg"):
        return bool(codes) and (not strict or all(well(x) for x in codes))
    if k in ("code", "status"):
        said = any(bare_name(y) in ("message", "msg") and is_value(x) for y, x in pairs)
        return well(v) or (said and not strict)
    return k == "success" and well(v)


def holds_data(n):
    if isinstance(n, Obj):
        e = entries(n)
        return any(holds_data(v) if isinstance(v, list) else is_value(v) and not about_answer(e, k, v) for k, v in e)
    if is_arr(n):
        return any(holds_data(v) if isinstance(v, list) else is_value(v) for v in n)
    return False


def data_values(n):
    """The keys of an object whose values (not objects or arrays) are data."""
    e = entries(n)
    return [k for k, v in e if is_value(v) and not about_answer(e, k, v)]


def outside(n, at, records, out):
    """What is data in `n` and not in the records, as paths."""
    if at == records:
        return
    if isinstance(n, Obj):
        e = entries(n)
        for k, v in e:
            if isinstance(v, list) or (is_value(v) and not about_answer(e, k, v, True)):
                outside(v, at + [k], records, out)
    elif is_arr(n):
        if records is not None and records[:len(at)] == at:
            for i, v in enumerate(n):
                outside(v, at + [i], records, out)
        elif holds_data(n):
            out.append("%s(%d)" % (show_path(at), len(n)))
    elif is_value(n):
        out.append(show_path(at))


def arrays(n, at, out):
    if is_arr(n):
        out.append((list(at), n))
    elif isinstance(n, Obj):
        for k, v in entries(n):
            arrays(v, at + [k], out)


def items_rule(items, p):
    if is_arr(items):
        return p, "list"
    if isinstance(items, Obj):
        if not items:
            return None, "empty"
        if has(items, "item"):
            return item_rule(get(items, "item"), p + ["item"])
        e = entries(items)
        if len(e) == 1 and not e[0][0].startswith("@"):
            return item_rule(e[0][1], p + [e[0][0]])
        return p, "single"
    if items is None or is_ws(items):
        return None, "empty"
    return p, "single"


def item_rule(item, p):
    if is_arr(item):
        return p, "list"
    if item is None or is_ws(item):
        return None, "empty"
    return p, "single"


def data_beside(n, key):
    """Does an object hold data under another key than `key`?"""
    e = entries(n)
    return any(k != key and (holds_data(v) if isinstance(v, list) else is_value(v) and not about_answer(e, k, v)) for k, v in e)


def auto(root, cands):
    r = get(root, "response") if isinstance(root, Obj) else None
    base, bp = (r, ["response"]) if isinstance(r, Obj) else (root, [])
    if has(base, "body"):
        body = get(base, "body")
        if has(body, "items"):
            return items_rule(get(body, "items"), bp + ["body", "items"])
        if has(body, "item"):
            return item_rule(get(body, "item"), bp + ["body", "item"])
        return search(root, bp + ["body"], cands)
    if has(base, "header") and not data_beside(base, "header"):
        return None, "empty"
    if isinstance(root, Obj):
        e = entries(root)
        if len(e) == 1:
            k, v = e[0]
            if has(v, "row") or has(v, "RESULT") or has(v, "list_total_count"):
                if has(v, "row"):
                    return item_rule(get(v, "row"), [k, "row"])
                return None, "empty"
            for i, (name, x) in enumerate(head_and_row(root)):
                if name == "row":
                    return [k, i, "row"], "list"
            if head_and_row(root):
                return None, "empty"
        if has(root, "RESULT") and not data_beside(root, "RESULT"):
            return None, "empty"
        if is_arr(get(root, "data")) and any(has(root, k) for k in ("totalCount", "currentCount", "matchCount", "perPage")):
            return ["data"], "list"
        if not holds_data(root) and not cands:
            return [], "whole"
    return search(root, [], cands)


def head_and_row(root):
    """[("head", array), ("row", array), ...] of {ServiceName: [{head: [...]}, {row: [...]}]}, else []."""
    e = entries(root)
    if len(e) != 1 or not is_arr(e[0][1]):
        return []
    parts = [entries(x) for x in e[0][1]]
    if all(len(x) == 1 and x[0][0] in ("head", "row") and is_arr(x[0][1]) for x in parts):
        return [x[0] for x in parts]
    return []


def search(root, at, cands):
    """Rules 5 to 7 in the node at the path `at`."""
    n = find(root, at)
    if is_arr(n):
        return at, "list"
    cands = [(p, a) for p, a in cands if p[:len(at)] == at]
    lists = []
    for p, a in cands:
        objs = sum(isinstance(x, Obj) for x in a)
        if a and 2 * sum(isinstance(x, list) for x in a) >= len(a):
            lists.append((record_path(root, p), objs * 2 >= len(a), len(a), -len(p), p))
    best = max(lists, key=lambda x: x[:4]) if lists else None  # max keeps the first of equals
    if not (best and best[0]):
        for p, a in cands:
            if not a and record_path(root, p) and not data_values(find(root, p[:-1])):
                return None, "empty"
    if best:
        return best[4], "list"
    return one_record(n, at)


def one_record(at, path):
    if not holds_data(at):
        return None, "empty"
    e = entries(at)
    if len(e) == 1 and isinstance(e[0][1], Obj):
        path, at = path + [e[0][0]], e[0][1]
    for k, v in entries(at):
        if record_name(k) and isinstance(v, Obj) and holds_data(v):
            path, at = path + [k], v
            break
    while isinstance(at, Obj):
        e = entries(at)
        full = [(k, v) for k, v in e if (holds_data(v) if isinstance(v, list) else is_value(v) and not about_answer(e, k, v))]
        if len(full) != 1 or not isinstance(full[0][1], list):
            break
        path, at = path + [full[0][0]], full[0][1]
    return path, "list" if is_arr(at) else "whole"


def objects(root, skip=None):
    """The objects outside arrays, breadth first (those in `head` arrays after the root): (object, its key, depth)."""
    level = [(root, None, 0)] + [(x, None, 1) for name, a in head_and_row(root) if name == "head" for x in a]
    while level:
        level = [x for x in level if x[0] is not skip]
        yield from level
        level = [(v, k.split(":")[-1], depth + 1) for n, _, depth in level for k, v in entries(n) if isinstance(v, Obj)]


COUNT_FIELDS = {"totalcount": "totalCount", "listtotalcount": "totalCount", "totcount": "totalCount",
                "totalcnt": "totalCount", "totcnt": "totalCount", "pageno": "pageNo", "pagenum": "pageNo",
                "pageindex": "pageNo", "currentpage": "pageNo", "numofrows": "numOfRows", "pagesize": "numOfRows",
                "countperpage": "numOfRows"}


def header(root, skip):
    """The fields of §5.4, and `numbers`: the code's numbers are data.go.kr's."""
    h = {}
    for n, parent, depth in objects(root, skip):
        e = [(k.split(":")[-1], v) for k, v in entries(n)]
        names = {"resultCode": "resultCode", "headerCd": "resultCode", "resultMsg": "resultMsg", "resultMessage": "resultMsg",
                 "headerMsg": "resultMsg"}
        names.update({k: COUNT_FIELDS[bare_name(k)] for k, _ in e if bare_name(k) in COUNT_FIELDS})
        if parent == "RESULT":
            names.update({"CODE": "resultCode", "MESSAGE": "resultMsg", "MSG": "resultMsg"})
        if depth == 0:
            names.update({"page": "pageNo", "perPage": "numOfRows"})
        for code, message in (("errorCode", "errorMessage"), ("err", "errMsg")):
            if {code, message} <= {k for k, v in e if is_value(v)}:
                names.update({code: "resultCode", message: "resultMsg"})
        for k, v in e:
            t = scalar_text(v)
            if t is not None and k in names and names[k] not in h:
                h[names[k]] = t
                if names[k] == "resultCode":
                    h["numbers"] = k in ("resultCode", "CODE") and parent != "msgHeader"
    return h


def result_without_header(root):
    """The code and message of an answer that holds no data and has no result code of a known name."""
    for n, _, _ in objects(root):
        e = {}
        for k, v in entries(n):
            if is_value(v):
                e.setdefault(bare_name(k), scalar_text(v))
        code, message = e.get("code", e.get("status")), e.get("message", e.get("msg"))
        if code is not None and message is not None:
            return {"resultCode": code, "resultMsg": message}
    return {}


def code_no_data(hd):
    c = hd["resultCode"].strip(WS)
    return c == "INFO-200" or (hd.get("numbers", False) and c.isascii() and c.isdigit() and int(c) == 3)


def says_no_data(message):
    if re.search("(?<![A-Z])NO[ _]*DATA(?![A-Z])", message, re.I | re.A):
        return True
    m = "".join(c for c in message if c not in WS)
    return re.search("(데이터|데이타|자료|결과)[가이는은]?(없|존재하지않)", m) is not None


def locate(root, want):
    """(path, records, header, api error code, rules)"""
    rules = set()
    cands = []
    arrays(root, [], cands)
    gw = get(root, "OpenAPI_ServiceResponse") if isinstance(root, Obj) else None
    if has(root, "OpenAPI_ServiceResponse"):
        h = get(gw, "cmmMsgHeader") if has(gw, "cmmMsgHeader") else gw

        def text(k):
            t = scalar_text(get(h, k)) if has(h, k) else None
            return t.strip(WS) if t is not None else None
        err, auth, reason = text("errMsg"), text("returnAuthMsg"), text("returnReasonCode")
        code = reason if reason is not None else (auth if auth is not None else "?")
        hd = {}
        if reason is not None:
            hd["resultCode"] = reason
        if auth is not None or err is not None:
            hd["resultMsg"] = auth if auth is not None else err
        return None, [], hd, code, {"api-error"}
    if want is not None:
        node = find(root, want)
        if node is None:
            raise Fail("path not found")
        path = want
        shape = "list" if is_arr(node) else ("empty" if node is None or is_ws(node) else "single")
    else:
        path, shape = auto(root, cands)
    if want == [] and isinstance(root, Obj):
        shape = "whole"
    node = find(root, path) if path is not None else None
    records = [] if path is None or shape == "empty" else list(node) if shape == "list" else [node]
    hd = header(root, node if path is not None else None)
    if "resultCode" not in hd and shape == "whole":
        own = header(node, None)
        if "resultCode" in own:
            hd.pop("resultMsg", None)
            hd.update((k, own[k]) for k in ("resultCode", "resultMsg", "numbers") if k in own)
    if "resultCode" not in hd and not holds_data(root):
        hd.update(result_without_header(root))
    err = None
    none = False
    code = hd.get("resultCode")
    if code is not None and code.strip(WS) != "" and not well(code):
        none = code_no_data(hd) or ((not records or shape == "whole") and says_no_data(hd.get("resultMsg", "")))
        if not none:
            err = code.strip(WS)
            rules.add("api-error")
    if shape == "whole" and (none and want is None if holds_data(root) else code is not None):
        path, records = None, []
    if records and shape != "list" and want is None and isinstance(node, Obj):
        if [s for s in path if not isinstance(s, int)][-1:] in (["item"], ["row"], ["items"]):
            rules.add("single-record-object")
    if err is None and not records:
        rules.add("no-data")
    if err is None and records and "totalCount" in hd:
        t = hd["totalCount"].strip(WS)
        if t.isascii() and t.isdigit() and len(records) < int(t):
            rules.add("partial-page")
    if want is None and (err is None or records) and holds_data(root):
        out = []
        outside(root, [], path, out)
        if out:
            rules.add("outside-list")
    return path, records, hd, err, rules


# ---------------------------------------------------------------- flattening


def cell(v):
    if v is None:
        return ("z", "")
    if isinstance(v, bool):
        return ("b", "true" if v else "false")
    if isinstance(v, Num):
        return ("n", str(v))
    return ("s", v)


def join_key(prefix, k):
    return prefix + "." + k if prefix else k


class Flat:
    def __init__(self, mode, bare):
        self.mode, self.bare = mode, bare
        self.rules = set()

    def name(self, prefix):
        return prefix if prefix else self.bare

    def one(self, n, prefix, row):
        if isinstance(n, Obj):
            for k, v in entries(n):
                self.one(v, join_key(prefix, k), row)
        elif is_arr(n):
            if self.mode == "join":
                self.join(n, prefix, row)
            else:
                for i, v in enumerate(n):
                    self.one(v, prefix + "[%d]" % i, row)
        else:
            row.append((self.name(prefix), cell(n)))

    def join(self, items, prefix, row):
        if not items:
            return
        parts = []
        for v in items:
            r = []
            self.one(v, prefix, r)
            d = {}
            for c, x in r:
                d[c] = x  # dict: first place, last value
            parts.append(d)
        if len(parts) == 1:
            row.extend(parts[0].items())
            return
        order = list(dict.fromkeys(c for p in parts for c in p))
        slots = len(order) * len(parts)
        if slots > MAX_EXPLODE and slots > 2 * sum(len(p) for p in parts):
            # Mostly empty parts: the array is numbered as in index mode.
            self.rules.add("join-capped")
            mode, self.mode = self.mode, "index"
            for i, v in enumerate(items):
                self.one(v, prefix + "[%d]" % i, row)
            self.mode = mode
            return
        for c in order:
            row.append((c, ("s", ";".join(p[c][1] if c in p else "" for p in parts))))

    def count(self, n):
        if isinstance(n, Obj):
            p = 1
            for _, v in entries(n):
                p *= self.count(v)
                if p > MAX_EXPLODE:
                    return MAX_EXPLODE + 1
            return p
        if is_arr(n) and n:
            s = 0
            for v in n:
                s += self.count(v)
                if s > MAX_EXPLODE:
                    return MAX_EXPLODE + 1
            return s
        return 1

    def capped(self, n, prefix):
        self.rules.add("explode-capped")
        r = []
        mode, self.mode = self.mode, "index"
        self.one(n, prefix, r)
        self.mode = mode
        return r

    def many(self, n, prefix):
        if isinstance(n, Obj):
            acc = [[]]
            for k, v in entries(n):
                p = join_key(prefix, k)
                if len(acc) * self.count(v) > MAX_EXPLODE:
                    child = [self.capped(v, p)]
                else:
                    child = self.many(v, p)
                acc = [a + c for a in acc for c in child]
            return acc
        if is_arr(n):
            if not n:
                return [[]]
            if self.count(n) > MAX_EXPLODE:
                return [self.capped(n, prefix)]
            out = []
            for v in n:
                out.extend(self.many(v, prefix))
            return out
        return [[(self.name(prefix), cell(n))]]


def flatten(records, mode, bare):
    f = Flat(mode, bare)
    rows = []
    for r in records:
        if mode == "explode":
            many = f.many(r, "")
        else:
            one = []
            f.one(r, "", one)
            many = [one]
        for row in many:
            d = {}
            for c, x in row:
                if c in d:
                    f.rules.add("same-column")
                d[c] = x
            rows.append(d)
    columns = []
    seen = set()
    for d in rows:
        for c in d:
            if c not in seen:
                seen.add(c)
                columns.append(c)
    return columns, rows, f.rules


# ---------------------------------------------------------------- kinds

NUM = re.compile(r"[+-]?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?(?:[eE][+-]?\d+)?", re.ASCII)
ENDS = ("cd", "code", "id", "no", "seq", "dong", "tel", "phone", "fax", "zip", "date", "dt", "ymd", "ym")
STARTS = ("tel", "zip", "phone")
HAS = ("code", "jibun", "bonbun", "bubun", "regno", "bizno", "serial", "ymd", "postno", "zipno", "version", "코드", "번호",
       "우편", "전화", "팩스", "휴대", "법정동", "지번", "본번", "부번", "사업자", "주민", "계좌", "카드", "일자", "날짜", "연월",
       "년월", "버전", "아이디")


def code_like(name):
    last = name.split(".")[-1].split("[")[0].lstrip("@")
    s = "".join(c.lower() if c.isascii() else c for c in last)
    return s.endswith(ENDS) or s.startswith(STARTS) or any(h in s for h in HAS)


def as_written(cells):
    """Do numbers written as text lose what they mean? `cells`: (kind, text) of every value, all numbers."""
    texts = [t for k, t in cells if k == "s"]
    signs = {t[0] for _, t in cells} & {"+", "-"}
    return (signs == {"+"}
            or (any("," in t for t in texts) and any(re.match(r"[+-]?\d{4}", t) for t in texts))
            or (len(texts) == len(cells) and any(t.endswith(".10") for t in texts)
                and all(re.fullmatch(r"(19|20)\d\d\.(0?[1-9]|1[0-2])", t, re.ASCII) for t in texts)))


def kind(name, cells):
    num = text = zero = long_ = False
    values = []
    for k, t in cells:
        t = t.strip(WS)
        if k == "z" or t == "" or t == "-":
            continue
        if k == "b":
            text = True
            continue
        if not NUM.fullmatch(t) or (k == "s" and re.fullmatch(r"[+-]?[\d,]+[eE]\d+", t, re.ASCII)):
            text = True
            continue
        num = True
        values.append((k, t))
        body = t.lstrip("+-")
        if re.search("[eE]", body):
            mant, exp = re.split("[eE]", body, maxsplit=1)
        else:
            mant, exp = body, ""
        ip, _, fp = mant.partition(".")
        ip = ip.replace(",", "")
        if len(ip) > 1 and ip.startswith("0"):
            zero = True
        sig = len(ip.lstrip("0")) + len(fp) if ip.lstrip("0") else len(fp.lstrip("0"))
        e = exp.lstrip("+-").lstrip("0")
        if sig > 15 or len(e) > 3 or (e and int(e) > 300):
            long_ = True
    if not num:
        return "text"
    if text:
        return "text:mixed"
    if zero:
        return "text:leading-zero"
    if long_:
        return "text:long-number"
    if as_written(values):
        return "text:as-written"
    if code_like(name):
        return "text:code-like"
    return "number"


# ---------------------------------------------------------------- dump


def esc(s):
    return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "\\r")


def dump(name, b):
    out = ["=== " + name]
    try:
        fmt, root, notes = read_doc(b)
        path, records, hd, err, rules = locate(root, None)
    except (Fail, ValueError, ET.ParseError, UnicodeDecodeError, RecursionError):
        out.append("!error")
        return out
    out.append("format\t" + fmt)
    out.append("path\t" + (show_path(path) if path is not None else "-"))
    out.append("records\t%d" % len(records))
    out.append("header\t" + "\t".join(esc(hd[k]) if k in hd else "~" for k in ("resultCode", "resultMsg", "totalCount", "pageNo", "numOfRows")))
    out.append("error\t" + (esc(err) if err is not None else "-"))
    bare = next((s for s in reversed(path or []) if not isinstance(s, int)), "value")
    all_rules = set(rules) | (notes & {"duplicate-key"})
    tables = []
    for mode in ("index", "join", "explode"):
        cols, rows, frules = flatten(records, mode, bare)
        if mode == "index":
            all_rules |= frules & {"same-column"}
        tables.append((mode, cols, rows))
    out.append("rules\t" + (",".join(sorted(all_rules)) if all_rules else "-"))
    for mode, cols, rows in tables:
        out.append("mode\t" + mode)
        out.append("columns" + "".join("\t" + esc(c) for c in cols))
        out.append("kinds" + "".join("\t" + kind(c, [r[c] for r in rows if c in r]) for c in cols))
        for r in rows:
            out.append("row" + "".join("\t" + ("%s:%s" % (r[c][0], esc(r[c][1])) if c in r else "~") for c in cols))
    return out


# ---------------------------------------------------------------- random answers

WORDS = ["가", "한글", "서울특별시 종로구", "  82,500", "00123", "1e999", "12345678901234567890", "0.1000", "-", "",
         "강수없음", "a\"b", "back\\slash", "tab\there", "줄\n바꿈", "😀", "é", "<&>", "x y", "NORMAL SERVICE.", "-0",
         "1,234", "+3", "0500", "20240101", " 7 ", "true", "null"]
KEYS = ["item", "addr", "code", "sggCd", "dealAmount", "법정동코드", "fcstValue", "name", "a.b", "pm10Value", "x", "tags",
        "nodeid", "baseDate", "floor", "list", "val", "이름", "data", "row"]
NUMS = ["0", "-0", "42", "00123x", "1e999", "12345678901234567890", "0.1000", "-3.5E-7", "1.5", "007"]


def rnd_scalar(rng):
    r = rng.random()
    if r < 0.5:
        return rng.choice(WORDS)
    if r < 0.8:
        n = rng.choice(NUMS)
        return Num(n) if n.replace("-", "").replace(".", "").replace("e", "").replace("E", "").isdigit() and not n.startswith("00") and not n.startswith("-00") else n
    if r < 0.9:
        return rng.choice([True, False])
    return None


def rnd_value(rng, depth, arrays=True):
    r = rng.random()
    if depth > 3 or r < 0.55:
        return rnd_scalar(rng)
    if r < 0.8 or not arrays:
        return Obj((rng.choice(KEYS), rnd_value(rng, depth + 1, arrays)) for _ in range(rng.randint(0 if arrays else 1, 4)))
    return [rnd_value(rng, depth + 1) for _ in range(rng.randint(0, 3))]


def rnd_record(rng, arrays=True):
    """A record; without arrays (and empty objects), pandas flattens it by the same rules."""
    return Obj((rng.choice(KEYS if arrays else [k for k in KEYS if "." not in k]), rnd_value(rng, 1, arrays))
               for _ in range(rng.randint(1, 6)))


def to_json(v, rng):
    if isinstance(v, Obj):
        return "{" + ",".join(json.dumps(k, ensure_ascii=rng.random() < 0.3) + ":" + to_json(x, rng) for k, x in v) + "}"
    if isinstance(v, list):
        return "[" + ",".join(to_json(x, rng) for x in v) + "]"
    if isinstance(v, Num):
        return str(v)
    if isinstance(v, bool):
        return "true" if v else "false"
    if v is None:
        return "null"
    s = json.dumps(v, ensure_ascii=rng.random() < 0.3)
    if "\\" not in v and rng.random() < 0.1:
        s = s.replace("\\t", "\t")  # a raw tab: not JSON, read anyway
    return s


def xml_text(s, rng):
    out = []
    for c in s:
        if c == "&":
            out.append("&amp;")
        elif c == "<":
            out.append("&lt;")
        elif c == ">" and (rng.random() < 0.5 or "]]>" in s):
            out.append("&gt;")
        elif c == "\r":
            out.append("&#13;")
        elif ord(c) > 0x7f and rng.random() < 0.1:
            out.append("&#%d;" % ord(c) if rng.random() < 0.5 else "&#x%X;" % ord(c))
        else:
            out.append(c)
    t = "".join(out)
    if "]]>" not in s and "\r" not in s and rng.random() < 0.15:
        return "<![CDATA[" + s + "]]>"
    return t


XML_KEYS = ["item", "addr", "code", "sggCd", "dealAmount", "법정동코드", "fcstValue", "name", "pm10Value", "x", "tags",
            "nodeid", "baseDate", "floor", "list", "val", "이름", "data", "ns1:val"]


def rnd_xml(rng, name, depth):
    """An element: (text of it, without the namespace declarations)."""
    attrs = ""
    if rng.random() < 0.2:
        for a in rng.sample(["id", "unit", "ns1:kind", "lang"], rng.randint(1, 2)):
            v = rng.choice(WORDS).replace("\r", "")
            q = '"' if rng.random() < 0.7 else "'"
            vv = v.replace("&", "&amp;").replace("<", "&lt;").replace(q, "&quot;" if q == '"' else "&apos;").replace("\t", "&#9;").replace("\n", "&#10;" if rng.random() < 0.5 else "\n")
            attrs += " %s=%s%s%s" % (a, q, vv, q)
    if depth > 2 or rng.random() < 0.6:
        if rng.random() < 0.1:
            return "<%s%s/>" % (name, attrs)
        body = xml_text(str(rnd_scalar(rng) or ""), rng)
        if rng.random() < 0.05:
            body = body + "<!-- c -->" if "CDATA" not in body else body
        return "<%s%s>%s</%s>" % (name, attrs, body, name)
    kids = []
    for _ in range(rng.randint(1, 4)):
        k = rng.choice(XML_KEYS)
        kids.append(rnd_xml(rng, k, depth + 1))
        if rng.random() < 0.2:
            kids.append(rnd_xml(rng, k, depth + 1))
    sep = rng.choice(["", "\n", "\n  ", "\r\n"])
    mixed = xml_text(rng.choice(["", "", "", "섞인 글"]), rng)
    return "<%s%s>%s%s%s</%s>" % (name, attrs, sep, sep.join(kids), mixed + sep, name)


def gen_json(rng, i):
    shape = rng.randint(0, 5)
    arrays = rng.random() < 0.6
    recs = [rnd_record(rng, arrays) for _ in range(rng.randint(0, 6))]
    total = len(recs) + (rng.randint(0, 20) if rng.random() < 0.3 else 0)
    code = rng.choice(["00"] * 8 + ["03", "30", "22", "INFO-000"])
    if shape <= 2:
        if len(recs) == 1 and rng.random() < 0.6:
            items = Obj([("item", recs[0])])
        elif not recs and rng.random() < 0.5:
            items = ""
        else:
            items = Obj([("item", recs)]) if rng.random() < 0.8 else recs
        body = Obj([("items", items), ("numOfRows", Num("10")), ("pageNo", Num("1")), ("totalCount", Num(str(total)))])
        v = Obj([("response", Obj([("header", Obj([("resultCode", code), ("resultMsg", "NORMAL SERVICE.")])), ("body", body)]))])
    elif shape == 3:
        v = Obj([("currentCount", Num(str(len(recs)))), ("data", recs), ("page", Num("1")), ("perPage", Num("10")),
                 ("totalCount", Num(str(total)))])
    elif shape == 4:
        v = Obj([("SvcName", Obj([("list_total_count", Num(str(total))),
                                  ("RESULT", Obj([("CODE", "INFO-000"), ("MESSAGE", "정상 처리되었습니다")])),
                                  ("row", recs)]))])
    else:
        v = recs if rng.random() < 0.5 else Obj([("meta", Obj([("n", Num(str(len(recs))))])), ("list", recs)])
    text = to_json(v, rng)
    if rng.random() < 0.2:
        text = text.replace(",", ", ").replace(":", ": ")
    return text


def gen_xml(rng, i):
    n = rng.randint(0, 5)
    total = n + (rng.randint(0, 20) if rng.random() < 0.3 else 0)
    code = rng.choice(["00"] * 8 + ["03", "30", "INFO-000"])
    items = "".join(rnd_xml(rng, "item", 1) for _ in range(n))
    ns = rng.choice([' xmlns:ns1="urn:x"', ' xmlns="urn:d" xmlns:ns1="urn:x"'])
    decl = rng.choice(["", '<?xml version="1.0" encoding="UTF-8"?>\n', '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'])
    items_el = "<items>%s</items>" % items if n or rng.random() < 0.5 else "<items/>"
    if rng.random() < 0.5:
        doc = ("%s<response%s><header><resultCode>%s</resultCode><resultMsg>NORMAL SERVICE.</resultMsg></header>"
               "<body>%s<numOfRows>10</numOfRows><pageNo>1</pageNo><totalCount>%d</totalCount></body></response>"
               % (decl, ns, code, items_el, total))
    else:
        doc = "%s<rows%s>%s</rows>" % (decl, ns, "".join(rnd_xml(rng, "row", 1) for _ in range(n)))
    if rng.random() < 0.2:
        doc = doc.replace("><", ">\n  <")
    return doc


# Names §5 of the spec knows, and names it does not.
FREE_KEYS = ["response", "header", "body", "content", "result", "data", "list", "dataList", "items", "item", "rows", "ns2:row",
             "head", "row", "RESULT", "CODE", "MESSAGE", "MSG", "msgHeader", "headerCd", "headerMsg", "resultCode", "resultMsg",
             "errorCode", "errorMessage", "err", "errMsg", "code", "status", "message", "msg", "success", "total_count", "page",
             "@page_no", "fields", "meta", "hours", "tags", "name", "baseDate"]
FREE_VALUES = ["", " ", "가", "00123", "0", "00", "03", "30", "200", "5", "OK", "INFO-000", "INFO-200", "ERROR-337",
               "데이터가 없습니다", "NO_DATA", "No database", None, True, False, Num("0"), Num("200"), Num("-401")]


# Columns of numbers and of names that look like numbers, for §7.
FREE_COLUMNS = [["2024.08", "2024.9", "2024.10", "1999.12"], ["+82", "82", "+1"], ["+300", "-150", "0"],
                ["140,144,145", "100,102", "9401", "12"], ["82,500", " 1,234.50", "500"], ["101", "1E5", "10e1"],
                ["1.0E7", "1e+07", "123456.0"], ["0.030", "12.5", "-", "", None], ["2024.10", "1895.10", "2024.75"],
                [Num("1E5"), Num("2024.10"), Num("1234"), "5,678"]]


def free_value(rng, depth):
    r = rng.random()
    if depth and (depth > 5 or r < 0.5):
        return rng.choice(FREE_VALUES)
    if not depth or r < 0.75:
        keys = [rng.choice(FREE_KEYS) for _ in range(rng.choice([0, 1, 1, 2, 3, 4]) if depth else rng.randint(1, 4))]
        return Obj((k, free_value(rng, depth + 1)) for k in keys)
    if rng.random() < 0.3:
        return [rng.choice(FREE_VALUES) for _ in range(rng.randint(0, 3))]
    return [free_value(rng, depth + 1) for _ in range(rng.randint(0, 3))]


def free_answer(rng):
    r = rng.random()
    if r < 0.5:
        return free_value(rng, 0)
    if r < 0.6:
        return Obj([("response", Obj([("header", free_value(rng, 2)), ("body", free_value(rng, 2))]))])
    if r < 0.7:
        return Obj([("header", free_value(rng, 2)), (rng.choice(FREE_KEYS), free_value(rng, 2))])
    if r < 0.8:
        return Obj([(rng.choice(["schoolInfo", "data"]), [Obj([(rng.choice(["head", "row", "row"]), free_value(rng, 2))])
                                                          for _ in range(rng.randint(1, 3))])])
    if r < 0.9:
        columns = [(k, rng.choice(FREE_COLUMNS)) for k in rng.sample(["a", "b", "c", "crtrYm", "api_version", "기준년월"], 3)]
        return [Obj((k, rng.choice(v if rng.random() < 0.95 else FREE_VALUES)) for k, v in columns) for _ in range(rng.randint(1, 5))]
    return Obj((k, rng.choice(FREE_VALUES)) for k in rng.sample(FREE_KEYS, rng.randint(1, 3)))


def gen_free(d, n, seed):
    """Answers in no known shape, or nearly one: records, or one record, among values about the answer."""
    rng = random.Random(seed)
    os.makedirs(d, exist_ok=True)
    for i in range(n):
        with open(os.path.join(d, "free-%04d.json" % i), "wb") as f:
            f.write(to_json(free_answer(rng), rng).encode("utf-8"))


def gen(d, n, seed):
    rng = random.Random(seed)
    os.makedirs(d, exist_ok=True)
    for i in range(n):
        if rng.random() < 0.5:
            name, text = "py-%04d.json" % i, gen_json(rng, i)
        else:
            name, text = "py-%04d.xml" % i, gen_xml(rng, i)
        b = text.encode("utf-8")
        r = rng.random()
        if r < 0.05:
            b = b"\xef\xbb\xbf" + b
        elif r < 0.08:
            b = b"\xff\xfe" + text.encode("utf-16-le")
        with open(os.path.join(d, name), "wb") as f:
            f.write(b)


# ---------------------------------------------------------------- pandas


def plain(v):
    if isinstance(v, Obj):
        return {k: plain(x) for k, x in entries(v)}
    if isinstance(v, list):
        return [plain(x) for x in v]
    if isinstance(v, Num):
        return str(v)
    return v


def pandas_ok(v, top=True):
    """Records pandas.json_normalize flattens by the same rules: objects of
    scalars and non-empty objects, no arrays, no '.' in keys."""
    if isinstance(v, Obj):
        if not v and not top:
            return False
        return all("." not in k and pandas_ok(x, False) for k, x in entries(v))
    return not isinstance(v, list)


def compare_pandas(files):
    import math
    import numpy as np
    import pandas as pd
    checked = cells = 0
    for path in files:
        with open(path, "rb") as f:
            b = f.read()
        try:
            fmt, root, _ = read_doc(b)
            p, records, _, err, _ = locate(root, None)
        except Exception:
            continue
        if fmt != "json" or err is not None or not records or not all(isinstance(r, Obj) and pandas_ok(r) for r in records):
            continue
        cols, rows, _ = flatten(records, "index", "value")
        df = pd.json_normalize([plain(r) for r in records], sep=".")
        # pandas puts a record's top-level values before its nested ones;
        # treeflat keeps document order. The columns and cells must match.
        if sorted(df.columns) != sorted(cols):
            sys.exit("pandas: %s: columns %s, oracle %s" % (path, list(df.columns), cols))
        for i, r in enumerate(rows):
            for c in cols:
                x = df[c].iloc[i]
                mine = r.get(c)
                # pandas (3.x stores text as str with NaN for missing) cannot
                # tell a missing key from null: both are NA here.
                if x is None or (isinstance(x, float) and math.isnan(x)):
                    want = "NA"
                elif isinstance(x, (bool, np.bool_)):
                    want = ("b", "true" if x else "false")
                else:
                    want = str(x)
                got = "NA" if mine is None or mine[0] == "z" else (mine if mine[0] == "b" else mine[1])
                if want != got:
                    sys.exit("pandas: %s row %d column %s: pandas %r, oracle %r" % (path, i, c, want, got))
                cells += 1
        checked += 1
    print("pandas %s: json_normalize agrees on %d files, %d cells" % (pd.__version__, checked, cells))


def main():
    cmd, args = sys.argv[1], sys.argv[2:]
    if cmd == "dump":
        out = io.StringIO()
        for p in args:
            with open(p, "rb") as f:
                b = f.read()
            for line in dump(os.path.basename(p), b):
                out.write(line + "\n")
        sys.stdout.buffer.write(out.getvalue().encode("utf-8"))
    elif cmd == "gen":
        gen(args[0], int(args[1]), int(args[2]))
        gen_free(args[0], int(args[1]), int(args[2]))
    elif cmd == "pandas":
        compare_pandas(args)
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
