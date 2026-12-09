"""SPEC.md's example vectors, made by the Python reference implementation.

    python3 vectors.py --write crates/drawproof/SPEC.md   fill every <!-- vector NAME --> block
    python3 vectors.py --check crates/drawproof/SPEC.md   exit 1 if a block differs (drift)

A block is the marker line, then a fenced code block. The Rust test tests/vectors.rs reads the
same blocks and checks the engine makes exactly these records.
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import drawproof_ref as ref  # noqa: E402

LOTTO = '2027-01-09 동행복권 로또 6/45 당첨번호 6개와 보너스 번호 (예시 값)'

CASES = {
    'pick': dict(
        title='2026 송년회 경품 추첨', notes=['2027-01-09 20:00 3층 회의실, 진행 총무팀'], kind='pick', params=3,
        roster_text='김민수\n이서연\n박지훈\n최유진\n정하은\n강도윤\n조서윤\n윤지호\n장하준\n임수아\n한예준\n오지민\n',
        slots_text=None, secret='5f0c2a7e9b4d1386e2a0c7f4b9d3e518', beacon_format='numbers', beacon=LOTTO,
        beacon_value='3, 11, 19, 27, 35, 42 + 보너스 7'),
    'order': dict(
        title='동아리 발표 순서', notes=[], kind='order', params=None,
        roster_text='1조 로봇팔\n2조 날씨 앱\n3조 급식 설문\n4조 화분 센서\n5조 도서 추천\n6조 버스 알림\n',
        slots_text=None, secret='c41d7e0b9a2f5836', beacon_format='none', beacon='', beacon_value=''),
    'groups': dict(
        title='신입 연수 조 편성', notes=[], kind='groups', params=3,
        roster_text='﻿김하늘\r\n  이준서 \r\n박서진\r\n최도현\r\n\r\n정유나\r\n강민재\r\n조은우\r\n윤서아\r\n장태윤\r\n임채원\r\n',
        slots_text=None, secret='8e1f3a6c0d9b2475a1c6e3f8b0d4972c', beacon_format='text',
        beacon='2027-01-02 09:00 KST 이후 첫 비트코인 블록의 해시 (예시 값)',
        beacon_value='00000000000000000001A7C4E2B9D06F53C8A1E7B4D2F9063C5E8A1B7D4F2C90'),
    'tiers': dict(
        title='아파트 입주민 경품', notes=['1등 상품권 30만원, 2등 10만원, 3등 3만원'], kind='tiers',
        params=[(1, '1등'), (2, '2등'), (3, '3등')],
        roster_text='\n'.join('%d동 %d호' % (d, h) for d in (101, 102, 103) for h in (101, 102, 201, 202, 301)) + '\n',
        slots_text=None, secret='2b7e151628aed2a6abf7158809cf4f3c', beacon_format='numbers',
        beacon='2027-01-08 코스피 종가 (예시 값)', beacon_value='2,612.31'),
    'assign-waitlist': dict(
        title='지하주차장 지정석 배정', notes=['지정석 5면, 신청 7세대; 못 받은 세대는 대기 순번'], kind='assign', params=None,
        roster_text='101동 1203호\n101동 704호\n102동 1501호\n102동 302호\n103동 905호\n103동 1102호\n104동 201호\n',
        slots_text='B1-01\nB1-02\nB1-03\nB2-11\nB2-12\n', secret='a9f3c2e17b5d0846c3e9f1a27b5d8046',
        beacon_format='numbers', beacon=LOTTO, beacon_value='3, 11, 19, 27, 35, 42 + 보너스 7'),
    'assign-flats': dict(
        title='임대주택 동호수 추첨', notes=[], kind='assign', params=None,
        roster_text='김민수\n이서연\n박지훈\n최유진\n',
        slots_text='201동 101호\n201동 102호\n201동 201호\n201동 202호\n201동 301호\n201동 302호\n',
        secret='e4d909c290d0fb1ca068ffaddf22cbd0', beacon_format='numbers', beacon=LOTTO,
        beacon_value='3, 11, 19, 27, 35, 42 + 보너스 7'),
}


def record(name):
    c = CASES[name]
    return ref.make_record(c['title'], c['notes'], c['kind'], c['params'], c['roster_text'], c['slots_text'],
                           c['secret'], c['beacon_format'], c['beacon'], c['beacon_value'])


def records():
    return [(n, record(n)) for n in CASES]


def trace():
    """The random stream and the shuffle steps of the `pick` example, and a rejection."""
    rec = record('pick')
    seed = bytes.fromhex(re.search(r'^seed: (\w+)$', rec, re.M).group(1))
    s = ref.Stream(seed)
    out = ['seed %s' % seed.hex(), '', 'c  number (hex)      i  n   number mod n  j', '-- ----------------  -  --  ------------  --']
    a = list(range(12))
    for i in range(3):
        n = 12 - i
        limit = (1 << 64) - (1 << 64) % n
        while True:
            c = s.c
            x = s.next()
            if x < limit:
                j = i + x % n
                out.append('%-2d %016x  %d  %-2d  %-12d  %d' % (c, x, i, n, x % n, j))
                a[i], a[j] = a[j], a[i]
                break
            out.append('%-2d %016x  %d  %-2d  rejected' % (c, x, i, n))
    out.append('')
    out.append('winners (0-based): %s' % a[:3])
    out.append('')
    n = (1 << 63) + 1
    out.append('uniform(2^63 + 1) on a fresh stream of the same seed: limit = 2^63 + 1')
    s = ref.Stream(seed)
    while True:
        c = s.c
        x = s.next()
        if x < (1 << 63) + 1:
            out.append('%-2d %016x  accepted, value %d' % (c, x, x % n))
            break
        out.append('%-2d %016x  rejected (not below the limit)' % (c, x))
    return '\n'.join(out) + '\n'


def blocks():
    b = dict(records())
    b['trace'] = trace()
    return b


FENCE = re.compile(r'(<!-- vector ([\w-]+) -->\n```text\n)(.*?)(```\n)', re.S)


def main(argv):
    mode, path = argv[0], argv[1]
    with open(path, encoding='utf-8') as f:
        spec = f.read()
    want = blocks()
    seen = set()

    def sub(m):
        seen.add(m.group(2))
        return m.group(1) + want[m.group(2)] + m.group(4)

    new = FENCE.sub(sub, spec)
    missing = set(want) - seen
    if missing:
        print('vectors: SPEC.md lacks blocks %s' % sorted(missing))
        return 1
    if mode == '--write':
        with open(path, 'w', encoding='utf-8') as f:
            f.write(new)
        print('vectors: %d blocks written' % len(want))
        return 0
    if new != spec:
        print('vectors: DRIFT, SPEC.md differs from the Python reference')
        return 1
    print('vectors: %d SPEC.md blocks identical to the Python reference' % len(want))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
