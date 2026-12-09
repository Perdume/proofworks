import json
import os
HERE = os.path.dirname(os.path.abspath(__file__))
cases = {
    "semicolon":        "a=1;b=2",
    "semicolon_amp":    "a=1;b=2&c=3",
    "dup_key":          "a=1&a=2",
    "dup_mixed":        "a=1&b=2&a=3",
    "valueless":        "a&b=2",
    "no_eq_multi":      "a&a&b",
    "empty_val":        "a=&b=2",
    "empty_pair":       "a=1&&b=2",
    "leading_amp":      "&a=1",
    "trailing_amp":     "a=1&",
    "empty_key":        "=v&a=1",
    "plus_space":       "a=b+c",
    "encoded_amp":      "a=1%26b=2",
    "encoded_semi":     "a=1%3Bb=2",
    "bracket_array":    "a[]=1&a[]=2",
    "semicolon_lead":   ";a=1",
}
json.dump({"cases": cases}, open(os.path.join(HERE, "cases.json"), "w"), indent=0)
print(len(cases), "query-string cases")
