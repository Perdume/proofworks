# P29: 명단으로 문서 채우기. 워드가 {{이름}}을 여러 글자 묶음(run)으로 쪼개 저장해도 문단 단위로 이어 붙여 찾아 바꾸는지,
# 사람 300명분 .docx·.hwpx를 만들어 LibreOffice(워드)·XML 판독(한글)으로 확인. 글자 묶음별로만 바꾸는 단순 방식과 비교
import sys, os, re, io, time, zipfile, random, subprocess, shutil, copy
import xml.etree.ElementTree as ET
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from docxmini import docx, NS
OUT, HWPX = sys.argv[1], sys.argv[2]; shutil.rmtree(OUT, ignore_errors=True); os.makedirs(OUT)
R = random.Random(29); KEYS = ["이름", "학년", "반", "번호", "보호자", "연락처", "금액"]
people = [{"이름": R.choice("김이박최정강조윤장임한오") + R.choice(["민준", "서연", "도윤", "하은", "지호", "예린", "O'Neil & Co <주>"]), "학년": str(R.randint(1, 6)), "반": str(R.randint(1, 9)),
           "번호": str(R.randint(1, 30)), "보호자": R.choice(["김영희", "박철수", "이순자"]), "연락처": f"010-{R.randint(1000,9999)}-{R.randint(1000,9999)}", "금액": f"{R.randint(1,90)*10000:,}"} for _ in range(300)]
def wr(t, b=False): return f'<w:r>{"<w:rPr><w:b/></w:rPr>" if b else ""}<w:t xml:space="preserve">{t}</w:t></w:r>'
# 워드가 실제로 남기는 쪼갬: 맞춤법 표시(proofErr), 책갈피, 서식 바뀜(rsid)
P = [wr("가정통신문 수신: ") + wr("{{") + wr("이름", True) + wr("}}") + wr(" 학부모님"),
     wr("{{학") + '<w:proofErr w:type="spellStart"/>' + wr("년}}") + '<w:proofErr w:type="spellEnd"/>' + wr("학년 {{반}}반 {{번") + '<w:bookmarkStart w:id="0" w:name="a"/><w:bookmarkEnd w:id="0"/>' + wr("호}}번"),
     wr("보호자 {{보호자}} 님 ({{연락") + wr("처}}", True) + wr(")"), wr("납부 금액: {") + wr("{금액}} 원")]
cells = "".join(f'<w:tc><w:p>{c}</w:p></w:tc>' for c in (wr("{{이름}}"), wr("{{학년}}-{{반}}"), wr("{{금") + wr("액}}", True) + wr("원")))
docx(f"{OUT}/양식.docx", "".join(f"<w:p>{p}</w:p>" for p in P) + f"<w:tbl><w:tr>{cells}</w:tr></w:tbl>")
PH = re.compile(r"\{\{([^{}]+)\}\}")
def esc(s): return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
def unesc(s): return s.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
def fill(xml, para, tnode, data, naive=False):  # 문단마다 글자 칸(<w:t>/<hp:t>)을 이어 붙여 {{키}}를 찾고, 시작 칸에 값을 넣고 나머지 칸에서 지운다
    miss = set()
    def one_para(m):
        p = m.group(0); spans = [(t.start(2), t.end(2)) for t in tnode.finditer(p)]
        texts = [unesc(p[a:b]) for a, b in spans]
        if naive: texts = [PH.sub(lambda k: data.get(k.group(1), k.group(0)), t) for t in texts]
        else:
            joined = "".join(texts); owner = [i for i, t in enumerate(texts) for _ in t]
            for k in reversed(list(PH.finditer(joined))):
                key = k.group(1).strip()
                if key not in data: miss.add(key); continue
                a, b = k.start(), k.end(); first = owner[a]; offs = [sum(len(t) for t in texts[:i]) for i in range(len(texts))]
                for i in sorted(set(owner[a:b]), reverse=True):
                    lo, hi = max(a, offs[i]) - offs[i], min(b, offs[i] + len(texts[i])) - offs[i]
                    texts[i] = texts[i][:lo] + (data[key] if i == first else "") + texts[i][hi:]
                joined = "".join(texts); owner = [i for i, t in enumerate(texts) for _ in t]
        out, last = [], 0
        for (a, b), t in zip(spans, texts): out.append(p[last:a] + esc(t)); last = b
        return "".join(out) + p[last:]
    return para.sub(one_para, xml), miss
WP, WT = re.compile(r"<w:p[ >].*?</w:p>", re.S), re.compile(r"(<w:t(?: [^>]*)?>)(.*?)(?=</w:t>)", re.S)
HP, HT = re.compile(r"<hp:p[ >].*?</hp:p>", re.S), re.compile(r"(<hp:t>)(.*?)(?=</hp:t>)", re.S)
def gen(tpl, part_pat, para, tnode, data, naive=False, prv=True):
    zi = zipfile.ZipFile(tpl); b = io.BytesIO(); left = 0; miss = set(); body = ""
    with zipfile.ZipFile(b, "w") as zo:
        for it in zi.infolist():
            d = zi.read(it.filename)
            if re.fullmatch(part_pat, it.filename):
                x, m = fill(d.decode(), para, tnode, data, naive); miss |= m; left += len(PH.findall("".join(unesc(t.group(2)) for t in tnode.finditer(x)))) + sum(x.count(s) for s in ("{{", "}}")) // 2 * 0
                d = x.encode(); body += "".join(unesc(t.group(2)) for t in tnode.finditer(x))
            if it.filename == "Preview/PrvText.txt" and prv: d = body[:1000].encode("utf-8")  # 미리보기 글자도 새로 써야 다른 사람 자료·{{}}가 안 남는다
            zo.writestr(copy.copy(it), d, compress_type=it.compress_type)
    return b.getvalue(), left, miss, body
