"""Readers for the pinned Unicode 17.0 UCD files (SOURCES.sha256).

Shared by gen_tables.py (the Rust tables) and the oracle probes. Only the
standard library; every reader returns plain dicts / sets keyed by code point.
"""
import os

MAX = 0x110000


def _lines(path):
    with open(path, encoding="utf-8") as f:
        for raw in f:
            line = raw.split("#", 1)[0].strip()
            if line:
                yield [x.strip() for x in line.split(";")]


def _range(field):
    lo, _, hi = field.partition("..")
    lo = int(lo, 16)
    return lo, (int(hi, 16) if hi else lo)


def prop_map(path, default=None, field=1):
    """code point -> value of `field` for files shaped `range ; value`."""
    out = {}
    for parts in _lines(path):
        lo, hi = _range(parts[0])
        for c in range(lo, hi + 1):
            out[c] = parts[field]
    return out


def prop_set(path, name, field=1):
    """Code points whose `field` equals `name` (binary properties)."""
    out = set()
    for parts in _lines(path):
        if parts[field] == name:
            lo, hi = _range(parts[0])
            out.update(range(lo, hi + 1))
    return out


def incb(path):
    """DerivedCoreProperties InCB: code point -> Linker | Consonant | Extend."""
    out = {}
    for parts in _lines(path):
        if len(parts) >= 3 and parts[1] == "InCB":
            lo, hi = _range(parts[0])
            for c in range(lo, hi + 1):
                out[c] = parts[2]
    return out


def general_category(path):
    """extracted/DerivedGeneralCategory.txt, with Cn for everything unlisted."""
    gc = prop_map(path)
    return lambda c: gc.get(c, "Cn")


def east_asian_width(path):
    """EastAsianWidth.txt; unlisted code points default to N (UAX #11)."""
    eaw = prop_map(path)
    return lambda c: eaw.get(c, "N")


def emoji_variation_bases(path):
    """(bases with an emoji-style sequence, bases with a text-style sequence)."""
    emoji, text = set(), set()
    for parts in _lines(path):
        cps = parts[0].split()
        if cps[1] == "FE0F":
            emoji.add(int(cps[0], 16))
        elif cps[1] == "FE0E":
            text.add(int(cps[0], 16))
    return emoji, text


def names(unicode_data, name_aliases):
    """code point -> name. Controls (no name) take their first abbreviation
    alias (NUL, HT, LF, ...); ranges (<CJK Ideograph, First>) are skipped."""
    out = {}
    abbrev = {}
    for parts in _lines(name_aliases):
        c = int(parts[0], 16)
        if parts[2] == "abbreviation" and c not in abbrev:
            abbrev[c] = parts[1]
    with open(unicode_data, encoding="utf-8") as f:
        for line in f:
            fields = line.split(";")
            c = int(fields[0], 16)
            name = fields[1]
            if name == "<control>":
                name = abbrev.get(c, "")
            elif name.startswith("<"):
                continue
            out[c] = name
    return out


class Ucd:
    """All inputs of the tables, loaded from one data directory."""

    def __init__(self, data):
        p = lambda f: os.path.join(data, f)
        self.gcb = prop_map(p("GraphemeBreakProperty.txt"))
        self.extpict = prop_set(p("emoji-data.txt"), "Extended_Pictographic")
        self.emoji_presentation = prop_set(p("emoji-data.txt"), "Emoji_Presentation")
        self.incb = incb(p("DerivedCoreProperties.txt"))
        self.default_ignorable = prop_set(p("DerivedCoreProperties.txt"), "Default_Ignorable_Code_Point")
        self.gc = general_category(p("DerivedGeneralCategory.txt"))
        self.eaw = east_asian_width(p("EastAsianWidth.txt"))
        self.bidi_control = prop_set(p("PropList.txt"), "Bidi_Control")
        self.variation_selector = prop_set(p("PropList.txt"), "Variation_Selector")
        self.white_space = prop_set(p("PropList.txt"), "White_Space")
        self.noncharacter = prop_set(p("PropList.txt"), "Noncharacter_Code_Point")
        self.prepended_concatenation_mark = prop_set(p("PropList.txt"), "Prepended_Concatenation_Mark")
        isc = prop_map(p("IndicSyllabicCategory.txt"))
        self.virama = {c for c, v in isc.items() if v in ("Virama", "Invisible_Stacker")}
        self.evs_emoji, self.evs_text = emoji_variation_bases(p("emoji-variation-sequences.txt"))
        self.names = names(p("UnicodeData.txt"), p("NameAliases.txt"))
