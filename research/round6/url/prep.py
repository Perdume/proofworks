"""Select absolute http(s) URLs from the WPT suite where WHATWG succeeds,
and record the WHATWG-expected hostname. These are the inputs an SSRF filter
or allowlist validator would see."""
import json
raw = json.load(open("/tmp/probe_r6/url/urltestdata.json"))
cases = []
for e in raw:
    if isinstance(e, str):
        continue
    if e.get("failure"):
        continue
    proto = e.get("protocol", "")
    if proto not in ("http:", "https:"):
        continue
    # Only inputs that are absolute (base irrelevant for host) OR base is a http url.
    inp = e["input"]
    cases.append({"input": inp, "base": e.get("base"),
                  "host": e.get("host", ""), "hostname": e.get("hostname", ""),
                  "href": e.get("href", "")})
json.dump(cases, open("/tmp/probe_r6/url/cases.json", "w"))
print(len(cases), "http(s) success cases")
# Also a hand-picked confusion corpus (classic SSRF/URL-confusion payloads).
conf = [
    "http://127.0.0.1\t@evil.com/",
    "http://evil.com\\@127.0.0.1/",
    "http://127.0.0.1#@evil.com/",
    "http://127.0.0.1?@evil.com/",
    "http://127.0.0.1 @evil.com/",
    "http://127.0.0.1%2f@evil.com/",
    "http://evil.com%2f..%2f@127.0.0.1/",
    "http://foo@evil.com@127.0.0.1/",
    "https://127.0.0.1\n.evil.com/",
    "http://①②⑦.⓪.⓪.⓪/",
    "http://127.0.0.1./",
    "http://0x7f.0.0.1/",
    "http://2130706433/",
    "http://[::ffff:127.0.0.1]/",
    "http://127.0.0.1%00.evil.com/",
    "http://evil.com#.127.0.0.1/",
    "http:///127.0.0.1/",
    "http:/127.0.0.1/",
    "http://127.0.0.1:80\\@evil.com/",
    "http://localhost%E3%80%82evil.com/",
]
json.dump(conf, open("/tmp/probe_r6/url/conf.json", "w"))
print(len(conf), "confusion payloads")
