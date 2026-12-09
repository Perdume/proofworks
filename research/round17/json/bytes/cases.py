# Byte-level JSON documents: what the bytes-to-text step of each reader does.
CASES = [
    ("plain", b'{"a":1}'),
    ("utf8_bom", b'\xef\xbb\xbf{"a":1}'),
    ("bom_twice", b'\xef\xbb\xbf\xef\xbb\xbf{"a":1}'),
    ("bom_inside_ws", b'{\xef\xbb\xbf"a":1}'),
    ("bom_at_end", b'{"a":1}\xef\xbb\xbf'),
    ("utf16le_bom", '{"a":1}'.encode("utf-16")),
    ("utf16le_nobom", '{"a":1}'.encode("utf-16-le")),
    ("utf16be_nobom", '{"a":1}'.encode("utf-16-be")),
    ("utf32le_nobom", '{"a":1}'.encode("utf-32-le")),
    ("invalid_ff_in_string", b'{"a":"x\xffy"}'),
    ("invalid_ff_in_key", b'{"a\xff":1}'),
    ("truncated_seq_in_string", b'{"a":"x\xe2\x82"}'),
    ("overlong_slash", b'{"a":"\xc0\xaf"}'),
    ("overlong_quote", b'{"a":"\xc0\xa2","b":1}'),
    ("cesu_surrogate", b'{"a":"\xed\xa0\x80"}'),
    ("cesu_pair", b'{"a":"\xed\xa0\xbd\xed\xb8\x80"}'),
    ("above_10ffff", b'{"a":"\xf4\x90\x80\x80"}'),
    ("invalid_outside_string", b'{"a":1}\xff'),
    ("invalid_as_ws", b'{\xff"a":1}'),
    ("nul_in_string", b'{"a":"x\x00y"}'),
    ("nbsp_ws", b'{\xc2\xa0"a":1}'),
    ("ls_in_string", b'{"a":"x\xe2\x80\xa8y"}'),
]
if __name__ == "__main__":
    import json, sys
    json.dump([[n, d.hex()] for n, d in CASES], sys.stdout)
