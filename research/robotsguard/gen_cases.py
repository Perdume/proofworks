"""Generate the robotsguard differential corpus (deterministic).

Writes cases.txt in the oracle record format (see oracle/gprobe.cc):
  F <hex robots.txt>
  Q <hex user-agent> <hex url>      (several per F)

Three parts:
  1. hand-written files: RFC 9309 section 5 examples, the URL-matching table of
     Google's robots.txt documentation, and edge cases found while reading
     google/robotstxt and CPython urllib.robotparser;
  2. random files built from directive, spacing, comment and line-ending
     pieces chosen to hit the places where the parsers differ;
  3. a few large files (line-length limit, many groups).

Every URL and user-agent is valid UTF-8 (the engine API takes &str); the
robots.txt bodies are arbitrary bytes.

  python3 -I gen_cases.py [OUT] [--seed N] [--scale K]

The committed corpus is the default (seed 20261209, scale 1). verify-full
also runs other seeds at a larger scale (deep check, nothing committed).
"""
import random
import sys

ARGS = sys.argv[1:]
SEED = 20261209
SCALE = 1
if '--seed' in ARGS:
    SEED = int(ARGS[ARGS.index('--seed') + 1])
if '--scale' in ARGS:
    SCALE = int(ARGS[ARGS.index('--scale') + 1])
POS = [a for i, a in enumerate(ARGS) if not a.startswith('--') and (i == 0 or not ARGS[i - 1].startswith('--'))]
OUT = POS[0] if POS else 'cases.txt'

AGENT_KEYS = ['User-agent', 'user-agent', 'USER-AGENT', 'User-Agent', 'User agent',
              'Useragent', 'useragent', 'User-agents', 'User_agent', 'Uѕer-agent',
              'user-agent ', ' User-agent']
ALLOW_KEYS = ['Allow', 'allow', 'ALLOW', 'Allowance', 'Allow ', 'Allоw']
DISALLOW_KEYS = ['Disallow', 'disallow', 'DISALLOW', 'Dissallow', 'Dissalow',
                 'Disalow', 'Diasllow', 'Disallaw', 'Disallowed', 'Dis-allow']
OTHER_KEYS = ['Sitemap', 'sitemap', 'Site-map', 'SITEMAP', 'Crawl-delay',
              'crawl-delay', 'Crawl-Delay', 'Request-rate', 'request-rate',
              'Noindex', 'Host', 'Clean-param', 'Foo', '', 'Content-Signal']

ROBOT_AGENTS = ['*', '*', '*', 'Googlebot', 'googlebot', 'GOOGLEBOT', 'Googlebot/2.1',
                'Googlebot-Image', 'Googlebot-News', 'Googlebot Image', '*bot',
                '* foo', 'Bingbot', 'GPTBot', 'gptbot', 'ClaudeBot', 'Bot', 'bot',
                'FooBot', 'foo_bar', 'Foo-Bar', '', 'Google', 'Mozilla/5.0',
                'ÄBot', 'äbot', 'Googlebot*', 'Google bot', 'CCBot', 'Google-Extended',
                'AdsBot-Google', 'Mediapartners-Google', 'Kbot', 'İbot']
QUERY_AGENTS = ['Googlebot', 'googlebot', 'Googlebot-Image', 'Googlebot/2.1',
                'Bingbot', 'GPTBot', 'ClaudeBot', '*', '', 'FooBot', 'foo_bar',
                'Bot', 'äbot', 'ÄBot', 'Google', 'kbot', 'Mediapartners-Google',
                'AdsBot-Google', 'Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)',
                'Googlebot Image', 'Google-Extended', 'i̇bot']

