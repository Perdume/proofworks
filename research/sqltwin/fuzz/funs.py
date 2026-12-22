"""Function by function: random arguments through the engine and through the server.

  python3 funs.py oracle|postgres [-n ROWS] [-s SEED] [-j JOBS] [-o OUT] [NAME ...]

Every row of `SPECS` is one way to write a function: the SQL over argument columns, the kinds of
the arguments, the kind of the result, and the engine's operations that stand for it. Arguments
on which the two disagree are cut down to the smallest that still disagree and printed once per
kind of difference.
"""
import argparse
import collections
import json
import multiprocessing
import os
import random
import re
import sys
from decimal import Decimal

import values as g
from wire import Err, Ivl, Runner, Time, dec, enc, plain, same, time_of

HERE = os.path.dirname(os.path.abspath(__file__))
RUNNER = os.path.join(HERE, "runner", "target", "release", "sqltwin-fuzz-runner")

# Argument generators by name: column kind and function.
ARGS = {
    "num": ("n", g.num), "tame": ("n", g.tame), "pos#": ("n", g.positive), "int": ("i", g.whole), "small": ("i", g.small),
    "at": ("i", g.pos), "fat": ("n", g.frac_pos), "nth": ("i", g.count), "wide": ("i", g.width), "dig": ("i", g.places),
    "str": ("s", g.text), "asc": ("s", g.ascii_text), "sub": ("s", g.needle), "set": ("s", g.letters), "chr": ("s", g.letter),
    "like": ("s", g.pattern), "day": ("d", g.day), "sec": ("d", g.second), "ts": ("t", g.stamp), "ivl": ("v", g.ivl),
    "dfmt": ("s", g.date_fmt), "nfmt": ("s", g.num_fmt), "ntext": ("s", g.num_text), "dtext": ("s", g.date_text),
    "tfmt": ("s", g.time_fmt), "re": ("s", g.regex), "reto": ("s", g.regex_to), "ref": ("s", g.regex_flag),
    "btext": ("s", g.bool_text), "itext": ("s", g.ivl_text),
    "same": (None, None),  # like the argument before
}


def spec(sql, args, out, eng, near=0):
    return sql, args.split(), out, eng, near


S, N, T, B, V = "sntbv"


def both(op, f):
    """A comparison over every kind of argument."""
    for a in ("str", "num", "ts", "day"):
        yield spec("{0} %s {1}" % op, a + " same", B, (f, 0, 1))


O_UNITS = ["DD", "DDD", "J", "MONTH", "MON", "MM", "YYYY", "YEAR", "YY", "Y", "SYYYY", "SYEAR", "YYY", "Q", "IW", "DAY", "DY", "D", "WW", "W", "HH", "HH24", "HH12", "MI", "RM", "CC", "IYYY", "I", "IY", "SS", "mm", "month", "Month", "XX"]
P_UNITS = ["day", "month", "year", "quarter", "week", "hour", "minute", "second", "decade", "century", "millisecond", "milliseconds", "MONTH", "days", "months", "dd", "microseconds", "millennium", "mon", "d", "xx"]

