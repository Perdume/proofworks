#!/usr/bin/env python3
# hwp5read 글자 출력과 같은 문서의 PDF를 pdftotext로 뽑은 글자를 비교한다.
# 정규화(양쪽 같게): NFKC, 쪽 번호 줄("- 3 -") 제거, 탭 채움 점선(점·가운뎃점 4개 이상 연속) 제거,
# 공백 전부 제거. PDF 글자는 pdftotext -layout(표의 행을 줄로 지키는 모드)으로 뽑는다.
# 비율 세 가지(모두 2*M/(a+b)):
#   순서   차례가 같은 글자만(LCS에 가까운 값: 한 번씩만 나오는 16글자 조각을 닻으로 잡고 닻 사이는
#          difflib로 맞춤 — 10만 자 문서도 몇 초 안에 끝남)
#   이동   순서 + 남은 글자끼리 다시 맞춘 4자 이상 덩어리(글상자·표가 PDF에서 다른 차례로 나옴), 세 번까지
#   근처   이동 + 남은 글자가 제자리에서 200자 안에 있으면 일치(PDF가 숫자·문장부호를 다른 글꼴이나
#          기준선으로 찍어 pdftotext가 줄을 따로 세우는 경우: "(12)3" → "()123")
# 사용: compare_pdf.py hwp5read출력.txt 문서.pdf [--raw] [--show N]   (--raw: -layout 없이 읽는 차례대로)
import sys, re, subprocess, difflib, unicodedata, bisect

PAGENO = re.compile(r"^[ \t]*[-–][ \t]*\d+[ \t]*[-–][ \t]*$", re.M)
LEADER = re.compile(r"[.·]{4,}")

def norm(s):
    s = unicodedata.normalize("NFKC", s)
    s = PAGENO.sub("", s)
    s = re.sub(r"\s+", "", s)
    return LEADER.sub("", s)

def lis(pairs):
    """Longest chain of pairs increasing in both coordinates (pairs sorted by first)."""
    tails, tails_i, prev = [], [], [None] * len(pairs)
    for k, (_, y) in enumerate(pairs):
        p = bisect.bisect_left(tails, y)
        if p == len(tails):
            tails.append(y); tails_i.append(k)
        else:
            tails[p] = y; tails_i[p] = k
        prev[k] = tails_i[p - 1] if p > 0 else None
    out, k = [], tails_i[-1] if tails_i else None
    while k is not None:
        out.append(pairs[k]); k = prev[k]
    return out[::-1]