PATHS = ['/', '', '/private', '/private/', '/private/*', '/*.html', '/*.html$',
         '/*.php$', '/a$', '/a$b', '/a**b', '/a*$', '/a$$', '/a$*', '*', '/*',
         '/fish', '/fish*', '/fish/', '/*.php', '/*?', '/*?*', '/*?$', '/index.html',
         '/dir/index.htm', '/dir/index.html', '/dir/index.htm$', '/index.htmx', '/%7Ea', '/~a',
         '/%7ea', '/%E4%B8%AD', '/中', '/a b', '/a%20b', '/a;b', '/a?b=c', '/a?b=%41',
         '/a?b=A', '/a?x&y=1', '/a?x=%26', '/A', '/a#b', 'http://example.com/x',
         '//x/y', '/[x]', '/%', '/%zz', '/%2F', '/%2f', '/a/%2E%2E/b', '/a/../b', '/$',
         '$', '/*$', '/a*b*c', '/a*b*c$', '/*/b', '/p*q', 'private', '*.gif$',
         '/%c3%a4', '/ä', '/%C3', '/%e2%82', '/~user', '/%41', '/a+b', '/a%2Bb',
         '/;x', '/a=b', '/a&b', '/*%', '/%2A', '/a\tb', '/search?q=*', '/a?', '/a#',
         '/aé*', '/catalog/', '/*/private/', '/p/*/*.pdf$']
PATH_BYTES = [b'/\xff', b'/\xc3\xa4', b'/a\x00b', b'/\xed\xa0\x80', b'/\xc3', b'/\xe2\x82']

SITEMAPS = ['http://example.com/sitemap.xml', 'https://example.com/s%C3%A4.xml',
            '/relative.xml', 'https://example.com/ä.xml', '']
DELAYS = ['5', '10', '0.5', ' 3 ', 'abc', '', '١٢', '1 2', '007', '99999999999999999999', '-1']
RATES = ['1/5', '10/60', '1/5s', '١/٢', '1 / 5', '/', '1/2/3', '']
CRASH = ['²', '①', '1²', '²/3', '3/①']  # isdigit() but not decimal: int() raises

SEPS = [':'] * 4 + [': '] * 10 + [' : ', ':\t', '\t:', ' ', '\t', '::', '', ' = ', ': :']
WS = ['', '', '', '', ' ', '\t', '  ', '\x0b', '\x0c', ' ', '　', '\x1f', ' ']
COMMENTS = [''] * 10 + [' # comment', '#', '# x # y', '\t#c', '#:x']
EOLS = ['\n', '\n', '\n', '\n', '\r\n', '\r\n', '\r', '\n\n', '\r\n\r\n', '\r\r\n',
        '\x0b', '\x0c', '\x1c', '\u0085', ' ', '\n \n', '\n#\n', '\n\t\n']

CLEAN_HOSTS = ['http://example.com', 'https://example.com', 'https://example.com:8080', '//example.com',
               '', '', '', 'HTTP://Example.COM']
HOSTS = ['http://example.com', 'https://example.com', 'https://example.com:8080',
         'HTTP://EXAMPLE.COM', '//example.com', '', '', '', 'ftp://example.com',
         'http://user@example.com', 'mailto:', 'http:', 'x:', 'http://[::1]', 'http://[v1.x]',
         'http://[V1.x]', 'http://[1.2.3.4]', 'http://[x]', 'http://a[b', 'http://a]b',
         'http://／x', 'http://exa℀mple', 'http://exämple.com', '  http://example.com',
         'http://[fe80::1%eth0]', 'http://[::ffff:1.2.3.4]', 'http://[::1]x', 'http://[::1]:80']


def enc(s):
    return s if isinstance(s, bytes) else s.encode('utf-8')


