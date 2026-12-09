"""robotsguard oracle driver for CPython urllib.robotparser.

Runs under the interpreter being recorded (run.py starts one per pinned
version). Reads the gprobe record format on stdin:

  F <hex robots.txt>            fetch this body through RobotFileParser.read()
  Q <hex user-agent> <hex url>  can_fetch(), crawl_delay(), request_rate()

and writes one line per record:

  F ok <sitemaps>               comma-separated hex of site_maps(), '-' if None
  F E <exception type>          read() raised (UnicodeDecodeError, ValueError)
  Q <A|D> <delay> <rate>        allowed/disallowed; crawl_delay() and
                                request_rate() as 'n' / 'r/s', '-' if None
  Q E <exception type>          can_fetch() raised, or read() had failed

read() is used as-is: urllib.request.urlopen is replaced by a stub that returns
the body, so each version's own decoding step (strict UTF-8 before 3.13.8,
surrogateescape after) is what runs.
"""
import sys
import urllib.request
import urllib.robotparser


class _Resp:
    def __init__(self, body):
        self.body = body

    def read(self):
        return self.body


def main():
    out = sys.stdout
    cur = None
    for line in sys.stdin:
        kind, _, rest = line.rstrip('\n').partition(' ')
        if kind == 'F':
            body = bytes.fromhex(rest.strip())
            urllib.request.urlopen = lambda url, body=body: _Resp(body)
            rp = urllib.robotparser.RobotFileParser('http://example.com/robots.txt')
            try:
                rp.read()
            except Exception as e:  # noqa: BLE001 - the exception type is the result
                cur = None
                out.write('F E %s\n' % type(e).__name__)
                continue
            cur = rp
            maps = rp.site_maps()
            if maps is None:
                out.write('F ok -\n')
            else:
                out.write('F ok %s\n' % ','.join(
                    m.encode('utf-8', 'surrogateescape').hex() for m in maps))
        elif kind == 'Q':
            agent_hex, _, url_hex = rest.partition(' ')
            if cur is None:
                out.write('Q E read\n')
                continue
            agent = bytes.fromhex(agent_hex).decode('utf-8')
            url = bytes.fromhex(url_hex.strip()).decode('utf-8')
            try:
                ok = cur.can_fetch(agent, url)
            except Exception as e:  # noqa: BLE001
                out.write('Q E %s\n' % type(e).__name__)
                continue
            delay = cur.crawl_delay(agent)
            rate = cur.request_rate(agent)
            out.write('Q %s %s %s\n' % (
                'A' if ok else 'D',
                '-' if delay is None else delay,
                '-' if rate is None else '%d/%d' % (rate.requests, rate.seconds)))


main()