ORACLE = [
    spec("{0}+{1}", "num num", N, ("Add", 0, 1), 15), spec("{0}-{1}", "num num", N, ("Sub", 0, 1), 15), spec("{0}*{1}", "num num", N, ("Mul", 0, 1), 15),
    spec("{0}/{1}", "num num", N, ("Div", 0, 1), 15), spec("MOD({0},{1})", "num num", N, ("Mod", 0, 1)), spec("MOD({0},{1})", "int small", N, ("Mod", 0, 1)),
    spec("-{0}", "num", N, ("Neg", 0)), spec("ABS({0})", "num", N, ("Abs", 0)), spec("CEIL({0})", "num", N, ("Ceil", 0)), spec("FLOOR({0})", "num", N, ("Floor", 0)), spec("SIGN({0})", "num", N, ("Sign", 0)),
    spec("ROUND({0})", "num", N, ("Round", 0)), spec("ROUND({0},{1})", "num dig", N, ("Round", 0, 1)), spec("ROUND({0},{1})", "num fat", N, ("Round", 0, 1)),
    spec("TRUNC({0})", "num", N, ("Trunc", 0)), spec("TRUNC({0},{1})", "num dig", N, ("Trunc", 0, 1)),
    spec("POWER({0},{1})", "tame small", N, ("Power", 0, 1), 14), spec("POWER({0},{1})", "pos# tame", N, ("Power", 0, 1), 13), spec("SQRT({0})", "num", N, ("Sqrt", 0), 14),
    spec("EXP({0})", "tame", N, ("Exp", 0), 13), spec("LN({0})", "num", N, ("Ln", 0), 13), spec("LOG({0},{1})", "pos# pos#", N, ("Log", 0, 1), 12), spec("BITAND({0},{1})", "int int", N, ("BitAnd", 0, 1)),
    spec("CAST({0} AS NUMBER(5,2))", "num", N, ("Scale", 0, "#5", "#2")), spec("CAST({0} AS NUMBER(3))", "num", N, ("Scale", 0, "#3", "#0")), spec("CAST({0} AS NUMBER(10,4))", "num", N, ("Scale", 0, "#10", "#4")),
    spec("CAST({0} AS NUMBER(4,-2))", "num", N, ("Scale", 0, "#4", "#-2")), spec("CAST({0} AS NUMBER(2,4))", "num", N, ("Scale", 0, "#2", "#4")), spec("CAST({0} AS NUMBER(38,0))", "num", N, ("Scale", 0, "#38", "#0")),
    spec("{0}||{1}", "str str", S, ("Concat", 0, 1)), spec("UPPER({0})", "str", S, ("Upper", 0)), spec("LOWER({0})", "str", S, ("Lower", 0)), spec("INITCAP({0})", "str", S, ("Initcap", 0)), spec("INITCAP({0})", "asc", S, ("Initcap", 0)),
    spec("LENGTH({0})", "str", N, ("Length", 0)), spec("LENGTHB({0})", "str", N, ("LengthB", 0)),
    spec("SUBSTR({0},{1})", "str at", S, ("Substr", 0, 1)), spec("SUBSTR({0},{1},{2})", "str at at", S, ("Substr", 0, 1, 2)), spec("SUBSTR({0},{1},{2})", "str fat fat", S, ("Substr", 0, 1, 2)),
    spec("INSTR({0},{1})", "str sub", N, ("Instr", 0, 1)), spec("INSTR({0},{1},{2})", "str sub at", N, ("Instr", 0, 1, 2)), spec("INSTR({0},{1},{2},{3})", "str sub at nth", N, ("Instr", 0, 1, 2, 3)), spec("INSTR({0},{1},{2},{3})", "str sub fat fat", N, ("Instr", 0, 1, 2, 3)),
    spec("REPLACE({0},{1})", "str sub", S, ("Replace", 0, 1)), spec("REPLACE({0},{1},{2})", "str sub str", S, ("Replace", 0, 1, 2)), spec("TRANSLATE({0},{1},{2})", "str set set", S, ("Translate", 0, 1, 2)),
    spec("LPAD({0},{1})", "str wide", S, ("Lpad", 0, 1)), spec("LPAD({0},{1},{2})", "str wide sub", S, ("Lpad", 0, 1, 2)), spec("RPAD({0},{1})", "str wide", S, ("Rpad", 0, 1)), spec("RPAD({0},{1},{2})", "str wide sub", S, ("Rpad", 0, 1, 2)), spec("RPAD({0},{1},{2})", "str fat set", S, ("Rpad", 0, 1, 2)),
    spec("LTRIM({0})", "str", S, ("Ltrim", 0)), spec("LTRIM({0},{1})", "str set", S, ("Ltrim", 0, 1)), spec("RTRIM({0})", "str", S, ("Rtrim", 0)), spec("RTRIM({0},{1})", "str set", S, ("Rtrim", 0, 1)), spec("TRIM({0})", "str", S, ("Trim", 0)), spec("TRIM(BOTH {1} FROM {0})", "str chr", S, ("Trim", 0, 1)),
    spec("CHR({0})", "int", S, ("Chr", 0)), spec("ASCII({0})", "str", N, ("Ascii", 0)),
    spec("{0} LIKE {1}", "str like", B, ("Like", 0, 1)), spec("{0} LIKE {1} ESCAPE '\\'", "str like", B, ("Like", 0, 1, "=\\")), spec("{0} LIKE {1} ESCAPE '!'", "str like", B, ("Like", 0, 1, "=!")),
    spec("CAST({0} AS VARCHAR2(5 CHAR))", "str", S, ("Cut", 0, "#5")), spec("CAST({0} AS CHAR(5 CHAR))", "str", S, ("Pad", 0, "#5")),
    *both("=", "Eq"), *both("<>", "Ne"), *both("<", "Lt"), *both("<=", "Le"), *both(">", "Gt"), *both(">=", "Ge"),
    spec("DECODE({0},{1},1,0)=1", "str same", B, ("Same", 0, 1)), spec("DECODE({0},{1},1,0)=1", "num same", B, ("Same", 0, 1)), spec("NULLIF({0},{1})", "str same", S, ("Nullif", 0, 1)), spec("NULLIF({0},{1})", "num same", N, ("Nullif", 0, 1)),
    spec("GREATEST({0},{1})", "str str", S, ("Greatest", 0, 1)), spec("LEAST({0},{1},{2})", "str str str", S, ("Least", 0, 1, 2)), spec("GREATEST({0},{1},{2})", "num num num", N, ("Greatest", 0, 1, 2)), spec("LEAST({0},{1})", "sec sec", T, ("Least", 0, 1)),
    spec("{0}+{1}", "sec small", T, ("AddDays", 0, 1)), spec("{0}+{1}", "sec tame", T, ("AddDays", 0, 1)), spec("{0}-{1}/24", "sec small", T, ("AddDays", 0, ("Neg", ("Div", 1, "#24")))), spec("{0}+{1}/1440", "sec int", T, ("AddDays", 0, ("Div", 1, "#1440"))),
    spec("{0}-{1}", "sec sec", N, ("SubDays", 0, 1), 15), spec("ROUND({0}-{1},2)", "sec sec", N, ("Round", ("SubDays", 0, 1), "#2")), spec("TRUNC({0}-{1})", "sec sec", N, ("Trunc", ("SubDays", 0, 1))), spec("({0}-{1})*24*60", "sec sec", N, ("Mul", ("Mul", ("SubDays", 0, 1), "#24"), "#60"), 15),
    spec("ADD_MONTHS({0},{1})", "sec small", T, ("AddMonths", 0, 1)), spec("ADD_MONTHS({0},{1})", "sec tame", T, ("AddMonths", 0, 1)), spec("MONTHS_BETWEEN({0},{1})", "sec sec", N, ("MonthsBetween", 0, 1), 15), spec("TRUNC(MONTHS_BETWEEN({0},{1}))", "day day", N, ("Trunc", ("MonthsBetween", 0, 1))),
    spec("LAST_DAY({0})", "sec", T, ("LastDay", 0)), spec("NEXT_DAY({0},{1})", "sec small", T, ("NextDay", 0, 1)),
    spec("TRUNC({0})", "sec", T, ("TruncTime", 0)), spec("ROUND({0})", "sec", T, ("RoundTime", 0)),
    *[spec("TRUNC({0},'%s')" % u, "sec", T, ("TruncTime", 0, "=" + u)) for u in O_UNITS], *[spec("ROUND({0},'%s')" % u, "sec", T, ("RoundTime", 0, "=" + u)) for u in O_UNITS],
    *[spec("EXTRACT(%s FROM {0})" % u, "sec", N, ("Extract", "=" + u.lower(), 0)) for u in ("YEAR", "MONTH", "DAY")], *[spec("EXTRACT(%s FROM {0})" % u, "ts", N, ("Extract", "=" + u.lower(), 0)) for u in ("YEAR", "HOUR", "MINUTE", "SECOND")],
    spec("TO_CHAR({0})", "num", S, ("NumText", 0)), spec("TO_CHAR({0}/{1})", "tame tame", S, ("NumText", ("Div", 0, 1))), spec("TO_NUMBER({0})", "ntext", N, ("TextNum", 0)),
    spec("TO_CHAR({0},{1})", "sec dfmt", S, ("CharTime", 0, 1)), spec("TO_CHAR({0},{1})", "ts dfmt", S, ("CharTime", 0, 1)), spec("TO_CHAR({0},{1})", "num nfmt", S, ("CharNum", 0, 1)), spec("TO_CHAR({0},{1})", "tame nfmt", S, ("CharNum", 0, 1)),
    spec("TO_DATE({0},{1})", "by tfmt", T, ("ToTime", 0, 1, "@now")), spec("TO_DATE({0},{1})", "dtext tfmt", T, ("ToTime", 0, 1, "@now")), spec("TO_NUMBER({0},{1})", "ntext nfmt", N, ("ToNumFmt", 0, 1)),
    spec("{0}+NUMTODSINTERVAL({1},'DAY')", "sec tame", T, ("AddIvl", 0, ("MakeIvl", 1, "=day"))), spec("{0}+NUMTODSINTERVAL({1},'HOUR')", "sec small", T, ("AddIvl", 0, ("MakeIvl", 1, "=hour"))), spec("{0}-NUMTODSINTERVAL({1},'MINUTE')", "sec int", T, ("SubIvl", 0, ("MakeIvl", 1, "=minute"))),
    spec("{0}+NUMTOYMINTERVAL({1},'MONTH')", "sec small", T, ("AddIvl", 0, ("MakeIvl", 1, "=month"))), spec("{0}-NUMTOYMINTERVAL({1},'YEAR')", "sec small", T, ("SubIvl", 0, ("MakeIvl", 1, "=year"))),
    spec("REGEXP_LIKE({0},{1})", "str re", B, ("RegexLike", 0, 1)), spec("REGEXP_LIKE({0},{1},{2})", "str re ref", B, ("RegexLike", 0, 1, 2)), spec("REGEXP_SUBSTR({0},{1})", "str re", S, ("RegexSubstr", 0, 1)), spec("REGEXP_SUBSTR({0},{1},{2},{3})", "str re at nth", S, ("RegexSubstr", 0, 1, 2, 3)),
    spec("REGEXP_SUBSTR({0},'[^,]+',1,{1})", "asc nth", S, ("RegexSubstr", 0, "=[^,]+", "#1", 1)), spec("REGEXP_REPLACE({0},{1})", "str re", S, ("RegexReplace", 0, 1)), spec("REGEXP_REPLACE({0},{1},{2})", "str re reto", S, ("RegexReplace", 0, 1, 2)), spec("REGEXP_REPLACE({0},{1},{2},{3},{4})", "str re reto at nth", S, ("RegexReplace", 0, 1, 2, 3, 4)),
    spec("REGEXP_COUNT({0},{1})", "str re", N, ("RegexCount", 0, 1)), spec("REGEXP_COUNT({0},{1},{2})", "str re at", N, ("RegexCount", 0, 1, 2)), spec("REGEXP_INSTR({0},{1})", "str re", N, ("RegexInstr", 0, 1)), spec("REGEXP_INSTR({0},{1},{2},{3})", "str re at nth", N, ("RegexInstr", 0, 1, 2, 3)),
]