class Gen:
    def __init__(self, seed):
        self.r = random.Random(seed)
        self.noisy = False

    def c(self, xs):
        return self.r.choice(xs)

    def path(self):
        r = self.r
        if self.noisy and r.random() < 0.05:
            return self.c(PATH_BYTES)
        p = self.c(PATHS)
        if r.random() < 0.2:
            p = p + self.c(['x', '/', '.html', '?q=1', '%20', 'é', '*', '$'])
        return p

    def line(self, key, value):
        r = self.r
        if not self.noisy:
            return enc(key) + enc(': ' if r.random() < 0.9 else ':') + enc(value) + (
                enc(' # note') if r.random() < 0.05 else b'')
        return (enc(self.c(WS)) + enc(key) + enc(self.c(SEPS)) + enc(value)
                + enc(self.c(WS) if r.random() < 0.3 else '') + enc(self.c(COMMENTS)))

    def eol(self):
        if not self.noisy:
            return enc(self.c(['\n'] * 12 + ['\r\n'] * 3 + ['\n\n'] * 2))
        return enc(self.c(EOLS))

    def robots(self):
        r = self.r
        self.noisy = r.random() < 0.3
        out = []
        if r.random() < 0.06:
            out.append(b'\xef\xbb\xbf')
        elif self.noisy and r.random() < 0.05:
            out.append(self.c([b'\xef\xbb', b'\xef', b'\xef\xbb\xbf\xef\xbb\xbf']))
        ngroups = r.randint(0, 4)
        for _ in range(ngroups):
            for _ in range(r.choice([1, 1, 1, 2, 3])):
                key = 'User-agent' if r.random() < 0.6 else self.c(AGENT_KEYS)
                agent = '*' if r.random() < 0.35 else self.c(ROBOT_AGENTS)
                out.append(self.line(key, agent))
                out.append(self.eol())
            for _ in range(r.randint(0, 5)):
                x = r.random()
                if x < 0.45:
                    k = 'Disallow' if r.random() < 0.7 else self.c(DISALLOW_KEYS)
                    out.append(self.line(k, self.path()))
                elif x < 0.78:
                    k = 'Allow' if r.random() < 0.7 else self.c(ALLOW_KEYS)
                    out.append(self.line(k, self.path()))
                elif x < 0.85:
                    out.append(self.line('Crawl-delay', self.c(DELAYS + (CRASH[:3] if self.noisy and r.random() < 0.3 else []))))
                elif x < 0.9:
                    out.append(self.line('Request-rate', self.c(RATES + (CRASH[3:] if self.noisy and r.random() < 0.3 else []))))
                else:
                    k = self.c(OTHER_KEYS)
                    v = self.c(SITEMAPS) if 'ite' in k.lower() else self.c(DELAYS + PATHS)
                    out.append(self.line(k, v))
                out.append(self.eol())
        if r.random() < 0.15:
            out.insert(r.randint(0, len(out)), self.line(self.c(DISALLOW_KEYS), self.path()) + b'\n')
        if self.noisy and r.random() < 0.1:
            out.insert(r.randint(0, len(out)), b'\x00')
        if self.noisy and r.random() < 0.08:
            out.insert(r.randint(0, len(out)), self.c([b'\xff', b'\xc3', b'\xe2\x82']))
        if r.random() < 0.2 and out:
            out.pop()  # no final line ending
        return b''.join(out)

    def url(self, body):
        r = self.r
        x = r.random()
        if x < 0.75:
            # derive from a rule path in the body so rules actually match
            paths = []
            for raw in body.replace(b'\r', b'\n').split(b'\n'):
                if b':' in raw and b'llow' in raw.split(b':', 1)[0].lower():
                    v = raw.split(b':', 1)[1].split(b'#')[0].strip()
                    try:
                        paths.append(v.decode('utf-8'))
                    except UnicodeDecodeError:
                        pass
            p = self.c(paths) if paths else self.c(PATHS)
            p = p.replace('$', '')
            while '*' in p:
                p = p.replace('*', self.c(['', 'x', 'a/b', '.html', '/private/', 'q?x']), 1)
            if r.random() < 0.5:
                p += self.c(['', 'x', '/', '.html', '/index.html', '?a=1', '#frag', '%20', '/x.php', 'é', '?', '#'])
        else:
            p = self.c(PATHS).replace('$', '').replace('*', self.c(['', 'z']))
        if r.random() < 0.15:
            p = self.c(['/%7Ea', '/~a', '/%7ea', '/a%2fb', '/A', '/a?b=%41', '/robots.txt',
                        '/Robots.txt', '/%72obots.txt', '/robots.txt?x', '', '?', '#', '/a%', '/%E4%B8%AD',
                        '/中', '/a%c3%a4', '/ä', '/a b', '/a\tb', '/a\x00b', '//x/y', '/a;b', '/a;b/c',
                        '/a/;b', ';x', '/x%00y', '/%ff', '/a%3Fb', '/a%23b', '/*', '/$'])
        host = self.c(CLEAN_HOSTS) if r.random() < 0.85 else self.c(HOSTS)
        if host and p and not p.startswith(('/', '?', '#', ';')) and r.random() < 0.7:
            p = '/' + p
        return host + p


