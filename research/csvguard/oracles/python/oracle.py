"""csvguard oracle: Python's csv module and pandas.read_csv.

    python3 -I oracle.py python|pandas < STREAM

STREAM is a sequence of documents, each `<byte length>\n<bytes>`. One JSON line per
document: {"rows": [[field, ...], ...], "err": null | "kind"}. Fields are str, or null
where pandas pads a short row (up to pandas 3.0; 3.1 pads with ""). Documents are UTF-8.

python: csv.reader over the text as a file opened with newline='' (the documented way),
        default excel dialect; rows read before an error are kept.
pandas: read_csv(header=None, dtype=str, keep_default_na=False, na_filter=False), C engine;
        no rows on an error. The pandas that python/requirements.txt pins, which
        oracles/build.sh installs into python/lib; any other pandas is refused.
"""
import csv, io, json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
which = sys.argv[1]
if which == "pandas":
    import warnings
    warnings.simplefilter("ignore")
    sys.path.insert(0, os.path.join(HERE, "lib"))
    import pandas as pd
    pin = [l.strip()[len("pandas=="):] for l in open(os.path.join(HERE, "requirements.txt"))
           if l.startswith("pandas==")][0]
    if pd.__version__ != pin:
        sys.exit(f"oracle.py: pandas {pd.__version__} at {os.path.dirname(pd.__file__)}, "
                 f"but requirements.txt pins {pin}: run oracles/build.sh")


def docs(data):
    i = 0
    while i < len(data):
        j = data.index(b"\n", i)
        n = int(data[i:j])
        yield data[j + 1:j + 1 + n]
        i = j + 1 + n


def py(text):
    rows = []
    try:
        for r in csv.reader(io.StringIO(text, newline="")):
            rows.append(r)
    except csv.Error as e:
        return rows, str(e)
    return rows, None


def pandas(text):
    try:
        df = pd.read_csv(io.StringIO(text, newline=""), header=None, dtype=str,
                         keep_default_na=False, na_filter=False, engine="c")
    except pd.errors.EmptyDataError:
        return [], "empty"
    except pd.errors.ParserError as e:
        m = str(e)
        if "Expected" in m and "fields" in m:
            return [], "fields"
        if "EOF inside string" in m:
            return [], "eof-in-string"
        if "Buffer overflow caught" in m:
            return [], "overflow"
        return [], "parser:" + m
    rows = [[None if not isinstance(v, str) else v for v in r] for r in df.values.tolist()]
    return rows, None


out = sys.stdout
f = pandas if which == "pandas" else py
for d in docs(sys.stdin.buffer.read()):
    rows, err = f(d.decode("utf-8"))
    out.write(json.dumps({"rows": rows, "err": err}, ensure_ascii=False) + "\n")
