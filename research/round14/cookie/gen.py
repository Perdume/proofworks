import json
# Cookie: header values (request side) — how a server splits name=value pairs.
COOKIE = [
  "a=b; c=d",
  "a=b; a=c",                # duplicate name
  "a=b;a=c",                 # no space
  "a=1; b=2; a=3",
  'a="b; c"',                # quoted value with semicolon
  "a=b=c",                   # value contains =
  "a=",                      # empty value
  "=b",                      # empty name
  "a",                       # no =
  "a=b\x00c",                # NUL in value
  "a=b\tc",                  # TAB in value
  "a= b ",                   # spaces around value
  "a=b ; c=d",
  "a=%20",                   # percent (opaque)
  "foo=bar; foo=baz; foo=qux",
  "a=b; ; c=d",              # empty pair
  "a=\"b\"",                 # quoted
  "SID=x; __Host-SID=y",
]
# Set-Cookie: response side (single cookie + attributes)
SETC = [
  "a=b; Path=/; HttpOnly",
  "a=b; Domain=example.com; Secure",
  "a=b; Max-Age=0",
  "a=b; Expires=Wed, 09 Jun 2021 10:18:14 GMT",
  "__Host-a=b; Path=/; Secure",
  "__Host-a=b; Path=/; Domain=x.com; Secure",   # __Host- with Domain -> should be rejected/ignored
  "__Secure-a=b",                                # __Secure- without Secure
  "a=b; SameSite=None",
  "a=b; Path=/; Path=/admin",                    # dup attribute
  "a=b; Max-Age=abc",                            # invalid max-age
  "a=b c=d",                                     # space in name-value (no semicolon)
]
json.dump({"cookie":COOKIE,"setcookie":SETC}, open("cases.json","w"))
print(len(COOKIE),"cookie,",len(SETC),"set-cookie")