HAND = [
    # RFC 9309 section 5.1
    (b'User-Agent: *\nDisallow: *.gif$\nDisallow: /example/\nAllow: /publications/\n\n'
     b'User-Agent: foobot\nDisallow:/\nAllow:/example/page.html\nAllow:/example/allowed.gif\n\n'
     b'User-Agent: barbot\nUser-Agent: bazbot\nDisallow: /example/page.html\n\n'
     b'User-Agent: quxbot\n\nEOF\n',
     ['foobot', 'barbot', 'bazbot', 'quxbot', 'otherbot', 'FooBot'],
     ['/', '/example/page.html', '/example/allowed.gif', '/example/x.gif', '/publications/',
      '/example/', '/x.gif', '/a.GIF']),
    # RFC 9309 section 5.2 (longest match)
    (b'User-Agent: foobot\nAllow: /example/page/\nDisallow: /example/page/disallowed.gif\n',
     ['foobot'], ['/example/page/', '/example/page/disallowed.gif', '/example/page/x.gif']),
    # Google documentation: URL matching based on path values
    (b'User-agent: *\nAllow: /p\nDisallow: /\n', ['Googlebot'], ['/page', '/', '/x']),
    (b'User-agent: *\nAllow: /folder\nDisallow: /folder\n', ['Googlebot'], ['/folder/page']),
    (b'User-agent: *\nAllow: /page\nDisallow: /*.htm\n', ['Googlebot'], ['/page.htm', '/page.html']),
    (b'User-agent: *\nAllow: /page\nDisallow: /*.ph\n', ['Googlebot'], ['/page.php5']),
    (b'User-agent: *\nAllow: /$\nDisallow: /\n', ['Googlebot'], ['/', '/page.htm']),
    (b'User-agent: *\nDisallow: /private/\nAllow: /*.html\n', ['Googlebot'],
     ['/private/a.html', '/private/', '/a.html', '/private/a/b/c/d/e.html']),
    (b'user-agent: googlebot-news\ndisallow: /fish\n\nuser-agent: *\ndisallow: /carrots\n\n'
     b'user-agent: googlebot-news\ndisallow: /shrimp\n',
     ['googlebot-news', 'Googlebot-News', 'googlebot'], ['/fish', '/shrimp', '/carrots']),
    (b'user-agent: a\nsitemap: https://example.com/sitemap.xml\nuser-agent: b\ndisallow: /\n',
     ['a', 'b', 'c'], ['/x']),
    (b'User-agent: googlebot\nDisallow: /\n\nUser-agent: *\nAllow: /\n',
     ['Googlebot', 'Googlebot-Image', 'Googlebot/2.1',
      'Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)'], ['/x']),
    (b'User-agent: *\nDisallow: /dir/index.htm\nAllow: /dir/index.html\n'
     b'User-agent: x\nAllow: /dir/index.htm\nDisallow: /dir/\n', ['x', 'y'], ['/dir/', '/dir/index.htm', '/dir/index.html', '/dir/x']),
    (b'User-agent: *\nDisallow: /\n\nUser-agent: Googlebot\n\n', ['Googlebot', 'Bingbot'], ['/x']),
    (b'User-agent: *\n\nDisallow: /\n', ['Googlebot'], ['/x']),
    (b'User-agent: Googlebot\n\nDisallow: /\n\nUser-agent: *\nAllow: /\n', ['Googlebot'], ['/x']),
    (b'Disallow: /\nUser-agent: *\nAllow: /x\n', ['Googlebot'], ['/x', '/y']),
    (b'User-agent: *\nDisallow: /a\nUser-agent: *\nAllow: /a\n', ['Googlebot'], ['/a']),
    (b'User-agent: *\nDisallow: /a\n\nUser-agent: *\nDisallow: /b\n', ['Googlebot'], ['/a', '/b']),
    (b'User-agent: Foo\nUser-agent: foo\nDisallow: /a\n\nUser-agent: FOO\nDisallow: /b\n',
     ['foo', 'Foo', 'FOO', 'xfoox'], ['/a', '/b']),
    (b'User-agent: FooBot\nDisallow: /\n\nUser-agent: Foo\nAllow: /\n', ['FooBot', 'Foo', 'foobot/1.0', 'MyFooBot'], ['/x']),
    (b'User-agent: \nDisallow: /\n', ['Googlebot', ''], ['/x']),
    (b'User-agent: *\nDisallow: /\nAllow: /robots.txt\n', ['Googlebot'], ['/robots.txt']),
    (b'User-agent: *\nDisallow: /\n', ['Googlebot'], ['/robots.txt', 'http://example.com/robots.txt', '/robots.txt?x=1']),
    (b'User-agent: *\nDisallow: /a$b\nDisallow: /c$\n', ['Googlebot'], ['/a$b', '/ab', '/c', '/cd', '/a%24b']),
    (b'User-agent: *\nDisallow: /%7Ea\n', ['Googlebot'], ['/~a', '/%7Ea', '/%7ea']),
    (b'User-agent: *\nDisallow: /~a\n', ['Googlebot'], ['/~a', '/%7Ea', '/%7ea']),
    (b'User-agent: *\nDisallow: /\xe4\xb8\xad\n', ['Googlebot'], ['/中', '/%E4%B8%AD', '/%e4%b8%ad']),
    (b'User-agent: *\nDisallow: /%e4%b8%ad\n', ['Googlebot'], ['/中', '/%E4%B8%AD', '/%e4%b8%ad']),
    (b'User-agent: *\nDisallow: /a?b=%41\n', ['Googlebot'], ['/a?b=A', '/a?b=%41']),
    (b'User-agent: *\nDisallow: /*\n', ['Googlebot'], ['/', '/x']),
    (b'User-agent: *\nDisallow: *\n', ['Googlebot'], ['/', '/x', '*x']),
    (b'User-agent: *\nDisallow:\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nDisallow: \nDisallow: /\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nAllow: /\nDisallow: /\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nDisallow: /\nAllow: /\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nDisallow: /a\nAllow: /a*\n', ['Googlebot'], ['/a', '/abc']),
    (b'User-agent: *\nDisallow: /private/\nAllow: /*.pdf\n', ['Googlebot'], ['/private/report.pdf']),
    (b'User-agent: *\nCrawl-delay: 10\nDisallow: /x\n', ['Googlebot', 'Bingbot'], ['/x', '/y']),
    (b'User-agent: *\nCrawl-delay: \xc2\xb2\nDisallow: /x\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nRequest-rate: 1/\xc2\xb2\nDisallow: /x\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nCrawl-delay: \xd9\xa3\n', ['Googlebot'], ['/x']),
    (b'\xef\xbb\xbfUser-agent: *\nDisallow: /\n', ['Googlebot'], ['/x']),
    (b'\xef\xbbUser-agent: *\nDisallow: /\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\r\nDisallow: /\r\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\rDisallow: /\r', ['Googlebot'], ['/x']),
    (b'User-agent: *\x0bDisallow: /\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\xc2\x85Disallow: /\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\n\xc2\xa0Disallow: /\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nDisallow /\n', ['Googlebot'], ['/x']),
    (b'User-agent *\nDisallow: /\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nDisallow /a /b\n', ['Googlebot'], ['/a']),
    (b'User-agent: *\nDissallow: /\n', ['Googlebot'], ['/x']),
    (b'Useragent: *\nDisallow: /\n', ['Googlebot'], ['/x']),
    (b'User agent: *\nDisallow: /\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nAllowance: /\nDisallow: /\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nDisallow: /\x00x\n', ['Googlebot'], ['/x', '/']),
    (b'User-agent: Googlebot/2.1\nDisallow: /\n', ['Googlebot', 'Googlebot/2.1', 'googlebot/2.1'], ['/x']),
    (b'User-agent: Googlebot Image\nDisallow: /\n', ['Googlebot', 'Googlebot Image'], ['/x']),
    (b'User-agent: *bot\nDisallow: /\n', ['Googlebot', '*bot', ''], ['/x']),
    (b'User-agent: * foo\nDisallow: /\n', ['Googlebot', 'foo'], ['/x']),
    (b'User-agent: *\nDisallow: http://example.com/x\n', ['Googlebot'], ['/x', 'http://example.com/x']),
    (b'User-agent: *\nDisallow: /a;b\n', ['Googlebot'], ['/a;b', '/a;b/c', '/a', '/a%3Bb']),
    (b'User-agent: *\nDisallow: //[x]/\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nDisallow: //\xef\xbc\x8fx/\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nDisallow: /a#b\n', ['Googlebot'], ['/a', '/a#b', '/a%23b']),
    (b'User-agent: *\nDisallow: /a?\n', ['Googlebot'], ['/a', '/a?', '/a?x']),
    (b'User-agent: \xe2\x84\xaabot\nDisallow: /\n', ['kbot', 'Kbot', 'Kbot'], ['/x']),
    (b'User-agent: \xc4\xb0bot\nDisallow: /\n', ['ibot', 'i̇bot', 'İbot'], ['/x']),
    (b'User-agent: ExampleBot\nDisallow: /\nUser-agent: *\nAllow: /\n',
     ['Mozilla/5.0 (compatible; ExampleBot/1.0)', 'ExampleBot/1.0', 'examplebot', 'NotExampleBot'], ['/x']),
    (b'Sitemap: https://example.com/a.xml\nSITEMAP: /b.xml\nsite-map: c\nUser-agent: *\nSitemap: d\nDisallow:\n',
     ['Googlebot'], ['/x']),
    # cases quoted in FINDINGS.md
    (b'User-agent: bot\nDisallow: /\n', ['Googlebot', 'bot', 'robot'], ['/x']),
    (b'User-agent: *\nDisallow: /page$\n', ['Googlebot'], ['/page', '/page#top', '/page?x', '/page/']),
    (b'User-agent: *\nDisallow: /\nAllow: /public\n', ['Googlebot'], ['/public/x', '/x']),
    (b'User-agent: *\nDisallow: /b%c3%a4\n', ['Googlebot'], ['/b\u00e4', '/b%C3%A4', '/b%c3%a4']),
    (b'User-agent: *\nCrawl-delay: ' + b'1' * 4300 + b'\nDisallow: /x\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nCrawl-delay: ' + b'1' * 4301 + b'\nDisallow: /x\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nRequest-rate: 1/' + b'9' * 4301 + b'\nDisallow: /x\n', ['Googlebot'], ['/x']),
    (b'User-agent:\nDisallow: /\n', ['Googlebot', ''], ['/x']),
    ('User-agent: * Disallow: /\n'.encode('utf-8'), ['Googlebot'], ['/x']),
    (b'User-agent: Googlebot\nDisallow: /a\n\nUser-agent: Googlebot-News\nDisallow: /b\n',
     ['Googlebot', 'Googlebot-News', 'Googlebot-Image'], ['/a', '/b']),
    (b'User-agent: Googlebot-News\nDisallow: /b\n\nUser-agent: Googlebot\nDisallow: /a\n',
     ['Googlebot', 'Googlebot-News'], ['/a', '/b']),
    (b'User-agent: *\nAllow: /a\nDisallow: /a/b\n', ['Googlebot'], ['/a/b/c', '/a/x']),
    (b'User-agent: *\nDisallow:\nDisallow: /x\n', ['Googlebot'], ['/x', '/y']),
    (b'User-agent: *\nAllow:\nDisallow: /x\n', ['Googlebot'], ['/x', '/y']),
    (b'User-agent: *\nDisallow: /dir/\nAllow: /dir/index.html\n', ['Googlebot'], ['/dir/', '/dir/index.html', '/dir/x']),
    (b'User-agent: *\nDisallow: /a%2Fb\n', ['Googlebot'], ['/a/b', '/a%2Fb', '/a%2fb']),
    (b'User-agent: *\nDisallow: /%61b\n', ['Googlebot'], ['/ab', '/%61b']),
    (b'User-agent: *\nDisallow: /caf\xe9\n', ['Googlebot'], ['/x', '/caf%E9']),
    (b'User-agent: *\nCrawl-delay: \xc2\xb2\n', ['Googlebot'], ['/x']),
    (b'User-agent: *\nAllow: /\nDisallow: //[x]/\nDisallow: /y\n', ['Googlebot', 'a'], ['/y']),
    (b'', ['Googlebot'], ['/x']),
    (b'\n\n\n', ['Googlebot'], ['/x']),
    (b'User-agent: *', ['Googlebot'], ['/x']),
    (b'User-agent: *\nDisallow: /', ['Googlebot'], ['/x', '']),
]


