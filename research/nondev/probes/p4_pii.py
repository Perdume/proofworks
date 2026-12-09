# Probe 4: Korean PII detection. Naive regex (what generic "mask before ChatGPT" tools do) vs validated
# rules, on synthetic text with real-looking negatives (EAN-13 barcodes 880..., tracking/order numbers).
import random, re, time, datetime
random.seed(3)
def rrn(post2020=False):
    d = datetime.date(1950,1,1) + datetime.timedelta(days=random.randrange(0, 365*70))
    g = (1 if d.year < 2000 else 3) + random.randrange(2)
    front = d.strftime('%y%m%d') + str(g)
    if post2020: return front[:6] + '-' + front[6] + ''.join(random.choice('0123456789') for _ in range(6))
    body = front + ''.join(random.choice('0123456789') for _ in range(5))
    s = sum(int(c)*w for c, w in zip(body, [2,3,4,5,6,7,8,9,2,3,4,5]))
    return body[:6] + '-' + body[6:] + str((11 - s % 11) % 10)
def luhn_ok(n):
    s = 0
    for i, c in enumerate(reversed(n)):
        d = int(c) * (2 if i % 2 else 1); s += d - 9 if d > 9 else d
    return s % 10 == 0
def card():
    while True:
        n = random.choice(['4','5','9','3']) + ''.join(random.choice('0123456789') for _ in range(15))
        if luhn_ok(n): return '-'.join(n[i:i+4] for i in range(0,16,4))
def ean13():
    b = '880' + ''.join(random.choice('0123456789') for _ in range(9))
    s = sum(int(c)*(3 if i%2 else 1) for i,c in enumerate(b)); return b + str((10 - s%10) % 10)
pos, neg = [], []
for _ in range(2000):
    pos.append(('rrn', rrn(random.random() < .3)))
    pos.append(('phone', random.choice(['010-','010 ','010.','010']) + f'{random.randrange(1000,9999)}-{random.randrange(1000,9999)}'))
    pos.append(('card', card()))
    neg.append(ean13())                                               # product barcode
    neg.append(str(random.randrange(10**11, 10**12)))                # 12-digit tracking no
    neg.append('2026' + str(random.randrange(10**8, 10**9)))         # order no
    neg.append(f'{random.randrange(100,999)}-{random.randrange(10,99)}-{random.randrange(10000,99999)}')  # biz reg no
    neg.append(f'{random.randrange(1000,9999)}-{random.randrange(1000,9999)}-{random.randrange(1000,9999)}-{random.randrange(1000,9999)}')  # random 16-digit grouping
naive = {'rrn': re.compile(r'\d{6}-?\d{7}'), 'phone': re.compile(r'01\d[-. ]?\d{3,4}[-. ]?\d{4}'), 'card': re.compile(r'\d{4}-?\d{4}-?\d{4}-?\d{4}')}
def validated(s):
    found = []
    for m in re.finditer(r'(?<!\d)(\d{2})(\d{2})(\d{2})[- ]?([1-8])(\d{6})(?!\d)', s):
        yy, mm, dd = map(int, m.group(1, 2, 3)); g = int(m.group(4))
        cent = {1:1900,2:1900,3:2000,4:2000,5:1900,6:1900,7:2000,8:2000}[g]
        try: datetime.date(cent+yy, mm, dd)
        except ValueError: continue
        digits = re.sub(r'\D', '', m.group(0))
        if '-' not in m.group(0) and ' ' not in m.group(0) and digits.startswith('880') and luhn_like_ean(digits): continue
        found.append('rrn')
    if re.search(r'(?<!\d)01[016789][-. ]?\d{3,4}[-. ]?\d{4}(?!\d)', s): found.append('phone')
    for m in re.finditer(r'(?<!\d)(\d{4})[- ]?(\d{4})[- ]?(\d{4})[- ]?(\d{4})(?!\d)', s):
        if luhn_ok(''.join(m.groups())) and m.group(1)[0] in '34569': found.append('card')
    return found
def luhn_like_ean(d):
    s = sum(int(c)*(3 if i%2 else 1) for i,c in enumerate(d[:12])); return (10 - s%10) % 10 == int(d[12])
t = time.time()
for name, det in [('naive regex', lambda s: [k for k, r in naive.items() if r.search(s)]), ('validated', validated)]:
    tp = sum(1 for k, s in pos if k in det('고객 ' + s + ' 확인'))
    fp = sum(1 for s in neg if det('번호 ' + s + ' 확인'))
    print(f'{name:12s}: recall {tp}/{len(pos)} ({100*tp/len(pos):.1f}%), false alarms on {len(neg)} non-PII numbers: {fp} ({100*fp/len(neg):.1f}%)')
text = ' '.join(f'고객 {rrn()} 연락처 010-{random.randrange(1000,9999)}-{random.randrange(1000,9999)} 메모 배송 전 연락 바랍니다.' for _ in range(20000))
t = time.time(); validated(text); dt = time.time() - t
print(f'validated scan of {len(text.encode())/1e6:.1f} MB text in Python: {dt*1000:.0f} ms ({len(text.encode())/1e6/dt:.1f} MB/s)')