P_FIELDS = ["year", "month", "day", "hour", "minute", "second", "quarter", "week", "isoyear", "dow", "isodow", "doy", "epoch", "century", "decade"]
POSTGRES = [
    spec("{0}+{1}", "num num", N, ("Add", 0, 1)), spec("{0}-{1}", "num num", N, ("Sub", 0, 1)), spec("{0}*{1}", "num num", N, ("Mul", 0, 1)), spec("{0}/{1}", "num num", N, ("Div", 0, 1)), spec("{0}/{1}", "tame tame", N, ("Div", 0, 1)),
    spec("{0}::int/{1}::int", "small small", N, ("IntDiv", 0, 1)), spec("{0}%{1}", "num num", N, ("Mod", 0, 1)), spec("{0}::int%{1}::int", "small small", N, ("Mod", 0, 1)),
    spec("-{0}", "num", N, ("Neg", 0)), spec("abs({0})", "num", N, ("Abs", 0)), spec("ceil({0})", "num", N, ("Ceil", 0)), spec("floor({0})", "num", N, ("Floor", 0)), spec("sign({0})", "num", N, ("Sign", 0)),
    spec("round({0})", "num", N, ("Round", 0)), spec("round({0},{1}::int)", "num dig", N, ("Round", 0, 1)), spec("round({0}::float8)", "tame", N, ("RoundEven", 0)), spec("trunc({0})", "num", N, ("Trunc", 0)), spec("trunc({0},{1}::int)", "num dig", N, ("Trunc", 0, 1)),
    spec("power({0},{1})", "tame small", N, ("Power", 0, 1), 14), spec("power({0},{1})", "pos# tame", N, ("Power", 0, 1), 13), spec("sqrt({0})", "num", N, ("Sqrt", 0), 14), spec("exp({0})", "tame", N, ("Exp", 0), 13), spec("ln({0})", "num", N, ("Ln", 0), 13), spec("log({0},{1})", "pos# pos#", N, ("Log", 0, 1), 12), spec("log({0})", "pos#", N, ("Log", 0), 13),
    spec("{0}&{1}", "int int", N, ("BitAnd", 0, 1)), spec("{0}::int", "num", N, ("Fit32", ("Round", 0))), spec("{0}::bigint", "num", N, ("Fit64", ("Round", 0))),
    spec("{0}::numeric(5,2)", "num", N, ("Scale", 0, "#5", "#2")), spec("{0}::numeric(3)", "num", N, ("Scale", 0, "#3", "#0")), spec("{0}::numeric(10,4)", "num", N, ("Scale", 0, "#10", "#4")), spec("{0}::numeric(4,-2)", "num", N, ("Scale", 0, "#4", "#-2")), spec("{0}::numeric(2,4)", "num", N, ("Scale", 0, "#2", "#4")),
    spec("{0}||{1}", "str str", S, ("Concat", 0, 1)), spec("concat({0},{1},{2})", "str str str", S, ("ConcatAll", 0, 1, 2)), spec("concat_ws({0},{1},{2})", "sub str str", S, ("ConcatWs", 0, 1, 2)),
    spec("upper({0})", "str", S, ("Upper", 0)), spec("lower({0})", "str", S, ("Lower", 0)), spec("initcap({0})", "str", S, ("Initcap", 0)), spec("initcap({0})", "asc", S, ("Initcap", 0)), spec("length({0})", "str", N, ("Length", 0)), spec("octet_length({0})", "str", N, ("LengthB", 0)),
    spec("substr({0},{1}::int)", "str at", S, ("Substr", 0, 1)), spec("substr({0},{1}::int,{2}::int)", "str at at", S, ("Substr", 0, 1, 2)), spec("strpos({0},{1})", "str sub", N, ("Instr", 0, 1)),
    spec("replace({0},{1},{2})", "str sub str", S, ("Replace", 0, 1, 2)), spec("translate({0},{1},{2})", "str set set", S, ("Translate", 0, 1, 2)),
    spec("lpad({0},{1}::int)", "str wide", S, ("Lpad", 0, 1)), spec("lpad({0},{1}::int,{2})", "str wide sub", S, ("Lpad", 0, 1, 2)), spec("rpad({0},{1}::int,{2})", "str wide sub", S, ("Rpad", 0, 1, 2)),
    spec("ltrim({0})", "str", S, ("Ltrim", 0)), spec("ltrim({0},{1})", "str set", S, ("Ltrim", 0, 1)), spec("rtrim({0})", "str", S, ("Rtrim", 0)), spec("rtrim({0},{1})", "str set", S, ("Rtrim", 0, 1)), spec("trim({0})", "str", S, ("Trim", 0)), spec("btrim({0},{1})", "str set", S, ("Trim", 0, 1)),
    spec("left({0},{1}::int)", "str at", S, ("Left", 0, 1)), spec("right({0},{1}::int)", "str at", S, ("Right", 0, 1)), spec("reverse({0})", "str", S, ("Reverse", 0)), spec("repeat({0},{1}::int)", "str at", S, ("Repeat", 0, 1)), spec("split_part({0},{1},{2}::int)", "str sub at", S, ("SplitPart", 0, 1, 2)),
    spec("chr({0}::int)", "int", S, ("Chr", 0)), spec("ascii({0})", "str", N, ("Ascii", 0)),
    spec("{0} LIKE {1}", "str like", B, ("Like", 0, 1)), spec("{0} LIKE {1} ESCAPE ''", "str like", B, ("Like", 0, 1, "=")), spec("{0} LIKE {1} ESCAPE '!'", "str like", B, ("Like", 0, 1, "=!")), spec("{0} ILIKE {1}", "str like", B, ("ILike", 0, 1)),
    spec("({0}::varchar(5))::text", "str", S, ("Cut", 0, "#5")), spec("({0}::char(5))::text", "str", S, ("Unpad", ("Pad", 0, "#5"))),
    *both("=", "Eq"), *both("<>", "Ne"), *both("<", "Lt"), *both("<=", "Le"), *both(">", "Gt"), *both(">=", "Ge"), spec("{0} < {1}", "ivl same", B, ("Lt", 0, 1)), spec("{0} = {1}", "ivl same", B, ("Eq", 0, 1)),
    spec("{0} IS NOT DISTINCT FROM {1}", "str same", B, ("Same", 0, 1)), spec("{0} IS NOT DISTINCT FROM {1}", "num same", B, ("Same", 0, 1)), spec("nullif({0},{1})", "str same", S, ("Nullif", 0, 1)), spec("nullif({0},{1})", "num same", N, ("Nullif", 0, 1)),
    spec("greatest({0},{1})", "str str", S, ("Greatest", 0, 1)), spec("least({0},{1},{2})", "str str str", S, ("Least", 0, 1, 2)), spec("greatest({0},{1},{2})", "num num num", N, ("Greatest", 0, 1, 2)), spec("least({0},{1})", "ts ts", T, ("Least", 0, 1)),
    spec("{0}+{1}::int", "day small", T, ("AddDays", 0, 1)), spec("{0}-{1}::int", "day int", T, ("AddDays", 0, ("Neg", 1))), spec("{0}-{1}", "day day", N, ("SubDays", 0, 1)), spec("{0}-{1}", "ts ts", V, ("SubTime", 0, 1)),
    spec("{0}+{1}", "ts ivl", T, ("AddIvl", 0, 1)), spec("{0}-{1}", "ts ivl", T, ("SubIvl", 0, 1)), spec("{0}+{1}", "ivl ivl", V, ("IvlAdd", 0, 1)), spec("{0}-{1}", "ivl ivl", V, ("IvlSub", 0, 1)), spec("-{0}", "ivl", V, ("IvlNeg", 0)), spec("{0}*{1}::float8", "ivl tame", V, ("IvlMul", 0, 1)), spec("{0}/{1}::float8", "ivl tame", V, ("IvlDiv", 0, 1)),
    *[spec("{0}*interval '1 %s'" % u, "small", V, ("MakeIvl", 0, "=" + u)) for u in ("day", "month", "year", "hour", "minute", "second", "week")], *[spec("{0}*interval '1 %s'" % u, "tame", V, ("IvlMul", ("MakeIvl", "#1", "=" + u), 0)) for u in ("day", "month", "hour")],
    *[spec("date_trunc('%s',{0})" % u, "ts", T, ("DateTrunc", "=" + u, 0)) for u in P_UNITS], *[spec("extract(%s from {0})" % u, "ts", N, ("Extract", "=" + u, 0)) for u in P_FIELDS], *[spec("extract(%s from {0})" % u, "ivl", N, ("Extract", "=" + u, 0)) for u in P_FIELDS[:7] + ["epoch"]],
    spec("age({0},{1})", "ts ts", V, ("Age", 0, 1)), spec("make_date({0}::int,{1}::int,{2}::int)", "int small wide", T, ("MakeDate", 0, 1, 2)),
    spec("{0}::text", "num", S, ("NumText", 0)), spec("({0}::float8)::text", "tame", S, ("DblText", 0)), spec("{0}::text", "day", S, ("DateText", 0)), spec("{0}::text", "ts", S, ("TimeText", 0)), spec("{0}::text", "ivl", S, ("IvlText", 0)),
    spec("{0}::numeric", "ntext", N, ("TextNum", 0)), spec("{0}::int", "ntext", N, ("Fit32", ("TextInt", 0))), spec("{0}::boolean", "btext", B, ("TextBool", 0)), spec("{0}::timestamp", "dtext", T, ("TextTime", 0)), spec("{0}::date", "dtext", T, ("TextDate", 0)), spec("{0}::interval", "itext", V, ("TextIvl", 0)), spec("{0}::date", "ts", T, ("DayOf", 0)),
    spec("to_char({0},{1})", "ts dfmt", S, ("CharTime", 0, 1)), spec("to_char({0},{1})", "num nfmt", S, ("CharNum", 0, 1)), spec("to_char({0},{1})", "tame nfmt", S, ("CharNum", 0, 1)), spec("to_char({0}::int,{1})", "small nfmt", S, ("CharNum", 0, 1)),
    spec("to_date({0},{1})", "by tfmt", T, ("DayOf", ("ToTime", 0, 1, "@now"))), spec("to_timestamp({0},{1})::timestamp", "by tfmt", T, ("ToTime", 0, 1, "@now")), spec("to_date({0},{1})", "dtext tfmt", T, ("DayOf", ("ToTime", 0, 1, "@now"))), spec("to_number({0},{1})", "ntext nfmt", N, ("ToNumFmt", 0, 1)),
    spec("{0} ~ {1}", "str re", B, ("RegexLike", 0, 1)), spec("regexp_like({0},{1},{2})", "str re ref", B, ("RegexLike", 0, 1, 2)), spec("regexp_substr({0},{1})", "str re", S, ("RegexSubstr", 0, 1)), spec("regexp_substr({0},{1},{2}::int,{3}::int)", "str re at nth", S, ("RegexSubstr", 0, 1, 2, 3)),
    spec("regexp_replace({0},{1},{2})", "str re reto", S, ("RegexReplace", 0, 1, 2)), spec("regexp_replace({0},{1},{2},{3})", "str re reto ref", S, ("RegexReplace", 0, 1, 2, 3)), spec("regexp_replace({0},{1},{2},'g')", "str re reto", S, ("RegexReplace", 0, 1, 2, "=g")),
    spec("regexp_count({0},{1})", "str re", N, ("RegexCount", 0, 1)), spec("regexp_count({0},{1},{2}::int)", "str re at", N, ("RegexCount", 0, 1, 2)), spec("regexp_instr({0},{1})", "str re", N, ("RegexInstr", 0, 1)), spec("regexp_instr({0},{1},{2}::int,{3}::int)", "str re at nth", N, ("RegexInstr", 0, 1, 2, 3)),
]
SPECS = {"oracle": ORACLE, "postgres": POSTGRES}


