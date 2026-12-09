import json
# Adversarial TOML docs probing the valid/invalid boundary + value semantics.
CASES = [
    'a = 1\n',
    'a = 01\n',                       # leading zero int -> invalid
    'a = +0\n', 'a = -0\n',
    'a = 1_000\n', 'a = 1__0\n',       # underscore rules
    'a = 0x_1\n', 'a = 0b101\n', 'a = 0o17\n',
    'a = 1.0\n', 'a = 1.\n', 'a = .5\n', 'a = 1e10\n', 'a = 1E+2\n',
    'a = nan\n', 'a = +nan\n', 'a = -nan\n', 'a = inf\n', 'a = -inf\n',
    'a = 9223372036854775807\n', 'a = 9223372036854775808\n',  # i64 overflow
    'a = 1979-05-27\n', 'a = 1979-05-27T07:32:00\n', 'a = 1979-05-27T07:32:00Z\n',
    'a = 07:32:00\n', 'a = 1979-05-27 07:32:00\n',
    'a = 1979-05-27T07:32:00.999999999999Z\n',  # sub-sec precision
    'a = 0000-00-00\n', 'a = 2000-13-01\n',      # invalid dates
    'a = "\\u00e9"\n', 'a = "\\UFFFFFFFF"\n',    # bad unicode escape
    'a = "a\\x62c"\n',                            # \x not valid in TOML
    "a = 'C:\\path'\n",                           # literal string
    'a = """\nmulti\n"""\n',
    'a = """\\\n  trimmed"""\n',                  # line-ending backslash trim
    '[a]\nb = 1\n[a]\nc = 2\n',                    # duplicate table -> invalid
    '[a]\nb = 1\n\n[a.c]\nd = 1\n',
    'a.b = 1\na.b.c = 2\n',                        # dotted key conflict
    'a = {b = 1}\na.c = 2\n',                      # extend inline table -> invalid
    '[[a]]\nb=1\n[[a]]\nb=2\n',                    # array of tables
    'a = [1, 2, 3,]\n',                            # trailing comma ok
    'a = [1, "x"]\n',                              # mixed array (valid in 1.0)
    'a = [\n1,\n2,\n]\n',
    '"" = 1\n',                                    # empty bare? quoted empty key
    'a = true\nA = false\n',                       # case-sensitive keys
    'key = "value" # comment\n',
    'a = "\\t\\n"\n',
    'a = 1 b = 2\n',                               # two keys one line -> invalid
    'a = "unterminated\n',
    '[a.b.c]\nx=1\n',
    'a = 0.0\nb = -0.0\n',
    'a = 1_0.0_1e1_0\n',
]
json.dump(CASES, open("/tmp/probe_r11/toml/docs.json", "w"))
print(len(CASES), "toml docs")
