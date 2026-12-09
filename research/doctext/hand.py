#!/usr/bin/env python3
"""Hand-written edge-case documents for doctext, with what a reader sees in each.

    hand.py OUTDIR          write the fixtures (unpacked) and their expected JSON
    hand.py OUTDIR --check  also pack them and show LibreOffice's text export of the
                            .docx and .odt ones next to the expectation (for review)

Each fixture is a directory `OUTDIR/hand-<name>.<kind>` holding the package
parts, and `OUTDIR/hand-<name>.<kind>.<reading>.json` for the readings of
tracked changes it pins (accept, and reject/show where the file has changes).
The expectations are written here by hand from the formats' rules (ECMA-376,
OWPML, ODF 1.3), not by running doctext.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import zipfile


def para(text="", style_level=0, list_level=0, label="", marks=()):
    return {"type": "para", "style_level": style_level, "list_level": list_level, "list_label": label,
            "text": text, "marks": [{"kind": k, "start": s, "end": e} for k, s, e in marks]}


def table(rows):
    return {"type": "table", "rows": rows}


def note(kind, label, *blocks):
    return {"type": "note", "kind": kind, "label": label, "blocks": list(blocks)}


def doc(blocks, rev=False, hidden=False):
    return {"has_revisions": rev, "has_hidden": hidden, "blocks": blocks}


# --------------------------------------------------------------------------- DOCX

W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" ' \
    'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" ' \
    'xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" ' \
    'xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" ' \
    'xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" ' \
    'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" ' \
    'xmlns:v="urn:schemas-microsoft-com:vml" ' \
    'xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"'

CT = '''<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>
<Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/>
<Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>
<Override PartName="/word/header2.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>
<Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>
</Types>'''

ROOT_RELS = '''<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>'''

DOC_RELS = '''<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rS" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
<Relationship Id="rN" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>
<Relationship Id="rF" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/>
<Relationship Id="rH1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/>
<Relationship Id="rH2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header2.xml"/>
<Relationship Id="rF1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/>
<Relationship Id="rX" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/" TargetMode="External"/>
</Relationships>'''

STYLES = '''<?xml version="1.0" encoding="UTF-8"?>
<w:styles %s>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Jo"><w:name w:val="조"/><w:basedOn w:val="Normal"/>
  <w:pPr><w:numPr><w:numId w:val="1"/></w:numPr><w:outlineLvl w:val="0"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="HiddenPara"><w:name w:val="Hidden Para"/><w:rPr><w:vanish/></w:rPr></w:style>
<w:style w:type="character" w:styleId="HiddenChar"><w:name w:val="Hidden Char"/><w:rPr><w:vanish/></w:rPr></w:style>
<w:style w:type="character" w:styleId="Shown"><w:name w:val="Shown"/><w:basedOn w:val="HiddenChar"/><w:rPr><w:vanish w:val="0"/></w:rPr></w:style>
</w:styles>''' % W

NUMBERING = '''<?xml version="1.0" encoding="UTF-8"?>
<w:numbering %s>
<w:abstractNum w:abstractNumId="10"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:pStyle w:val="Jo"/><w:lvlText w:val="제%%1조"/></w:lvl></w:abstractNum>
<w:abstractNum w:abstractNumId="20">
  <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%%1."/></w:lvl>
  <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="ganada"/><w:lvlText w:val="%%2."/></w:lvl>
  <w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:isLgl/><w:lvlText w:val="%%1.%%2.%%3"/></w:lvl>
</w:abstractNum>
<w:abstractNum w:abstractNumId="30">
  <w:lvl w:ilvl="0"><w:start w:val="3"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%%1)"/></w:lvl>
  <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="&#xF0B7;"/><w:rPr><w:rFonts w:ascii="Symbol" w:hAnsi="Symbol"/></w:rPr></w:lvl>
</w:abstractNum>
<w:num w:numId="1"><w:abstractNumId w:val="10"/></w:num>
<w:num w:numId="2"><w:abstractNumId w:val="20"/></w:num>
<w:num w:numId="3"><w:abstractNumId w:val="30"/></w:num>
<w:num w:numId="4"><w:abstractNumId w:val="30"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num>
</w:numbering>''' % W

FOOTNOTES = '''<?xml version="1.0" encoding="UTF-8"?>
<w:footnotes %s>
<w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>
<w:footnote w:id="5"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> 근거 법령</w:t></w:r></w:p></w:footnote>
<w:footnote w:id="6"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:tab/><w:t>셀 안 각주</w:t></w:r></w:p></w:footnote>
</w:footnotes>''' % W


def hdr(tag, text):
    return '<?xml version="1.0" encoding="UTF-8"?><w:%s %s><w:p><w:r><w:t>%s</w:t></w:r></w:p></w:%s>' % (tag, W, text, tag)


def r(t, rpr=""):
    return '<w:r>%s<w:t xml:space="preserve">%s</w:t></w:r>' % (rpr, t)


def p(inner, ppr=""):
    return "<w:p>%s%s</w:p>" % ("<w:pPr>%s</w:pPr>" % ppr if ppr else "", inner)


TEXTBOX = '''<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wp:anchor><a:graphic><a:graphicData><wps:wsp><wps:txbx><w:txbxContent>%s</w:txbxContent></wps:txbx></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict><v:shape><v:textbox><w:txbxContent>%s</w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback></mc:AlternateContent></w:r>''' % (p(r("상자 안 글")), p(r("상자 안 글")))

BODY = "".join([
    p(r("목적"), '<w:pStyle w:val="Jo"/>'),
    p(r("정의"), '<w:pStyle w:val="Jo"/>'),
    p(r("둘째 수준 제목"), '<w:pStyle w:val="Heading2"/>'),
    p(r("첫째"), '<w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr>'),
    p(r("가 항목"), '<w:numPr><w:ilvl w:val="1"/><w:numId w:val="2"/></w:numPr>'),
    p(r("나 항목"), '<w:numPr><w:ilvl w:val="1"/><w:numId w:val="2"/></w:numPr>'),
    p(r("법식 번호"), '<w:numPr><w:ilvl w:val="2"/><w:numId w:val="2"/></w:numPr>'),
    p(r("셋부터"), '<w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr>'),
    p(r("기호"), '<w:numPr><w:ilvl w:val="1"/><w:numId w:val="3"/></w:numPr>'),
    p(r("다시 하나"), '<w:numPr><w:ilvl w:val="0"/><w:numId w:val="4"/></w:numPr>'),
    p(r("번호 없앰"), '<w:pStyle w:val="Jo"/><w:numPr><w:numId w:val="0"/></w:numPr>'),
    # fields: instruction text never shows; the result does
    p(r("쪽 ") + '<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r>'
      '<w:r><w:fldChar w:fldCharType="separate"/></w:r>' + r("7") + '<w:r><w:fldChar w:fldCharType="end"/></w:r>'
      + r(", 날짜 ") + '<w:fldSimple w:instr=" DATE ">' + r("2026-12-09") + '</w:fldSimple>'),
    p('<w:sdt><w:sdtPr><w:alias w:val="칸"/></w:sdtPr><w:sdtContent>' + r("내용칸") + '</w:sdtContent></w:sdt>'
      + r(" ") + '<w:hyperlink r:id="rX">' + r("링크") + '</w:hyperlink>'
      + '<w:smartTag w:element="x">' + r(" 태그") + '</w:smartTag>'),
    p(r("앞 글") + TEXTBOX),
    # deleted paragraph mark: accepted, the two paragraphs are one
    p(r("지운 표시 "), '<w:rPr><w:del w:id="1" w:author="a" w:date="2026-01-01T00:00:00Z"/></w:rPr>'),
    p(r("다음 문단")),
    p(r("갑은 ") + '<w:del w:id="2" w:author="a"><w:r><w:delText>30일</w:delText></w:r></w:del>'
      + '<w:ins w:id="3" w:author="a">' + r("60일") + '</w:ins>' + r(" 안에 지급한다.")),
    '<w:tbl><w:tblPr/><w:tblGrid><w:gridCol/><w:gridCol/><w:gridCol/></w:tblGrid>'
    '<w:tr><w:trPr><w:gridBefore w:val="1"/></w:trPr><w:tc>' + p(r("b1")) + '</w:tc><w:tc>' + p(r("c1")) + '</w:tc></w:tr>'
    '<w:tr><w:trPr><w:ins w:id="4" w:author="a"/></w:trPr><w:tc>' + p(r("새")) + '</w:tc><w:tc>' + p(r("행")) + '</w:tc><w:tc>' + p(r("x")) + '</w:tc></w:tr>'
    '<w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr>' + p(r("세로")) + '</w:tc><w:tc>' + p(r("e")) + '</w:tc><w:tc>'
    + p(r("셀") + '<w:r><w:footnoteReference w:id="6"/></w:r>') + '</w:tc></w:tr>'
    '<w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr>' + p("") + '</w:tc><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr>'
    + p(r("합침"), '<w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr>') + p(r("둘째 줄")) + '</w:tc></w:tr></w:tbl>',
    p(r("숨김", '<w:rPr><w:rStyle w:val="HiddenChar"/></w:rPr>') + r("보임", '<w:rPr><w:rStyle w:val="Shown"/></w:rPr>')
      + r("직접", '<w:rPr><w:vanish/></w:rPr>')),
    p(r("숨은 문단"), '<w:pStyle w:val="HiddenPara"/>'),
    p('<w:r><w:t>a</w:t><w:tab/><w:t>b</w:t><w:br/><w:t>c</w:t><w:noBreakHyphen/><w:t>d</w:t><w:softHyphen/>'
      '<w:sym w:font="Wingdings" w:char="F0E0"/><w:sym w:font="Symbol" w:char="F0B7"/><w:br w:type="page"/></w:r>'),
    p(r("본문") + '<w:r><w:footnoteReference w:id="5"/></w:r>' + r(" 식 ")
      + '<m:oMath><m:r><m:t>x=1</m:t></m:r></m:oMath>'),
    '<w:sectPr><w:headerReference w:type="default" r:id="rH1"/><w:headerReference w:type="first" r:id="rH2"/>'
    '<w:footerReference w:type="default" r:id="rF1"/><w:titlePg/></w:sectPr>',
])

DOCUMENT = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<w:document %s><w:body>%s</w:body></w:document>' % (W, BODY)


def docx_expect(view):
    acc, rej, show = view == "accept", view == "reject", view == "show"
    b = [
        note("header", "", para("머리글")),
        note("header", "first", para("첫 쪽 머리글")),
        note("footer", "", para("바닥글 1쪽")),
        para("목적", 1, 0, "제1조"),
        para("정의", 1, 0, "제2조"),
        para("둘째 수준 제목", 2),
        para("첫째", 0, 1, "1."),
        para("가 항목", 0, 2, "가."),
        para("나 항목", 0, 2, "나."),
        para("법식 번호", 0, 3, "1.2.1"),
        para("셋부터", 0, 1, "III)"),
        para("기호", 0, 2, "•"),
        para("다시 하나", 0, 1, "I)"),
        para("번호 없앰", 1),
        para("쪽 7, 날짜 2026-12-09"),
        para("내용칸 링크 태그"),
        para("앞 글"),
        para("상자 안 글"),
    ]
    if acc:
        b.append(para("지운 표시 다음 문단"))
    else:
        b += [para("지운 표시 "), para("다음 문단")]
    if acc:
        b.append(para("갑은 60일 안에 지급한다."))
    elif rej:
        b.append(para("갑은 30일 안에 지급한다."))
    else:
        b.append(para("갑은 30일60일 안에 지급한다.", marks=[("deleted", 3, 6), ("inserted", 6, 9)]))
    rows = [["", "b1", "c1"]]
    if not rej:
        rows.append(["새", "행", "x"])
    rows += [["세로", "e", "셀1"], ["", "2. 합침\n둘째 줄", ""]]
    b.append(table(rows))
    b.append(note("footnote", "1", para("셀 안 각주")))
    b += [
        para("숨김보임직접", marks=[("hidden", 0, 2), ("hidden", 4, 6)]),
        para("숨은 문단", marks=[("hidden", 0, 5)]),
        para("a\tb\nc‑d­➔•"),
        para("본문2 식 x=1", marks=[("note-ref", 2, 3)]),
        note("footnote", "2", para("근거 법령")),
    ]
    return doc(b, rev=True, hidden=True)


def write_docx(out):
    files = {
        "[Content_Types].xml": CT, "_rels/.rels": ROOT_RELS, "word/_rels/document.xml.rels": DOC_RELS,
        "word/document.xml": DOCUMENT, "word/styles.xml": STYLES, "word/numbering.xml": NUMBERING,
        "word/footnotes.xml": FOOTNOTES, "word/header1.xml": hdr("hdr", "머리글"),
        "word/header2.xml": hdr("hdr", "첫 쪽 머리글"), "word/footer1.xml": hdr("ftr", "바닥글 1쪽"),
    }
    d = os.path.join(out, "hand-word.docx")
    put(d, files)
    for v in ("accept", "reject", "show"):
        dump(os.path.join(out, "hand-word.docx.%s.json" % v), docx_expect(v))
    # strict OOXML namespaces, a UTF-16 part, and no _rels/.rels (default part name)
    strict = DOCUMENT.replace("http://schemas.openxmlformats.org/wordprocessingml/2006/main",
                              "http://purl.oclc.org/ooxml/wordprocessingml/main")
    body = '<w:document xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main"><w:body>%s%s</w:body></w:document>' % (
        p(r("엄격한 형식 &amp; 엔티티 &#xD55C;&#44544;")), p('<w:r><w:t><![CDATA[<CDATA> 그대로]]></w:t></w:r>'))
    d2 = os.path.join(out, "hand-strict.docx")
    put(d2, {"word/document.xml": b"\xff\xfe" + ('<?xml version="1.0" encoding="UTF-16"?>' + body).encode("utf-16-le")})
    dump(os.path.join(out, "hand-strict.docx.accept.json"),
         doc([para("엄격한 형식 & 엔티티 한글"), para("<CDATA> 그대로")]))
    return strict


# --------------------------------------------------------------------------- HWPX

HNS = ('xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph" xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section" '
       'xmlns:hh="http://www.hancom.co.kr/hwpml/2011/head" xmlns:hc="http://www.hancom.co.kr/hwpml/2011/core"')

HEADER = '''<?xml version="1.0" encoding="UTF-8"?>
<hh:head %s version="1.4" secCnt="2"><hh:refList>
<hh:numberings itemCnt="2">
 <hh:numbering id="1" start="0">
  <hh:paraHead start="1" level="1" numFormat="DIGIT">^1.</hh:paraHead>
  <hh:paraHead start="1" level="2" numFormat="HANGUL_SYLLABLE">^2.</hh:paraHead>
 </hh:numbering>
 <hh:numbering id="2" start="0">
  <hh:paraHead start="1" level="1" numFormat="DIGIT">^1.</hh:paraHead>
  <hh:paraHead start="1" level="2" numFormat="DIGIT">^1-^2</hh:paraHead>
  <hh:paraHead start="1" level="3" numFormat="CIRCLED_HANGUL_SYLLABLE">^3</hh:paraHead>
 </hh:numbering>
</hh:numberings>
<hh:bullets itemCnt="1"><hh:bullet id="1" char="●" useImage="0"/></hh:bullets>
<hh:paraProperties itemCnt="6">
 <hh:paraPr id="0"><hh:heading type="NONE" idRef="0" level="0"/></hh:paraPr>
 <hh:paraPr id="1"><hh:heading type="OUTLINE" idRef="0" level="0"/></hh:paraPr>
 <hh:paraPr id="2"><hh:heading type="NUMBER" idRef="2" level="0"/></hh:paraPr>
 <hh:paraPr id="3"><hh:heading type="NUMBER" idRef="2" level="1"/></hh:paraPr>
 <hh:paraPr id="4"><hh:heading type="BULLET" idRef="1" level="0"/></hh:paraPr>
 <hh:paraPr id="5"><hh:heading type="OUTLINE" idRef="0" level="1"/></hh:paraPr>
 <hh:paraPr id="6"><hh:heading type="NUMBER" idRef="2" level="2"/></hh:paraPr>
</hh:paraProperties>
<hh:styles itemCnt="2"><hh:style id="0" type="PARA" name="바탕글" paraPrIDRef="0"/><hh:style id="2" type="PARA" name="개요 1" paraPrIDRef="1"/></hh:styles>
</hh:refList></hh:head>''' % HNS

HPF = '''<?xml version="1.0" encoding="UTF-8"?>
<opf:package xmlns:opf="http://www.idpf.org/2007/opf/"><opf:manifest>
<opf:item id="header" href="Contents/header.xml" media-type="application/xml"/>
<opf:item id="s1" href="Contents/section1.xml" media-type="application/xml"/>
<opf:item id="s0" href="Contents/section0.xml" media-type="application/xml"/>
</opf:manifest><opf:spine><opf:itemref idref="header"/><opf:itemref idref="s0"/><opf:itemref idref="s1"/></opf:spine></opf:package>'''


def hp(text_inner, pr="0", runs_extra="", style=None):
    st = ' styleIDRef="%s"' % style if style else ""
    return '<hp:p paraPrIDRef="%s"%s><hp:run charPrIDRef="0">%s<hp:t>%s</hp:t></hp:run></hp:p>' % (pr, st, runs_extra, text_inner)


def sub(*paras):
    return "<hp:subList>%s</hp:subList>" % "".join(paras)


SEC0 = '''<?xml version="1.0" encoding="UTF-8"?><hs:sec %s>
<hp:p paraPrIDRef="1"><hp:run><hp:secPr outlineShapeIDRef="1"><hp:footNotePr><hp:autoNumFormat type="CIRCLED_DIGIT" prefixChar="" suffixChar=""/></hp:footNotePr></hp:secPr>
<hp:ctrl><hp:header applyPageType="BOTH">%s</hp:header></hp:ctrl><hp:ctrl><hp:footer applyPageType="ODD">%s</hp:footer></hp:ctrl></hp:run>
<hp:run><hp:t>개요 하나</hp:t></hp:run></hp:p>
%s%s%s%s%s
<hp:p paraPrIDRef="0"><hp:run><hp:t>탭<hp:tab/>줄<hp:lineBreak/>바꿈<hp:nbSpace/>끝<hp:markpenBegin/>형광<hp:markpenEnd/></hp:t><hp:ctrl><hp:footNote number="1">%s</hp:footNote></hp:ctrl></hp:run></hp:p>
<hp:p paraPrIDRef="0"><hp:run><hp:tbl rowCnt="2" colCnt="2">
 <hp:tr><hp:tc>%s<hp:cellAddr colAddr="0" rowAddr="0"/><hp:cellSpan colSpan="1" rowSpan="1"/></hp:tc>
        <hp:tc>%s<hp:cellAddr colAddr="1" rowAddr="0"/><hp:cellSpan colSpan="1" rowSpan="1"/></hp:tc></hp:tr>
 <hp:tr><hp:tc>%s<hp:cellAddr colAddr="0" rowAddr="1"/><hp:cellSpan colSpan="2" rowSpan="1"/></hp:tc></hp:tr>
</hp:tbl></hp:run><hp:linesegarray/></hp:p>
<hp:p paraPrIDRef="0"><hp:run><hp:t>도형 앞</hp:t><hp:rect><hp:drawText>%s</hp:drawText></hp:rect></hp:run></hp:p>
<hp:p paraPrIDRef="0"><hp:run><hp:t>원래<hp:deleteBegin Id="1"/> 지움<hp:deleteEnd Id="1"/><hp:insertBegin Id="2"/> 넣음<hp:insertEnd Id="2"/></hp:t></hp:run></hp:p>
<hp:p styleIDRef="2"><hp:run><hp:t>스타일로 개요</hp:t></hp:run></hp:p>
</hs:sec>''' % (
    HNS,
    sub(hp("머리말")), sub(hp("홀수 꼬리말")),
    hp("번호 하나", "2"), hp("번호 하위", "3"), hp("깊은 번호", "6"), hp("번호 둘", "2"), hp("글머리", "4"),
    sub('<hp:p paraPrIDRef="0"><hp:run><hp:ctrl><hp:autoNum num="1" numType="FOOTNOTE"/></hp:ctrl><hp:t> 각주 본문</hp:t></hp:run></hp:p>'),
    sub(hp("가"), '<hp:p paraPrIDRef="0"><hp:run><hp:tbl rowCnt="1" colCnt="2"><hp:tr><hp:tc>%s<hp:cellAddr colAddr="0" rowAddr="0"/></hp:tc><hp:tc>%s<hp:cellAddr colAddr="1" rowAddr="0"/></hp:tc></hp:tr></hp:tbl></hp:run></hp:p>' % (sub(hp("x")), sub(hp("y")))),
    sub('<hp:p paraPrIDRef="0"><hp:run><hp:t>셀</hp:t><hp:ctrl><hp:footNote>%s</hp:footNote></hp:ctrl></hp:run></hp:p>' % sub(hp("셀 각주"))),
    sub(hp("합침")),
    sub(hp("도형 글")),
)

SEC1 = '<?xml version="1.0" encoding="UTF-8"?><hs:sec %s>%s%s</hs:sec>' % (HNS, hp("둘째 구역", "1"), hp("하위 개요", "5"))


def hwpx_expect(view):
    if view == "accept":
        change = para("원래 넣음")
    elif view == "reject":
        change = para("원래 지움")
    else:
        change = para("원래 지움 넣음", marks=[("deleted", 2, 5), ("inserted", 5, 8)])
    return doc([
        note("header", "", para("머리말")),
        note("footer", "odd", para("홀수 꼬리말")),
        para("개요 하나", 1, 0, "1."),
        para("번호 하나", 0, 1, "1."),
        para("번호 하위", 0, 2, "1-1"),
        para("깊은 번호", 0, 3, "㉮"),
        para("번호 둘", 0, 1, "2."),
        para("글머리", 0, 1, "●"),
        para("탭\t줄\n바꿈\u00a0끝형광①", marks=[("note-ref", 10, 11)]),
        note("footnote", "①", para("각주 본문")),
        table([["가\nx\ty", "셀②"], ["합침", ""]]),
        note("footnote", "②", para("셀 각주")),
        para("도형 앞"),
        para("도형 글"),
        change,
        para("스타일로 개요", 1, 0, "2."),
        para("둘째 구역", 1, 0, "3."),
        para("하위 개요", 2, 0, "가."),
    ], rev=True)


def write_hwpx(out):
    d = os.path.join(out, "hand-hangul.hwpx")
    put(d, {"mimetype": "application/hwp+zip", "Contents/content.hpf": HPF, "Contents/header.xml": HEADER,
            "Contents/section0.xml": SEC0, "Contents/section1.xml": SEC1})
    for v in ("accept", "reject", "show"):
        dump(os.path.join(out, "hand-hangul.hwpx.%s.json" % v), hwpx_expect(v))


# --------------------------------------------------------------------------- ODT

ONS = ('xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" '
       'xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" '
       'xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" '
       'xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" '
       'xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" '
       'xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" '
       'xmlns:loext="urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0" '
       'xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:dc="http://purl.org/dc/elements/1.1/"')

OSTYLES = '''<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles %s office:version="1.3"><office:styles>
<style:style style:name="HidPara" style:family="paragraph"><style:text-properties text:display="none"/></style:style>
<style:style style:name="HidChild" style:family="paragraph" style:parent-style-name="HidPara"/>
<text:outline-style style:name="Outline">
 <text:outline-level-style text:level="1" style:num-format="I" style:num-suffix="."/>
 <text:outline-level-style text:level="2" style:num-format="1" style:num-prefix="(" style:num-suffix=")"/>
</text:outline-style>
<text:list-style style:name="N">
 <text:list-level-style-number text:level="1" style:num-format="1" style:num-suffix="."/>
 <text:list-level-style-number text:level="2" style:num-format="a" style:num-suffix=")" text:display-levels="2"/>
</text:list-style>
<text:list-style style:name="K">
 <text:list-level-style-number text:level="1" style:num-format="가, 나, 다, ..." style:num-suffix="."/>
 <text:list-level-style-bullet text:level="2" text:bullet-char="▪"/>
</text:list-style>
</office:styles>
<office:master-styles>
 <style:master-page style:name="Standard"><style:header><text:p>머리말</text:p></style:header><style:header-left><text:p>짝수 머리말</text:p></style:header-left><style:footer><text:p/></style:footer></style:master-page>
 <style:master-page style:name="First"><style:footer><text:p>첫 쪽 꼬리말</text:p></style:footer></style:master-page>
</office:master-styles></office:document-styles>''' % ONS

OCONTENT = '''<?xml version="1.0" encoding="UTF-8"?>
<office:document-content %s office:version="1.3"><office:automatic-styles>
<style:style style:name="T1" style:family="text"><style:text-properties text:display="none"/></style:style>
</office:automatic-styles><office:body><office:text>
<text:tracked-changes>
 <text:changed-region text:id="d1"><text:deletion><office:change-info><dc:creator>a</dc:creator><dc:date>2026-01-01</dc:date></office:change-info><text:p>지운 문단</text:p></text:deletion></text:changed-region>
 <text:changed-region text:id="i1"><text:insertion><office:change-info><dc:creator>a</dc:creator><dc:date>2026-01-01</dc:date></office:change-info></text:insertion></text:changed-region>
</text:tracked-changes>
<text:sequence-decls><text:sequence-decl text:name="Table"/></text:sequence-decls>
<text:h text:outline-level="1">처음</text:h>
<text:h text:outline-level="2">하위</text:h>
<text:h text:outline-level="1" text:restart-numbering="true" text:start-value="5">다섯부터</text:h>
<text:h text:outline-level="1" text:is-list-header="true">번호 없는 제목</text:h>
<text:list text:style-name="N" xml:id="L1">
 <text:list-item><text:p>하나</text:p></text:list-item>
 <text:list-item><text:list><text:list-item><text:p>안쪽만</text:p></text:list-item></text:list></text:list-item>
 <text:list-item><text:p>둘</text:p><text:p>둘의 둘째 문단</text:p></text:list-item>
</text:list>
<text:p>   앞 공백   여러   칸<text:s text:c="3"/>세 칸<text:tab/>탭<text:line-break/>줄 <text:span text:style-name="T1">숨김</text:span> <text:a xlink:href="https://example.com/">링크</text:a></text:p>
<text:list text:style-name="N" text:continue-numbering="true">
 <text:list-item><text:p>셋 (이어서)</text:p></text:list-item>
</text:list>
<text:list text:style-name="N">
 <text:list-header><text:p>머리 항목</text:p></text:list-header>
 <text:list-item><text:p>새 하나</text:p></text:list-item>
 <text:list-item text:start-value="9"><text:p>아홉</text:p></text:list-item>
</text:list>
<text:list text:style-name="K"><text:list-item><text:p>가 항목</text:p><text:list><text:list-item><text:p>네모</text:p></text:list-item></text:list></text:list-item></text:list>
<text:list text:style-name="N" text:continue-list="L1"><text:list-item><text:p>L1에 이어서</text:p></text:list-item></text:list>
<text:p text:style-name="HidChild">숨은 문단</text:p>
<text:p>각주<text:note text:id="n1" text:note-class="footnote"><text:note-citation text:label="*">*</text:note-citation><text:note-body><text:p>별표 각주</text:p></text:note-body></text:note> 끝</text:p>
<text:change text:change-id="d1"/>
<text:p>변경 <text:change-start text:change-id="i1"/>넣은 글<text:change-end text:change-id="i1"/>.</text:p>
<table:table table:name="T"><table:table-column table:number-columns-repeated="2"/>
 <table:table-header-rows><table:table-row><table:table-cell><text:p>머리</text:p></table:table-cell><table:table-cell><text:p>칸</text:p></table:table-cell></table:table-row></table:table-header-rows>
 <table:table-row><table:table-cell><table:table table:name="In"><table:table-row><table:table-cell><text:p>안</text:p></table:table-cell><table:table-cell><text:p>표</text:p></table:table-cell></table:table-row></table:table></table:table-cell><table:table-cell table:number-columns-repeated="1"><text:p>오른쪽</text:p></table:table-cell></table:table-row>
 <table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="2"/></table:table-row>
</table:table>
<text:p>그림 앞<draw:frame draw:name="F"><draw:text-box><text:p>상자 글</text:p></draw:text-box></draw:frame></text:p>
<text:section text:name="S"><text:p>구역 안</text:p></text:section>
</office:text></office:body></office:document-content>''' % ONS


def odt_expect(view):
    b = [
        note("header", "", para("머리말")),
        note("header", "even", para("짝수 머리말")),
        note("footer", "", para("첫 쪽 꼬리말")),
        para("처음", 1, 0, "I."),
        para("하위", 2, 0, "(1)"),
        para("다섯부터", 1, 0, "V."),
        para("번호 없는 제목", 1),
        para("하나", 0, 1, "1."),
        para("안쪽만", 0, 2, "1.a)"),
        para("둘", 0, 1, "2."),
        para("둘의 둘째 문단", 0, 1),
        para("앞 공백 여러 칸   세 칸\t탭\n줄 숨김 링크", marks=[("hidden", 20, 22)]),
        para("셋 (이어서)", 0, 1, "3."),
        para("머리 항목", 0, 1),
        para("새 하나", 0, 1, "1."),
        para("아홉", 0, 1, "9."),
        para("가 항목", 0, 1, "가."),
        para("네모", 0, 2, "▪"),
        para("L1에 이어서", 0, 1, "4."),
        para("숨은 문단", marks=[("hidden", 0, 5)]),
        para("각주* 끝", marks=[("note-ref", 2, 3)]),
        note("footnote", "*", para("별표 각주")),
    ]
    if view == "reject":
        b.append(para("지운 문단"))
        b.append(para("변경 ."))
    elif view == "show":
        b.append(para("지운 문단", marks=[("deleted", 0, 5)]))
        b.append(para("변경 넣은 글.", marks=[("inserted", 3, 7)]))
    else:
        b.append(para("변경 넣은 글."))
    b += [
        table([["머리", "칸"], ["안\t표", "오른쪽"], ["", ""], ["", ""]]),
        para("그림 앞"),
        para("상자 글"),
        para("구역 안"),
    ]
    return doc(b, rev=True, hidden=True)


def write_odt(out):
    d = os.path.join(out, "hand-open.odt")
    manifest = ('<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">'
                '<manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.text"/>'
                '<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>'
                '<manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/></manifest:manifest>')
    put(d, {"mimetype": "application/vnd.oasis.opendocument.text", "content.xml": OCONTENT, "styles.xml": OSTYLES,
            "META-INF/manifest.xml": manifest})
    for v in ("accept", "reject", "show"):
        dump(os.path.join(out, "hand-open.odt.%s.json" % v), odt_expect(v))


# --------------------------------------------------------------------------- tracked changes across paragraphs

# The same contract in Word and in OpenDocument, with tracked changes that cross
# paragraph boundaries: an inserted paragraph, a deleted paragraph, a moved
# paragraph, a deleted paragraph mark, an insertion that starts inside a
# paragraph and ends at the next heading, and runs inside one paragraph. The
# OpenDocument part is written the way LibreOffice saves the Word file
# (change-start in one paragraph and change-end at the start of the next;
# deleted paragraphs as a change point holding <text:p>...</text:p><text:p/>).
# `hand.py OUT --check` runs LibreOffice's own Accept All / Reject All on both
# files: they agree with the expectation except one paragraph of the .odt, a
# deleted body paragraph restored in front of a heading, which LibreOffice
# restores with the heading's look; doctext keeps the look stored with the
# deleted paragraph, as the .docx has it.

TW = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'


def tw_change(kind, i):
    return '<w:%s w:id="%d" w:author="kim" w:date="2026-12-01T00:00:00Z"/>' % (kind, i)


def tw_h(t):
    return '<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>%s</w:t></w:r></w:p>' % t


def tw_p(inner, mark=""):
    ppr = "<w:pPr><w:rPr>%s</w:rPr></w:pPr>" % mark if mark else ""
    return "<w:p>%s%s</w:p>" % (ppr, inner)


def tw_run(t, kind=None, i=0):
    tag = "delText" if kind in ("del", "moveFrom") else "t"
    run = '<w:r><w:%s xml:space="preserve">%s</w:%s></w:r>' % (tag, t, tag)
    if kind:
        return '<w:%s w:id="%d" w:author="kim" w:date="2026-12-01T00:00:00Z">%s</w:%s>' % (kind, i, run, kind)
    return run


TDOC = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document %s><w:body>' % TW + "".join([
    tw_h("제1조(목적)"), tw_p(tw_run("갑은 원래 문장을 쓴다.")),
    tw_p(tw_run("을은 개편한 문장을 쓴다.", "ins", 2), tw_change("ins", 1)),
    tw_h("제3조(계약 기간)"), tw_p(tw_run("기간은 1년이다.")),
    tw_p(tw_run("을은 납품한 물품을 검사한다.", "del", 4), tw_change("del", 3)),
    tw_h("제8조(비밀 유지)"), tw_p(tw_run("비밀을 지킨다.")),
    tw_p(tw_run("옮긴 문장이다.", "moveFrom", 6), tw_change("moveFrom", 5)),
    tw_p(tw_run("중간 문장.")),
    tw_p(tw_run("옮긴 문장이다.", "moveTo", 8), tw_change("moveTo", 7)),
    tw_h("제10조(분쟁 해결)"), tw_p(tw_run("법원에서 해결한다.")),
    # no xml:space="preserve": the spaces around the word are not text
    tw_p(tw_run("문단 안 ") + '<w:ins w:id="9" w:author="kim" w:date="2026-12-01T00:00:00Z"><w:r><w:t> 삽입과 </w:t></w:r></w:ins>'
         + tw_run("삭제", "del", 10) + tw_run(".")),
    tw_p(tw_run("문단 표시만 지운 앞 "), tw_change("del", 11)), tw_p(tw_run("뒤 문단.")),
    tw_p(tw_run("앞 글 ") + tw_run("덧붙인 글", "ins", 13), tw_change("ins", 12)),
    tw_h("제11조(효력)"),
]) + "<w:sectPr/></w:body></w:document>")

TSTYLES = ('<?xml version="1.0" encoding="UTF-8"?><w:styles %s><w:style w:type="paragraph" w:default="1" w:styleId="Normal">'
           '<w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/>'
           '<w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style></w:styles>' % TW)


def to_region(i, kind, inner=""):
    return ('<text:changed-region xml:id="ct%d" text:id="ct%d"><text:%s><office:change-info><dc:creator>kim</dc:creator>'
            '<dc:date>2026-12-01</dc:date></office:change-info>%s</text:%s></text:changed-region>' % (i, i, kind, inner, kind))


TO_H = '<text:h text:style-name="Heading_20_1" text:outline-level="1">%s</text:h>'
TO_P = '<text:p text:style-name="Standard">%s</text:p>'

TCONTENT = ('<?xml version="1.0" encoding="UTF-8"?><office:document-content %s office:version="1.3"><office:body><office:text>'
            '<text:tracked-changes text:track-changes="false">' % ONS + "".join([
                to_region(1, "insertion"),
                to_region(2, "deletion", TO_P % "을은 납품한 물품을 검사한다." + '<text:h text:style-name="Heading_20_1" text:outline-level="1"/>'),
                to_region(3, "deletion", TO_P % "옮긴 문장이다." + '<text:p text:style-name="Standard"/>'),
                to_region(4, "insertion"),
                to_region(5, "insertion"),
                to_region(6, "deletion", TO_P % "삭제"),
                to_region(7, "deletion", '<text:p text:style-name="Standard"/><text:p text:style-name="Standard"/>'),
                to_region(8, "insertion"),
            ]) + "</text:tracked-changes>" + "".join([
                TO_H % "제1조(목적)", TO_P % "갑은 원래 문장을 쓴다.",
                TO_P % '<text:change-start text:change-id="ct1"/>을은 개편한 문장을 쓴다.',
                TO_H % '<text:change-end text:change-id="ct1"/>제3조(계약 기간)', TO_P % "기간은 1년이다.",
                TO_H % '<text:change text:change-id="ct2"/>제8조(비밀 유지)', TO_P % "비밀을 지킨다.",
                TO_P % '<text:change text:change-id="ct3"/>중간 문장.',
                TO_P % '<text:change-start text:change-id="ct4"/>옮긴 문장이다.',
                TO_H % '<text:change-end text:change-id="ct4"/>제10조(분쟁 해결)', TO_P % "법원에서 해결한다.",
                TO_P % ('문단 안 <text:change-start text:change-id="ct5"/>삽입과<text:change-end text:change-id="ct5"/>'
                        '<text:change text:change-id="ct6"/>.'),
                TO_P % '문단 표시만 지운 앞 <text:change text:change-id="ct7"/>뒤 문단.',
                TO_P % '앞 글 <text:change-start text:change-id="ct8"/>덧붙인 글',
                TO_H % '<text:change-end text:change-id="ct8"/>제11조(효력)',
            ]) + "</office:text></office:body></office:document-content>")


def tracked_expect(view):
    """The same for both files. Rejected, a paragraph whose mark was inserted joins
    the next one and the joined paragraph keeps the first one's look if text of it
    stays (Writer's rule); restored deleted paragraphs are paragraphs again."""
    h = lambda t: para(t, 1)
    if view == "accept":
        blocks = [h("제1조(목적)"), para("갑은 원래 문장을 쓴다."), para("을은 개편한 문장을 쓴다."), h("제3조(계약 기간)"),
                  para("기간은 1년이다."), h("제8조(비밀 유지)"), para("비밀을 지킨다."), para("중간 문장."),
                  para("옮긴 문장이다."), h("제10조(분쟁 해결)"), para("법원에서 해결한다."), para("문단 안 삽입과."),
                  para("문단 표시만 지운 앞 뒤 문단."), para("앞 글 덧붙인 글"), h("제11조(효력)")]
    elif view == "reject":
        blocks = [h("제1조(목적)"), para("갑은 원래 문장을 쓴다."), h("제3조(계약 기간)"), para("기간은 1년이다."),
                  para("을은 납품한 물품을 검사한다."), h("제8조(비밀 유지)"), para("비밀을 지킨다."), para("옮긴 문장이다."),
                  para("중간 문장."), h("제10조(분쟁 해결)"), para("법원에서 해결한다."), para("문단 안 삭제."),
                  para("문단 표시만 지운 앞 "), para("뒤 문단."), para("앞 글 제11조(효력)")]
    else:
        blocks = [h("제1조(목적)"), para("갑은 원래 문장을 쓴다."), para("을은 개편한 문장을 쓴다.", marks=[("inserted", 0, 14)]),
                  h("제3조(계약 기간)"), para("기간은 1년이다."), para("을은 납품한 물품을 검사한다.", marks=[("deleted", 0, 16)]),
                  h("제8조(비밀 유지)"), para("비밀을 지킨다."), para("옮긴 문장이다.", marks=[("deleted", 0, 8)]),
                  para("중간 문장."), para("옮긴 문장이다.", marks=[("inserted", 0, 8)]), h("제10조(분쟁 해결)"),
                  para("법원에서 해결한다."), para("문단 안 삽입과삭제.", marks=[("inserted", 5, 8), ("deleted", 8, 10)]),
                  para("문단 표시만 지운 앞 "), para("뒤 문단."), para("앞 글 덧붙인 글", marks=[("inserted", 4, 9)]),
                  h("제11조(효력)")]
    return doc(blocks, rev=True)


def write_tracked(out):
    rels = ('<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" '
            'Target="word/document.xml"/></Relationships>')
    drels = ('<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
             '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" '
             'Target="styles.xml"/></Relationships>')
    ct = ('<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
          '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
          '<Default Extension="xml" ContentType="application/xml"/>'
          '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
          '<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>')
    put(os.path.join(out, "hand-tracked.docx"), {"[Content_Types].xml": ct, "_rels/.rels": rels,
                                                 "word/_rels/document.xml.rels": drels, "word/document.xml": TDOC,
                                                 "word/styles.xml": TSTYLES})
    manifest = ('<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">'
                '<manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.text"/>'
                '<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>')
    put(os.path.join(out, "hand-tracked.odt"), {"mimetype": "application/vnd.oasis.opendocument.text",
                                                "content.xml": TCONTENT, "META-INF/manifest.xml": manifest})
    for name in ("hand-tracked.docx", "hand-tracked.odt"):
        for v in ("accept", "reject", "show"):
            dump(os.path.join(out, "%s.%s.json" % (name, v)), tracked_expect(v))


# --------------------------------------------------------------------------- common

def put(d, files):
    shutil.rmtree(d, ignore_errors=True)
    for name, data in files.items():
        path = os.path.join(d, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(data if isinstance(data, bytes) else data.encode("utf-8"))


def dump(path, obj):
    with open(path, "w", encoding="utf-8") as f:
        json.dump(obj, f, ensure_ascii=False, indent=1)
        f.write("\n")


def check(out):
    """Pack the .docx and .odt fixtures and print LibreOffice's text export of each,
    and LibreOffice's own accepted and rejected readings of the tracked-change pair
    (paragraph outline level and text) next to the expectation."""
    tmp = tempfile.mkdtemp()
    for name in ("hand-word.docx", "hand-open.odt", "hand-tracked.docx", "hand-tracked.odt"):
        src = os.path.join(out, name)
        pkg = os.path.join(tmp, name)
        with zipfile.ZipFile(pkg, "w", zipfile.ZIP_DEFLATED) as z:
            if os.path.exists(os.path.join(src, "mimetype")):
                z.write(os.path.join(src, "mimetype"), "mimetype", zipfile.ZIP_STORED)
            for root, _, files in os.walk(src):
                for f in sorted(files):
                    full = os.path.join(root, f)
                    if os.path.relpath(full, src) != "mimetype":
                        z.write(full, os.path.relpath(full, src))
        subprocess.run(["soffice", "--headless", "--convert-to", "txt:Text (encoded):UTF8", "--outdir", tmp, pkg],
                       capture_output=True, timeout=300)
        print("==> LibreOffice text of %s" % name)
        with open(os.path.join(tmp, name.rsplit(".", 1)[0] + ".txt"), encoding="utf-8-sig") as f:
            print(f.read())
    pair = [os.path.join(tmp, n) for n in ("hand-tracked.docx", "hand-tracked.odt")]
    jl = os.path.join(tmp, "uno.jsonl")
    subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "lo_revisions.py"), jl] + pair,
                   check=True, timeout=600)
    with open(jl, encoding="utf-8") as f:
        for line in f:
            lo = json.loads(line)
            want = [[b["style_level"], b["text"]] for b in tracked_expect(lo["reading"])["blocks"]]
            got = [[b[1], b[3]] for b in lo["blocks"] if b[0] == "p"]
            print("==> LibreOffice %s of %s: %s" % (lo["reading"], os.path.basename(lo["file"]),
                                                   "as expected" if got == want else "differs"))
            for g, w in zip(got, want):
                if g != w:
                    print("    LibreOffice %r, expected %r" % (g, w))


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    write_docx(out)
    write_hwpx(out)
    write_odt(out)
    write_tracked(out)
    if "--check" in sys.argv:
        check(out)


if __name__ == "__main__":
    main()