def kinds_of(args):
    ks = []
    for a in args:
        ks.append(ks[-1] if a == "same" else "s" if a == "by" else ARGS[a][0])
    return ks


def make(r, args):
    out = []
    for a in args:
        if r.random() < 0.04:
            out.append(None)
        elif a == "by":
            out.append("")  # filled in from the format model that follows
        elif a == "same":
            p = out[-1]
            q = r.random()
            if q < 0.35:
                out.append(p)
            elif isinstance(p, str) and q < 0.75:
                out.append(g.needle(r, [p]) if q < 0.55 else p + r.choice([" ", "a", "가", "0"]))
            elif isinstance(p, Decimal) and q < 0.6:
                out.append(p.quantize(Decimal(1).scaleb(p.as_tuple().exponent - 1)) if p.as_tuple().exponent > -20 else p)
            else:
                out.append(ARGS[args[out.__len__() - 1]][1](r, out))
        else:
            out.append(ARGS[a][1](r, out))
    if args[0] == "by" and out[1] is not None and out[0] is not None:
        out[0] = g.by_fmt(r, out[1])
    return tuple(out)


def terms(eng, args, now):
    """The engine's call in prefix form."""
    out = []

    def go(e):
        if isinstance(e, int):
            out.append(enc(args[e]))
        elif isinstance(e, str):
            out.append("s" + e[1:].replace("\\", "\\\\") if e[0] == "=" else "n" + e[1:] if e[0] == "#" else enc(now))
        else:
            out.append("%s/%d" % (e[0], len(e) - 1))
            for x in e[1:]:
                go(x)
    go(eng)
    return out