def main():
    lines = []
    nq = 0

    def emit(body, agents, urls):
        nonlocal nq
        lines.append('F ' + body.hex())
        for a in agents:
            for u in urls:
                lines.append('Q %s %s' % (enc(a).hex(), enc(u).hex()))
                nq += 1

    for body, agents, urls in HAND:
        emit(body, agents, urls)

    g = Gen(SEED)
    for _ in range(2600 * SCALE):
        body = g.robots()
        qs = []
        for _ in range(g.r.randint(4, 10)):
            agents = []
            for raw in body.replace(b'\r', b'\n').split(b'\n'):
                if raw.strip().lower().startswith(b'user') and b':' in raw:
                    v = raw.split(b':', 1)[1].split(b'#')[0].strip()
                    try:
                        agents.append(v.decode('utf-8'))
                    except UnicodeDecodeError:
                        pass
            agents = [a for a in agents if a not in ('', '*')]
            if agents and g.r.random() < 0.5:
                a = g.c(agents)
                if g.r.random() < 0.3:
                    a = g.c([a.lower(), a.upper(), a + '/1.0', 'Mozilla/5.0 (compatible; %s/2.1)' % a, a.split('/')[0]])
            else:
                a = g.c(QUERY_AGENTS + [x for x in ROBOT_AGENTS if x not in ('', '*')])
            qs.append((a, g.url(body)))
        lines.append('F ' + body.hex())
        for a, u in qs:
            lines.append('Q %s %s' % (enc(a).hex(), enc(u).hex()))
            nq += 1

    # realistic files: the shapes real sites publish, queried where the rules bite
    real_rules = [('Disallow', '/wp-admin/'), ('Allow', '/wp-admin/admin-ajax.php'), ('Disallow', '/cart'),
                  ('Disallow', '/checkout/'), ('Disallow', '/*?sort='), ('Disallow', '/*.pdf$'),
                  ('Disallow', '/search'), ('Disallow', '/private/'), ('Allow', '/private/public/'),
                  ('Disallow', '/*?*'), ('Allow', '/*?page='), ('Disallow', '/api/'), ('Disallow', '/admin'),
                  ('Allow', '/*.css$'), ('Allow', '/*.js$'), ('Disallow', '/*/print$'), ('Disallow', '/tmp/'),
                  ('Allow', '/'), ('Disallow', '/'), ('Disallow', ''), ('Allow', '/blog/'),
                  ('Disallow', '/blog/drafts/'), ('Disallow', '/*/edit'), ('Disallow', '/user/*/settings'),
                  ('Allow', '/search/about'), ('Disallow', '/en/*'), ('Allow', '/en/$'), ('Disallow', '/*.json'),
                  ('Disallow', '/%E6%A4%9C%E7%B4%A2/'), ('Disallow', '/검색/'), ('Disallow', '/products?color=')]
    real_agents = ['*', '*', '*', 'Googlebot', 'Bingbot', 'GPTBot', 'CCBot', 'ClaudeBot', 'Google-Extended',
                   'Googlebot-Image', 'Applebot', 'facebookexternalhit', 'Yandex', 'Baiduspider']
    suffixes = ['', 'x', 'index.html', 'a/b.pdf', '?sort=asc', '?page=2', 'print', '/print', 'style.css',
                'app.js', '?q=robots', 'drafts/1', 'edit', '/edit', 'settings', '.json', '1/settings']
    for _ in range(1400 * SCALE):
        r = g.r
        groups = []
        for _ in range(r.randint(1, 4)):
            agents = list(dict.fromkeys(r.choice(real_agents) for _ in range(r.choice([1, 1, 2, 3]))))
            rules = [r.choice(real_rules) for _ in range(r.randint(1, 6))]
            groups.append((agents, rules))
        eol = '\r\n' if r.random() < 0.15 else '\n'
        text = []
        for agents, rules in groups:
            text += ['User-agent: %s' % a for a in agents]
            text += ['%s: %s' % kv for kv in rules]
            if r.random() < 0.6:
                text.append('')
        if r.random() < 0.3:
            text.append('Sitemap: https://example.com/sitemap.xml')
        body = (eol.join(text) + eol).encode('utf-8')
        urls = []
        paths = [v for _, rules in groups for k, v in rules if v]
        for _ in range(r.randint(4, 9)):
            p = r.choice(paths) if paths and r.random() < 0.85 else r.choice(['/', '/about', '/blog/post', '/x.pdf'])
            p = p.rstrip('$')
            while '*' in p:
                p = p.replace('*', r.choice(['', 'a', 'shop/item', 'x.y']), 1)
            p += r.choice(suffixes)
            urls.append(r.choice(['https://example.com', 'http://example.com', '']) + p)
        q_agents = [a for agents, _ in groups for a in agents if a != '*'] + ['Googlebot', 'Bingbot', 'GPTBot', 'SomeBot']
        lines.append('F ' + body.hex())
        for u in urls:
            a = r.choice(q_agents)
            lines.append('Q %s %s' % (enc(a).hex(), enc(u).hex()))
            nq += 1

    # long lines: google keeps 16663 bytes of a line and drops the rest
    for n in (16660, 16661, 16662, 16663, 16664, 20000):
        body = b'User-agent: *\nDisallow: /' + b'a' * (n - len('Disallow: /')) + b'b\nDisallow: /c\n'
        emit(body, ['Googlebot'], ['/' + 'a' * (n - len('Disallow: /')), '/' + 'a' * (n - len('Disallow: /')) + 'b', '/c'])
    # many groups and many rules
    body = b''.join(b'User-agent: bot%d\nDisallow: /p%d/\nAllow: /p%d/x\n\n' % (i, i, i) for i in range(300))
    emit(body, ['bot7', 'bot299', 'bot', 'Bot150'], ['/p7/', '/p7/x', '/p150/a', '/p299/x'])

    with open(OUT, 'w', encoding='ascii', newline='\n') as f:
        f.write('\n'.join(lines) + '\n')
    print('gen_cases: %d files, %d queries -> %s' % (sum(1 for l in lines if l[0] == 'F'), nq, OUT))


main()