# 한글 양식: 견본 문서 첫 문단들에 {{키}}를 글자 묶음 여러 개로 쪼개 심는다(서식 번호가 다른 run)
zi = zipfile.ZipFile(HWPX); sec = zi.read("Contents/section0.xml").decode(); n = 0
def plant(m):
    global n; n += 1
    if n > 4: return m.group(0)
    return m.group(1) + ["{{이름}} 학생 ", "{{학</hp:t></hp:run><hp:run charPrIDRef=\"1\"><hp:t>년}}학년 {{반}}반", "보호자 {{보호", "연락처 {{연락처}} 금액 {{금액}}원"][n - 1] + "</hp:t>"
sec = re.sub(r"(<hp:t>)([^<]*)</hp:t>", plant, sec, count=6)
# 2번째 묶음 닫기: '보호' 다음 run에 '자}}' (쪼갠 자리)
sec2 = sec.replace("보호자 {{보호</hp:t>", "보호자 {{보호</hp:t></hp:run><hp:run charPrIDRef=\"2\"><hp:t>자}} 님</hp:t>", 1)
with zipfile.ZipFile(f"{OUT}/양식.hwpx", "w") as zo:
    for it in zi.infolist():  # 한글처럼 미리보기(PrvText.txt)에도 양식 글자({{키}} 포함)를 넣어 둔다
        d = sec2.encode() if it.filename == "Contents/section0.xml" else ("".join(unesc(t.group(2)) for t in HT.finditer(sec2))[:1000].encode() if it.filename == "Preview/PrvText.txt" else zi.read(it.filename))
        zo.writestr(copy.copy(it), d, compress_type=it.compress_type)
for kind, tpl, pat, para, tnode in (("docx", f"{OUT}/양식.docx", r"word/document\.xml", WP, WT), ("hwpx", f"{OUT}/양식.hwpx", r"Contents/section\d+\.xml", HP, HT)):
    tot = len(PH.findall("".join(unesc(t.group(2)) for t in tnode.finditer(zipfile.ZipFile(tpl).read(re.sub(r"\\d\+|\\", "", pat).replace("section.xml", "section0.xml")).decode()))))
    raw = zipfile.ZipFile(tpl).read("word/document.xml" if kind == "docx" else "Contents/section0.xml").decode()
    joined = "".join(unesc(t.group(2)) for t in tnode.finditer(raw)); split = sum(1 for k in PH.finditer(joined)) - sum(len(PH.findall(unesc(t.group(2)))) for t in tnode.finditer(raw))
    _, nl, _, _ = gen(tpl, pat, para, tnode, people[0], naive=True)
    t0 = time.perf_counter(); zb = io.BytesIO(); bad_xml = 0; left = 0; bodies = []
    with zipfile.ZipFile(zb, "w", zipfile.ZIP_DEFLATED) as zo:
        for i, d in enumerate(people):
            b, l, miss, body = gen(tpl, pat, para, tnode, d); left += l; bodies.append(body)
            z = zipfile.ZipFile(io.BytesIO(b)); part = "word/document.xml" if kind == "docx" else "Contents/section0.xml"
            try: ET.fromstring(z.read(part))
            except ET.ParseError: bad_xml += 1
            zo.writestr(f"{i+1:03d}_{d['이름'][:3]}.{kind}", b)
            if i < 3: open(f"{OUT}/out{i}.{kind}", "wb").write(b)
    dt = time.perf_counter() - t0; ok = sum(d["이름"] in body and d["금액"] in body and d["연락처"] in body for d, body in zip(people, bodies))
    print(f"{kind}: placeholders {len(PH.findall(joined))} in template, {split} split across runs; naive per-run replace leaves {nl} unfilled | ours: 300 files {dt*1e3:.0f} ms ({300/dt:.0f}/s), zip {len(zb.getvalue())/1e3:.0f} KB, left {left}, values present {ok}/300, broken XML {bad_xml}")
# 워드 결과를 LibreOffice로 열어 글자 확인(독립 판독기)
args = []
for i in range(3): args += [f"{OUT}/out{i}.docx", f"{OUT}/out{i}.txt", "Text"]
subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "lo_multi.py")] + args, capture_output=True)
for i in range(3):
    t = open(f"{OUT}/out{i}.txt", encoding="utf-8-sig", errors="replace").read(); d = people[i]
    print(f"LibreOffice out{i}.docx: {{{{ left={t.count('{{')}, name={d['이름'] in t}, amount={d['금액'] in t}, phone={d['연락처'] in t}")
for rew in (False, True):
    b, _, _, _ = gen(f"{OUT}/양식.hwpx", r"Contents/section\d+\.xml", HP, HT, people[0], prv=rew); pv = zipfile.ZipFile(io.BytesIO(b)).read("Preview/PrvText.txt").decode()
    print(f"hwpx preview (Preview/PrvText.txt) {'rewritten' if rew else 'kept as template'}: has '{{{{'={'{{' in pv}, has name={people[0]['이름'] in pv}")