def blocks(a, b, k=16):
    """Matching blocks (i, j, n) in order, near the longest common subsequence."""
    if not a or not b:
        return []
    if len(a) * len(b) <= 4_000_000 or k < 4:
        if len(a) * len(b) > 40_000_000:
            return []  # big gap with no anchors: leave it to the move pass
        return [m for m in difflib.SequenceMatcher(None, a, b, autojunk=False).get_matching_blocks() if m.size]
    ga, gb = {}, {}
    for i in range(len(a) - k + 1):
        ga.setdefault(a[i:i + k], []).append(i)
    for j in range(len(b) - k + 1):
        gb.setdefault(b[j:j + k], []).append(j)
    anchors = sorted((p[0], gb[g][0]) for g, p in ga.items() if len(p) == 1 and len(gb.get(g, ())) == 1)
    out, i, j = [], 0, 0
    for x, y in lis(anchors):
        if x < i or y < j:
            continue
        out += [(i + p, j + q, n) for p, q, n in blocks(a[i:x], b[j:y], k // 2)]
        n = 0
        while x + n < len(a) and y + n < len(b) and a[x + n] == b[y + n]:
            n += 1
        out.append((x, y, n))
        i, j = x + n, y + n
    out += [(i + p, j + q, n) for p, q, n in blocks(a[i:], b[j:], k // 2)]
    return out

def rest(s, used, sep):
    """Unmatched parts of s joined with a separator that never matches."""
    parts, pos = [], 0
    for start, n in sorted(used):
        if start > pos:
            parts.append(s[pos:start])
        pos = max(pos, start + n)
    parts.append(s[pos:])
    return sep.join(p for p in parts if p)

WINDOW = 200

def near(a, b, bl, used_a, used_b):
    """Unmatched characters of a found unmatched in b within WINDOW of where a's alignment puts them."""
    anchors = sorted((i, j) for i, j, n in bl for _ in [0])  # block starts map a to b
    starts = [i for i, _ in anchors]
    free = {}
    for j, c in enumerate(b):
        if not used_b[j]:
            free.setdefault(c, []).append(j)
    taken = set()
    count = 0
    for i, c in enumerate(a):
        if used_a[i] or c not in free:
            continue
        k = bisect.bisect_right(starts, i) - 1
        p = anchors[k][1] + (i - anchors[k][0]) if k >= 0 else i * len(b) // max(len(a), 1)
        lst = free[c]
        x = bisect.bisect_left(lst, p - WINDOW)
        best = None
        while x < len(lst) and lst[x] <= p + WINDOW:
            if lst[x] not in taken and (best is None or abs(lst[x] - p) < abs(best - p)):
                best = lst[x]
            x += 1
        if best is not None:
            taken.add(best)
            count += 1
    return count

def compare(mine, pdf):
    a, b = norm(mine), norm(pdf)
    bl = blocks(a, b)
    M = sum(n for _, _, n in bl)
    used_a, used_b = [False] * len(a), [False] * len(b)
    for i, j, n in bl:
        for k in range(n):
            used_a[i + k] = used_b[j + k] = True
    # Moved blocks: work on the unmatched characters, keeping their original positions.
    moved = 0
    for _ in range(3):
        ia = [i for i in range(len(a)) if not used_a[i]]
        ib = [j for j in range(len(b)) if not used_b[j]]
        ra = "".join(a[i] if k == 0 or ia[k - 1] == i - 1 else "\x00" + a[i] for k, i in enumerate(ia))
        rb = "".join(b[j] if k == 0 or ib[k - 1] == j - 1 else "\x01" + b[j] for k, j in enumerate(ib))
        # positions of the joined strings back to a and b
        pa = [i for k, i in enumerate(ia) for _ in range(1 if k == 0 or ia[k - 1] == i - 1 else 2)]
        pb = [j for k, j in enumerate(ib) for _ in range(1 if k == 0 or ib[k - 1] == j - 1 else 2)]
        mv = [(i, j, n) for i, j, n in blocks(ra, rb) if n >= 4]
        if not mv:
            break
        for i, j, n in mv:
            for k in range(n):
                used_a[pa[i + k]] = used_b[pb[j + k]] = True
            moved += n
    local = near(a, b, bl, used_a, used_b)
    n = len(a) + len(b)
    r = lambda m: 2 * m / n if n else 1.0
    ra = "".join(c if not u else "\x00" for c, u in zip(a, used_a))
    rb = "".join(c if not u else "\x01" for c, u in zip(b, used_b))
    return r(M), r(M + moved), r(M + moved + local), a, b, ra, rb

if __name__ == "__main__":
    mine = open(sys.argv[1], encoding="utf-8").read()
    mode = [] if "--raw" in sys.argv else ["-layout"]
    pdf = subprocess.run(["pdftotext", "-q", "-enc", "UTF-8"] + mode + [sys.argv[2], "-"], capture_output=True, check=True).stdout.decode("utf-8", "replace")
    show = int(sys.argv[sys.argv.index("--show") + 1]) if "--show" in sys.argv else 0
    r1, r2, r3, a, b, ra, rb = compare(mine, pdf)
    print(f"{r1:.4f}\t{r2:.4f}\t{r3:.4f}\t{len(a)}\t{len(b)}")
    if show:
        print("  내 쪽에만:", [p[:50] for p in ra.split("\x00") if p][:show])
        print("  PDF에만:", [p[:50] for p in rb.split("\x01") if p][:show])
