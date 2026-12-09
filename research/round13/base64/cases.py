import json
# (label, input). We test which decoders ACCEPT and what bytes they return.
# Non-canonical cases per RFC 4648 should be rejected by a strict decoder.
CASES = [
  ("canonical",        "aGVsbG8="),       # "hello"
  ("noncanon_trailing","aGVsbG9="),       # last char 'l'->'9' varies trailing bits; "hell" + junk bits
  ("nonzero_padbits_2","Zg=="),           # "f" canonical
  ("nonzero_padbits_bad","Zh=="),          # 'h' sets bits that should be zero -> non-canonical
  ("one_pad",           "aGVsbG8"),        # missing padding
  ("whitespace_mid",    "aGVs\nbG8="),     # embedded newline
  ("whitespace_sp",     "aGVs bG8="),      # embedded space
  ("tab",               "aGVs\tbG8="),
  ("trailing_sp",       "aGVsbG8= "),
  ("url_alphabet",      "a-_s"),           # url-safe chars in std decoder
  ("std_in_url",        "a+/s"),           # std chars (+/) 
  ("extra_pad",         "aGVsbG8=="),      # too much padding
  ("pad_in_middle",     "aG=sbG8="),       # padding not at end
  ("non_b64_char",      "aGVs!G8="),       # illegal char
  ("empty",             ""),
  ("only_pad",          "===="),
  ("single_char",       "a"),              # impossible length
  ("two_char",          "ab"),             # 1 byte, needs ==
  ("three_char",        "abc"),            # needs =
  ("newline_only_end",  "aGVsbG8=\n"),
]
json.dump(CASES, open("cases.json","w"))
print(len(CASES))
