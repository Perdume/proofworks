#!/usr/bin/env python3
r"""Real urllib3 2.8.0 parse_url and requests 2.34.2 over the differential inputs.

  u3.host  u3.port   urllib3.util.parse_url(input).host / .port
  rq.host  rq.port   the (host, port) requests.Session().get(input) passes to
                     socket.getaddrinfo -- the real destination. getaddrinfo is
                     replaced by a stub that records its arguments and aborts,
                     so nothing leaves the machine.
  rq.addr            the address the real getaddrinfo(rq.host, AI_NUMERICHOST)
                     returns (glibc reads 127.1, 0x7f.1, 2130706433 as IPv4),
                     \N when rq.host is a name to look up in DNS. Hosts with
                     a %zone are not resolved: interface names are per machine.

\\E = raises before that point, \\N = None. Run with the user site enabled
(python3 -E -P), where urllib3, requests and idna are installed.
usage: pyclients_oracle.py <inputs> <out.tsv>"""
import collections, os, socket, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from esc import esc, read_inputs
import idna, requests, urllib3
from urllib3.exceptions import LocationParseError
from urllib3.util import parse_url

assert sys.version_info[:3] == (3, 13, 18), sys.version
assert (urllib3.__version__, requests.__version__, idna.__version__) == ("2.8.0", "2.34.2", "3.20")


class Hit(BaseException):
    """Raised by the getaddrinfo stub; BaseException so no library catches it."""


def stub(host, port, *args, **kwargs):
    raise Hit(host, port)


real_getaddrinfo = socket.getaddrinfo
socket.getaddrinfo = stub


def numeric(host):
    if "%" in host:
        return "\\N"
    try:
        return real_getaddrinfo(host, None, 0, socket.SOCK_STREAM, 0, socket.AI_NUMERICHOST)[0][4][0]
    except socket.gaierror:
        return "\\N"


session = requests.Session()
session.trust_env = False  # no proxies or .netrc from the environment
kinds = collections.Counter()
out = open(sys.argv[2], "w", encoding="utf-8")
out.write("# urllib3 %s parse_url(input).host / .port; requests %s (idna %s) "
          "Session().get(input) -> socket.getaddrinfo(host, port); "
          "numeric address from the real getaddrinfo(host, AI_NUMERICHOST) (%s)\n"
          % (urllib3.__version__, requests.__version__, idna.__version__, " ".join(os.confstr("CS_GNU_LIBC_VERSION").split())))
for s in read_inputs(sys.argv[1]):
    try:
        u = parse_url(s)
        h, p = esc(u.host), "\\N" if u.port is None else str(u.port)
    except LocationParseError:
        h = p = "\\E"
    try:
        session.get(s, timeout=1, allow_redirects=False)
        raise SystemExit("request completed without getaddrinfo: %r" % s)
    except Hit as e:
        rh, rp, ra = esc(e.args[0]), str(e.args[1]), numeric(e.args[0])
        kinds["connect"] += 1
    except Exception as e:  # any exception before the connection attempt
        rh = rp = ra = "\\E"
        kinds[type(e).__name__] += 1
    out.write("\t".join((h, p, rh, rp, ra)) + "\n")
print("requests outcomes:", dict(kinds.most_common()), file=sys.stderr)
