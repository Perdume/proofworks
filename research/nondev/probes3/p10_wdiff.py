# Probe 10: a contract revision changes one amount and one date inside long paragraphs. Line diff
# (what most free "text compare" pages show) marks whole paragraphs; word (eojeol) diff isolates the change.
import difflib, random, time, re
random.seed(2)
base = ['제{}조(대금) 갑은 을에게 용역 대금으로 금 {}원(부가세 별도)을 {}까지 지급한다. 지급은 계좌 이체로 하며 세금계산서 발행일로부터 30일 이내로 한다.'.format(i, f'{random.randrange(1,99)*100000:,}', f'2026. {random.randrange(1,12)}. {random.randrange(1,28)}.') for i in range(1, 301)]
new = base[:]
new[41] = new[41].replace('30일', '60일'); new[150] = re.sub(r'금 [\d,]+원', '금 9,900,000원', new[150]); new[222] = new[222].replace('계좌 이체로', '현금으로')
t = time.time(); line_ops = [o for o in difflib.SequenceMatcher(None, base, new).get_opcodes() if o[0] != 'equal']; t_line = time.time() - t
a = ' \n '.join(base).split(' '); b = ' \n '.join(new).split(' ')
t = time.time(); word_ops = [o for o in difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes() if o[0] != 'equal']; t_word = time.time() - t
chars_line = sum(len(base[i]) for op in line_ops for i in range(op[1], op[2]))
chars_word = sum(len(' '.join(a[op[1]:op[2]])) for op in word_ops)
print(f'300 clauses, 3 edits. line diff: {len(line_ops)} hunks covering {chars_line} chars to read ({t_line*1000:.0f} ms)')
print(f'word diff: {len(word_ops)} hunks covering {chars_word} chars: ' + ' | '.join(' '.join(a[o[1]:o[2]]) + ' -> ' + ' '.join(b[o[3]:o[4]]) for o in word_ops) + f' ({t_word*1000:.0f} ms, Python difflib)')