def smaller(v):
    """Simpler values of the same kind, simplest first."""
    if v is None:
        return
    if isinstance(v, str):
        n = len(v)
        if n > 1:
            yield v[:n // 2]
            yield v[n // 2:]
        for i in range(n):
            yield v[:i] + v[i + 1:]
        for i, c in enumerate(v):
            for k in ("a" if c.isalpha() else "1" if c.isdigit() else " "):
                if c != k and (ord(c) > 127 or c > k):
                    yield v[:i] + k + v[i + 1:]
    elif isinstance(v, Decimal):
        yield from (Decimal(x) for x in ("0", "1", "2") if abs(Decimal(x)) < abs(v))
        s, ds, e = v.as_tuple()
        if s:
            yield -v
        if len(ds) > 1:
            yield Decimal((s, ds[:-1], e + 1 if e < 0 else e))
            yield Decimal((s, ds[1:], e))
            if e < 0:
                yield Decimal((s, ds, 0))
        for i, d in enumerate(ds):
            if d > 1:
                yield Decimal((s, ds[:i] + (1,) + ds[i + 1:], e))
                yield Decimal((s, ds[:i] + (d - 1,) + ds[i + 1:], e))
    elif isinstance(v, Time):
        day = 86_400_000_000
        import datetime
        base = time_of(datetime.date(2024, 1, 1))
        if v != base:
            yield base
        if v.us % day:
            yield Time(v.us // day * day)
            if v.us % 1_000_000:
                yield Time(v.us // 1_000_000 * 1_000_000)
            for u in (3_600_000_000, 60_000_000):
                if v.us % u:
                    yield Time(v.us // u * u)
        d = datetime.date(1970, 1, 1) + datetime.timedelta(v.us // day)
        for y, m, dd in ((2024, d.month, d.day), (2023, d.month, d.day), (d.year, 1, d.day), (d.year, d.month, 1)):
            try:
                w = time_of(datetime.date(y, m, dd))
            except ValueError:
                continue
            w = Time(w.us + v.us % day)
            if w != v and (y != 2023 or d.year not in (2023, 2024)):
                yield w
    elif isinstance(v, Ivl):
        for i in range(3):
            if v[i]:
                w = list(v)
                w[i] = 0
                yield Ivl(*w)
                w[i] = v[i] // 2 if v[i] > 0 else -v[i]
                if w[i]:
                    yield Ivl(*w)


def fits(kind, v, server):
    """Can a column of this kind hold the value?"""
    if kind == "i" and v is not None:
        return v == v.to_integral_value() and -2**63 <= v < 2**63 and v.as_tuple().exponent == 0
    if kind in "dt" and v is not None and not g.FIRST <= v.us < g.LAST + 86_400_000_000:
        return False
    if kind == "d" and v is not None:
        return v.us % (86_400_000_000 if server == "postgres" else 1_000_000) == 0
    return True


def size(args):
    n = 0
    for v in args:
        if isinstance(v, str):
            n += 10 * len(v) + sum(c not in "a1 " for c in v) + sum(ord(c) > 127 for c in v)
        elif isinstance(v, Decimal):
            s, ds, e = v.as_tuple()
            n += 5 * len(ds) + sum(ds) + 3 * s + abs(e)
        elif isinstance(v, Time):
            n += 10 * bool(v.us % 86_400_000_000) + 10 * bool(v.us % 1_000_000) + abs(v.us - 1_704_067_200_000_000) // 86_400_000_000 // 400 + (time_day(v) != 1) + 3
        elif isinstance(v, Ivl):
            n += sum(5 + min(abs(x), 40) for x in v if x)
        elif v is None:
            n += 1
    return n


def time_day(v):
    from wire import datetime_of
    return datetime_of(v).day


def literal(v, k, server):
    """The value as SQL."""
    ora = server == "oracle"
    if v is None:
        return "NULL"
    if isinstance(v, Decimal):
        return plain(v) if v >= 0 else "(%s)" % plain(v)
    if isinstance(v, str):
        q = "'" + v.replace("'", "''") + "'"
        for c in "\t\n\r":
            if c in q:
                q = q.replace(c, "'||%s(%d)||'" % ("CHR" if ora else "chr", ord(c)))
        return q
    if isinstance(v, Time):
        t = str(v)
        if k == "d":
            return "DATE '%s'" % t[:10] if t.endswith(" 00:00:00") else "TO_DATE('%s','YYYY-MM-DD HH24:MI:SS')" % t
        return "TIMESTAMP '%s'" % t
    if isinstance(v, Ivl):
        return "interval '%d months %d days %s seconds'" % (v.months, v.days, plain(Decimal(v.micros).scaleb(-6)))
    return repr(v)


def shown(v):
    """An answer for people."""
    if isinstance(v, Err):
        return v.why if v.why[:4] in ("ORA-",) or v.why[:1].isdigit() else "error " + v.why
    if v is None:
        return "NULL"
    if isinstance(v, str):
        return repr(v)
    if isinstance(v, Decimal):
        return plain(v)
    return str(v)


def kind(a, b):
    """What sort of difference: the engine's answer and the server's."""
    def k(v):
        return "error" if isinstance(v, Err) else "null" if v is None else "value"
    return k(a) + "/" + k(b)


class Check:
    """One spec against one server."""

    def __init__(self, server, runner, sp, now):
        self.server, self.runner, self.now = server, runner, now
        self.sql, self.args, self.out, self.eng, self.near = sp
        self.kinds = kinds_of(self.args)
        seen = collections.Counter()
        self.cols = []
        for k in self.kinds:
            self.cols.append("%s%d" % (k, seen[k]))
            seen[k] += 1
        self.expr = self.sql.replace("{", "\0").replace("}", "\1")
        for i, c in enumerate(self.cols):
            self.expr = self.expr.replace("\0%d\1" % i, c)

    def written(self, args):
        """The call with its arguments written out."""
        e = self.sql.replace("{", "\0").replace("}", "\1")
        for i, v in enumerate(args):
            e = e.replace("\0%d\1" % i, literal(v, self.kinds[i], self.server.name))
        return e

    def engine(self, rows):
        lines = ["\t".join(["X", self.server.name] + terms(self.eng, a, self.now)) for a in rows]
        return [Err(t) if t[:1] == "!" else dec(t) for t in self.runner.ask(lines)]

    def servers(self, rows):
        return self.server.bulk(self.expr, self.cols, self.out, rows)

    def differs(self, a, b):
        """`a` is the engine's answer, `b` the server's."""
        if isinstance(a, Err):
            if a.why == "Unknown":
                return None
            if a.why[:1] == "!":
                return "panic"
            return None if isinstance(b, Err) else "error/" + ("null" if b is None else "value")
        if self.server.name == "oracle" and a == "":
            a = None
        if isinstance(b, Err):
            return kind(a, b)
        if not same(a, b, self.near):
            return kind(a, b)
        if self.server.name == "postgres" and isinstance(a, Decimal) and not self.near and a.as_tuple().exponent != b.as_tuple().exponent:
            return "scale"
        return None

    def pairs(self, rows):
        if self.server.name == "oracle":
            rows = [tuple(None if v == "" else v for v in a) for a in rows]
        e, s = self.engine(rows), self.servers(rows)
        return [(a, x, y, self.differs(x, y)) for a, x, y in zip(rows, e, s)]

    def shrink(self, args, how):
        """The smallest arguments with the same sort of difference that small steps lead to."""
        best = args
        for _ in range(60):
            step = []
            for i, v in enumerate(best):
                for w in smaller(v):
                    if not fits(self.kinds[i], w, self.server.name):
                        continue
                    step.append(best[:i] + (w,) + best[i + 1:])
                    if len(step) >= 400:
                        break
            step = [a for a in dict.fromkeys(step) if size(a) < size(best)]
            hits = [a for a, _, _, h in self.pairs(step) if h == how] if step else []
            if not hits:
                return best
            best = min(hits, key=size)
        return best


def work(job):
    server, i, n, seed, tag = job
    import db
    sp = SPECS[server][i]
    if tag not in work.open:
        srv = (db.Oracle if server == "oracle" else db.Postgres)("_f%d" % os.getpid())
        srv.bulk_open()
        if server == "oracle":
            now = srv.rows("SELECT SYSDATE FROM dual")[0][0]
        else:
            now = srv.rows("SELECT now()::timestamp")[0][0]
        work.open[tag] = srv, Runner(RUNNER), now
    srv, run, now = work.open[tag]
    r = random.Random("%s %s %d" % (server, sp[0], seed))
    ck = Check(srv, run, sp, now)
    rows = list(dict.fromkeys(make(r, sp[1]) for _ in range(n)))
    try:
        got = ck.pairs(rows)
    except Exception as e:  # the whole statement was refused
        return i, {"sql": sp[0], "refused": str(e).splitlines()[0]}
    unknown = sum(isinstance(x, Err) and x.why == "Unknown" for _, x, _, _ in got)
    by = collections.defaultdict(list)
    for a, x, y, h in got:
        if h:
            by[h].append(a)
    found = []
    for h, v in by.items():
        v.sort(key=size)
        seen = set()
        # A few starting points: one function may differ in several ways.
        for a in v[:3] + v[3::max(1, len(v) // 5)][:5]:
            m = ck.shrink(a, h)
            if m not in seen:
                seen.add(m)
                (_, x, y, _), = ck.pairs([m])
                found.append({"how": h, "sql": ck.written(m), "engine": shown(x), "server": shown(y), "args": [enc(v) for v in m]})
    return i, {"sql": sp[0], "args": " ".join(sp[1]), "rows": len(rows), "unknown": unknown, "differ": {h: len(v) for h, v in by.items()}, "found": found}


work.open = {}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("server", choices=["oracle", "postgres"])
    p.add_argument("-n", type=int, default=1500)
    p.add_argument("-s", type=int, default=1)
    p.add_argument("-j", type=int, default=2)
    p.add_argument("-o")
    p.add_argument("names", nargs="*", help="only functions whose SQL matches one of these patterns")
    a = p.parse_args()
    ids = [i for i, s in enumerate(SPECS[a.server]) if not a.names or any(re.search(n, s[0], re.I) for n in a.names)]
    res = {}
    with multiprocessing.Pool(a.j) as pool:
        for i, x in pool.imap_unordered(work, [(a.server, i, a.n, a.s, a.server) for i in ids]):
            res[i] = x
    rows = sum(x.get("rows", 0) for x in res.values())
    bad = [x for _, x in sorted(res.items()) if x.get("refused") or x.get("found")]
    for x in bad:
        if "refused" in x:
            print("REFUSED  %s: %s" % (x["sql"], x["refused"]))
            continue
        print("%-44s %s rows, %d unknown, differ %s" % (x["sql"], x["rows"], x["unknown"], x["differ"]))
        for f in x["found"]:
            print("    %s\n        server %s   engine %s" % (f["sql"], f["server"], f["engine"]))
    print("%d functions, %d rows, %d functions with differences" % (len(res), rows, len(bad)))
    if a.o:
        with open(a.o, "w", encoding="utf-8") as f:
            json.dump([x for _, x in sorted(res.items())], f, ensure_ascii=False, indent=1)
    return 0


if __name__ == "__main__":
    sys.exit(main())
