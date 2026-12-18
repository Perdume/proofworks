# JSON documents as bytes: what the step that turns the bytes into text does in
# each reader (GAPS.md G29). `python3 -I cases.py` writes cases.json next to
# this file, one [name, hex] pair per document, which the three probes read:
#
#   probe.go  -> b_go.tsv    Go encoding/json: Unmarshal, and one Decode call
#                            of a Decoder (what an HTTP handler does)
#   probe.py  -> b_py.tsv    Python json.loads of the bytes, and of the bytes
#                            decoded as UTF-8 first
#   probe.js  -> b_node.tsv  Node: JSON.parse of buffer.toString(), of a fatal
#                            TextDecoder's text, Response.json(), and require()
#                            of the bytes as a .json file
#
# compare.py puts the three side by side in
# crates/jsonguard/tests/data/bytes-record.tsv, which tests/bytes.rs reads.
#
# Every probe writes what a reader made of a document in one spelling, so that
# two readers read the same value exactly when they write the same text:
#
#   refused      the reader raised an error, whichever
#   null, true, false
#   a number     an integer below 10^21 in magnitude as its digits (-0 as 0),
#                NaN, Infinity and -Infinity as such, any other number in the
#                language's shortest spelling (no document here has one)
#   "..."        a string, code point by code point: printable ASCII as itself
#                with \" and \\ escaped, every other code point as \u{HEX}. A
#                surrogate is a code point of its own: a Python string can hold
#                one, and a JavaScript string one that is not part of a pair
#   [a,b]        an array
#   {k:v,k:v}    an object, its keys in code point order (a later duplicate
#                key wins in all three languages)
import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
A1 = '{"a":1}'

CASES = [
    # Text every reader takes, and bytes no reader takes.
    ("plain", A1.encode()),
    ("plain_ws", b' {"a":1} \r\n'),
    ("ufeff_in_string", b'{"a":"\xef\xbb\xbf"}'),
    ("ls_in_string", b'{"a":"x\xe2\x80\xa8y"}'),
    ("nul_in_string", b'{"a":"x\x00y"}'),
    ("nbsp_as_ws", b'{\xc2\xa0"a":1}'),
    # A byte order mark (EF BB BF).
    ("utf8_bom", b"\xef\xbb\xbf" + A1.encode()),
    ("bom_then_ws", b"\xef\xbb\xbf " + A1.encode()),
    ("bom_scalar", b"\xef\xbb\xbf1"),
    ("bom_unsafe_int", b'\xef\xbb\xbf{"n":9007199254740993}'),
    ("bom_nan", b'\xef\xbb\xbf{"n":NaN}'),
    ("bom_twice", b"\xef\xbb\xbf" * 2 + A1.encode()),
    ("bom_thrice", b"\xef\xbb\xbf" * 3 + A1.encode()),
    ("bom_only", b"\xef\xbb\xbf"),
    ("bom_broken", b'\xef\xbb\xbf{"a":'),
    ("ws_then_bom", b" \xef\xbb\xbf" + A1.encode()),
    ("bom_inside_ws", b'{\xef\xbb\xbf"a":1}'),
    ("bom_at_end", A1.encode() + b"\xef\xbb\xbf"),
    # UTF-16 and UTF-32, with a byte order mark and without.
    ("utf16le_bom", b"\xff\xfe" + A1.encode("utf-16-le")),
    ("utf16be_bom", b"\xfe\xff" + A1.encode("utf-16-be")),
    ("utf16le", A1.encode("utf-16-le")),
    ("utf16be", A1.encode("utf-16-be")),
    ("utf32le_bom", b"\xff\xfe\x00\x00" + A1.encode("utf-32-le")),
    ("utf32be_bom", b"\x00\x00\xfe\xff" + A1.encode("utf-32-be")),
    ("utf32le", A1.encode("utf-32-le")),
    ("utf32be", A1.encode("utf-32-be")),
    ("utf16le_non_ascii", '{"a":"é\U0001f600"}'.encode("utf-16-le")),
    ("utf16le_lone_surrogate", '{"a":"\ud800"}'.encode("utf-16-le", "surrogatepass")),
    ("utf16le_odd_length", A1.encode("utf-16-le") + b"\x00"),
    ("utf16le_two_bytes", "1".encode("utf-16-le")),
    ("utf16le_broken", '{"a":'.encode("utf-16-le")),
    # Bytes inside a string that are not UTF-8.
    ("ff_in_string", b'{"a":"x\xffy"}'),
    ("ff_in_key", b'{"a\xff":1}'),
    ("continuation_in_string", b'{"a":"\x80"}'),
    ("latin1_in_string", b'{"name":"caf\xe9"}'),
    ("overlong_c0", b'{"a":"\xc0\xaf"}'),
    ("overlong_e0", b'{"a":"\xe0\x80\xaf"}'),
    ("f5_lead", b'{"a":"\xf5\x80\x80\x80"}'),
    ("above_10ffff", b'{"a":"\xf4\x90\x80\x80"}'),
    ("cut_1_of_2", b'{"a":"\xc3"}'),
    ("cut_2_of_3", b'{"a":"x\xe2\x82"}'),
    ("cut_2_of_4", b'{"a":"\xf0\x9f"}'),
    ("cut_3_of_4", b'{"a":"\xf0\x9f\x98"}'),
    ("cut_then_char", b'{"a":"\xe2\x82\xc3\xa9"}'),
    ("cut_in_key", b'{"\xe2\x82":1}'),
    ("surrogate_high", b'{"a":"\xed\xa0\x80"}'),
    ("surrogate_low", b'{"a":"\xed\xb0\x80"}'),
    ("surrogate_pair", b'{"a":"\xed\xa0\xbd\xed\xb8\x80"}'),
    ("surrogate_cut", b'{"a":"\xed\xa0"}'),
    ("surrogate_and_ff", b'{"a":"\xed\xa0\x80\xff"}'),
    ("unsafe_int_and_ff", b'{"n":9007199254740993,"a":"\xff"}'),
    ("cut_at_end", b'{"a":"\xe2\x82'),
    ("ff_as_ws", b'{\xff"a":1}'),
    ("ff_in_number", b"[1,\xff2]"),
    ("surrogate_as_ws", b"[\xed\xa0\x80]"),
    # Something after the value.
    ("trailing_letter", A1.encode() + b"x"),
    ("two_values", A1.encode() + b'{"a":2}'),
    ("two_lines", A1.encode() + b'\n{"a":2}\n'),
    ("extra_bracket", b"[1]]"),
    ("trailing_comma", A1.encode() + b","),
    ("trailing_ff", A1.encode() + b"\xff"),
    ("trailing_nul", A1.encode() + b"\x00"),
    ("number_then_letters", b"123abc"),
    ("leading_zero", b"0123"),
    ("two_dots", b"1.5.3"),
    ("literal_then_letter", b"truex"),
    ("string_then_string", b'"a""b"'),
    ("dot_then_letter", b"1.x"),
    ("broken_then_more", b'{"a":}x'),
    ("trailing_ws", A1.encode() + b" \t\r\n"),
]

if __name__ == "__main__":
    names = [name for name, _ in CASES]
    assert len(set(names)) == len(names), "case names repeat"
    with open(os.path.join(HERE, "cases.json"), "w", encoding="ascii", newline="\n") as f:
        f.write("[\n" + ",\n".join(json.dumps([name, doc.hex()]) for name, doc in CASES) + "\n]\n")
    print(len(CASES), "documents")
