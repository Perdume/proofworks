# tplfill split-placeholder corpus: hand-written Word and Hangul templates that store
# placeholders the way the programs really do (cut across runs by spell-check marks,
# bookmarks, formatting changes, tracked changes, hyperlinks), plus mail-merge fields,
# content controls, click-here fields (누름틀), text boxes, headers, footers, notes,
# nested tables, pictures and multiple sections.
#
# usage: python3 -I mkcorpus.py OUTDIR HWPX_BASE [--lo]
#   HWPX_BASE  a Hangul package to build on (crates/hwpxwrite/tests/data/demo-basic.hwpx)
#   --lo       also save every Word template again through LibreOffice (lo-*.docx)
import os, sys, io, zipfile, zlib, struct, subprocess, shutil, tempfile, re, copy

OUT, BASE = sys.argv[1], sys.argv[2]
LO = "--lo" in sys.argv
os.makedirs(OUT, exist_ok=True)

NS = ('xmlns:wpc="http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas" '
      'xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" '
      'xmlns:o="urn:schemas-microsoft-com:office:office" '
      'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
      'xmlns:v="urn:schemas-microsoft-com:vml" '
      'xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" '
      'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" '
      'xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" '
      'xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" '
      'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" mc:Ignorable="w14"')
DECL = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
CT_MAIN = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"
CT = "application/vnd.openxmlformats-officedocument.wordprocessingml."

def r(t, rpr=""):
    sp = ' xml:space="preserve"' if t != t.strip() else ""
    return f'<w:r>{"<w:rPr>"+rpr+"</w:rPr>" if rpr else ""}<w:t{sp}>{t}</w:t></w:r>'

def p(*runs, ppr=""):
    return f'<w:p w14:paraId="1A2B3C4D">{"<w:pPr>"+ppr+"</w:pPr>" if ppr else ""}{"".join(runs)}</w:p>'

def tbl(rows, w=3000):
    cols = max(len(x) for x in rows)
    g = "".join(f'<w:gridCol w:w="{w}"/>' for _ in range(cols))
    body = "".join("<w:tr>" + "".join(f'<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/></w:tcPr>{c}</w:tc>' for c in row) + "</w:tr>" for row in rows)
    return f'<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/><w:tblBorders><w:top w:val="single" w:sz="4"/><w:left w:val="single" w:sz="4"/><w:bottom w:val="single" w:sz="4"/><w:right w:val="single" w:sz="4"/><w:insideH w:val="single" w:sz="4"/><w:insideV w:val="single" w:sz="4"/></w:tblBorders></w:tblPr><w:tblGrid>{g}</w:tblGrid>{body}</w:tbl>'

SECT = '<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="851" w:footer="992" w:gutter="0"/><w:cols w:space="425"/></w:sectPr>'
STYLES = (DECL + '<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
          '<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Malgun Gothic" w:eastAsia="Malgun Gothic" w:hAnsi="Malgun Gothic"/><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults>'
          '<w:style w:type="paragraph" w:default="1" w:styleId="a"><w:name w:val="Normal"/></w:style>'
          '<w:style w:type="character" w:styleId="a3"><w:name w:val="Placeholder Text"/><w:rPr><w:color w:val="808080"/></w:rPr></w:style>'
          '<w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/></w:style>'
          '<w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:pPr><w:ind w:left="720"/></w:pPr></w:style>'
          '</w:styles>')
NUMBERING = (DECL + '<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
             '<w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/>'
             '<w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl>'
             '<w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="ganada"/><w:lvlText w:val="%2."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="1440" w:hanging="360"/></w:pPr></w:lvl>'
             '</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>')
SETTINGS = DECL + '<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{mm}<w:defaultTabStop w:val="800"/><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>'

def put(z, name, data):
    """A deflated member with a fixed date, so the corpus rebuilds byte for byte."""
    info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
    info.compress_type = zipfile.ZIP_DEFLATED
    info.external_attr = 0o644 << 16
    z.writestr(info, data)


def png(w, h, rgb):
    raw = b"".join(b"\x00" + bytes(rgb) * w for _ in range(h))
    def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")

# a tiny baseline JPEG is not needed: the thumbnail only has to be a part the engine drops
THUMB = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00\xff\xd9"

def docx(name, body, extra_parts=None, rels=None, settings_mm="", settings_rels=None, thumb=False, sect=SECT, numbering=False):
    extra_parts = extra_parts or {}
    rels = list(rels or [])
    rels += [("rIdStyles", REL + "styles", "styles.xml"), ("rIdSettings", REL + "settings", "settings.xml")]
    parts = {}
    overrides = {"/word/document.xml": CT_MAIN, "/word/styles.xml": CT + "styles+xml", "/word/settings.xml": CT + "settings+xml"}
    if numbering:
        rels.append(("rIdNum", REL + "numbering", "numbering.xml"))
        parts["word/numbering.xml"] = NUMBERING
        overrides["/word/numbering.xml"] = CT + "numbering+xml"
    for pn, (ct, data) in extra_parts.items():
        parts[pn] = data
        if ct:
            overrides["/" + pn] = ct
    defaults = {"rels": "application/vnd.openxmlformats-package.relationships+xml", "xml": "application/xml", "png": "image/png", "jpeg": "image/jpeg"}
    ctx = DECL + '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">' + "".join(
        f'<Default Extension="{e}" ContentType="{c}"/>' for e, c in defaults.items()) + "".join(
        f'<Override PartName="{k}" ContentType="{v}"/>' for k, v in overrides.items()) + "</Types>"
    root_rels = [("rId1", REL + "officeDocument", "word/document.xml")]
    if thumb:
        root_rels.append(("rId2", "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail", "docProps/thumbnail.jpeg"))
        parts["docProps/thumbnail.jpeg"] = THUMB
    def relxml(rs):
        return DECL + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">' + "".join(
            f'<Relationship Id="{i}" Type="{t}" Target="{g}"{" TargetMode=\"External\"" if g.startswith("file:") or g.startswith("http") else ""}/>' for i, t, g in rs) + "</Relationships>"
    doc = DECL + f'<w:document {NS}><w:body>{body}{sect}</w:body></w:document>'
    with zipfile.ZipFile(os.path.join(OUT, name), "w", zipfile.ZIP_DEFLATED) as z:
        put(z, "[Content_Types].xml", ctx)
        put(z, "_rels/.rels", relxml(root_rels))
        put(z, "word/document.xml", doc)
        put(z, "word/_rels/document.xml.rels", relxml(rels))
        put(z, "word/styles.xml", STYLES)
        put(z, "word/settings.xml", SETTINGS.format(mm=settings_mm))
        if settings_rels:
            put(z, "word/_rels/settings.xml.rels", relxml(settings_rels))
        for k, v in parts.items():
            put(z, k, v)

B = '<w:b/>'
RSID = '<w:rFonts w:hint="eastAsia"/>'
# 1. what Word leaves (P29): spell-check marks, bookmarks, formatting changes
body1 = (
    p(r("가정통신문 수신: "), r("{{"), r("이름", B), r("}}"), r(" 학부모님")) +
    p(r("{{학"), '<w:proofErr w:type="spellStart"/>', r("년}}"), '<w:proofErr w:type="spellEnd"/>', r("학년 {{반}}반 {{번"),
      '<w:bookmarkStart w:id="0" w:name="_GoBack"/><w:bookmarkEnd w:id="0"/>', r("호}}번")) +
    p(r("보호자 {{보호"), r("자}} 님 ({{연락", RSID), r("처}}", B), r(")")) +
    p(r("납부 금액: {"), r("{금액:쉼"), r("표}} 원")) +
    p(r("생일: {{생일:날짜}}, 주소: {{주"), '<w:r><w:lastRenderedPageBreak/><w:t>소}}</w:t></w:r>') +
    tbl([[p(r("{{이름}}")), p(r("{{학년}}-{{반}}")), p(r("{{금"), r("액}}", B), r("원"))]])
)
docx("word-split.docx", body1)

# 2. hyperlinks, smart tags, tracked changes
H = ('<w:hyperlink r:id="rIdLink" w:history="1">{}</w:hyperlink>')
body2 = (
    p(r("이름: "), H.format(r("{{이") + r("름}}", '<w:rStyle w:val="Hyperlink"/>'))) +
    p(r("연락처 {{연"), H.format(r("락처}}"))) +
    p('<w:smartTag w:uri="urn:schemas-microsoft-com:office:smarttags" w:element="PersonName">' + r("{{보") + r("호자}}") + '</w:smartTag>', r(" 님")) +
    p(r("{{학"), '<w:ins w:id="11" w:author="교사" w:date="2026-03-02T09:00:00Z">' + r("년}}") + '</w:ins>', r("학년")) +
    p(r("{{반"), '<w:del w:id="12" w:author="교사" w:date="2026-03-02T09:00:00Z"><w:r><w:delText>xx</w:delText></w:r></w:del>', r("}}반")) +
    p('<w:ins w:id="13" w:author="교사" w:date="2026-03-02T09:00:00Z">' + r("주소: {{주소}}") + '</w:ins>') +
    p('<w:customXml w:element="학생">' + r("{{이름}}") + '</w:customXml>', r(" / {{금액:쉼표}}원 / {{생일:날짜:yyyy.MM.dd (ddd)}}"))
)
docx("word-links.docx", body2, rels=[("rIdLink", REL + "hyperlink", "https://www.example.go.kr/a?b=1&amp;c=2")])

# 3. mail-merge fields, simple and complex, with switches
def cfield(instr_parts, result_runs):
    s = '<w:r><w:fldChar w:fldCharType="begin"/></w:r>'
    s += "".join(f'<w:r><w:instrText xml:space="preserve">{i}</w:instrText></w:r>' for i in instr_parts)
    s += '<w:r><w:fldChar w:fldCharType="separate"/></w:r>' + "".join(result_runs) + '<w:r><w:fldChar w:fldCharType="end"/></w:r>'
    return s
body3 = (
    p(r("수신: "), '<w:fldSimple w:instr=" MERGEFIELD 이름 \\* MERGEFORMAT ">' + r("«이름»", B) + '</w:fldSimple>', r(" 학부모님")) +
    p(cfield([" MERGEFIELD ", '"보호자" \\b "보호자: " \\f " 님" '], [r("«보", B), r("호자»", B)])) +
    p(r("금액: "), cfield([' MERGEFIELD 금액 \\# "#,##0" '], [r("«금액»")]), r(" 원")) +
    p(r("생일: "), cfield([' MERGEFIELD 생일 \\@ "yyyy년 M월 d일" '], [r("«생일»")])) +
    p(cfield([" MERGEFIELD 학년 "], [r("«학년»")]), r("학년 "), '<w:fldSimple w:instr=" MERGEFIELD 반 "/>', r("반 "),
      cfield([" PAGE "], [r("1")])) +
    p(r("주소: "), cfield([" MERGEFIELD 주소 "], []), r(" / 연락처: "), '<w:fldSimple w:instr=" MERGEFIELD &quot;연락처&quot; "><w:r><w:t>«연락처»</w:t></w:r></w:fldSimple>')
)
MM = ('<w:mailMerge><w:mainDocumentType w:val="formLetters"/><w:linkToQuery/><w:dataType w:val="native"/>'
      '<w:connectString w:val="Provider=Microsoft.ACE.OLEDB.12.0;Data Source=C:\\명단.xlsx"/><w:query w:val="SELECT * FROM `Sheet1$`"/>'
      '<w:dataSource r:id="rIdDS"/><w:viewMergedData/></w:mailMerge>')
docx("word-merge.docx", body3, settings_mm=MM,
     settings_rels=[("rIdDS", REL + "mailMergeSource", "file:///C:\\명단.xlsx")])

# 4. content controls
def sdt(tag, alias, content, ph=False, bind=False, extra=""):
    pr = ""
    if alias: pr += f'<w:alias w:val="{alias}"/>'
    if tag: pr += f'<w:tag w:val="{tag}"/>'
    pr += '<w:id w:val="-1234567"/>'
    if ph: pr += '<w:showingPlcHdr/>'
    if bind: pr += '<w:dataBinding w:prefixMappings="xmlns:ns0=\'urn:x\'" w:xpath="/ns0:root[1]/ns0:v[1]" w:storeItemID="{11111111-2222-3333-4444-555555555555}"/>'
    pr += extra
    return f'<w:sdt><w:sdtPr>{pr}</w:sdtPr><w:sdtContent>{content}</w:sdtContent></w:sdt>'
body4 = (
    p(r("이름: "), sdt("이름", "학생 이름", r("여기를 눌러 입력하세요.", '<w:rStyle w:val="a3"/>'), ph=True), r(" 학생")) +
    p(r("연락처: "), sdt("", "연락처", r("010-0000-0000"))) +
    sdt("주소", "", p(r("주소를 입력하세요.", '<w:rStyle w:val="a3"/>')), ph=True) +
    p(r("보호자: "), sdt("보호자", "", r("보호자 이름"), bind=True)) +
    p(r("동의: "), sdt("동의", "", r("☐"), extra='<w14:checkbox><w14:checked w14:val="0"/></w14:checkbox>'), r(" (확인란은 채우지 않음)")) +
    sdt("", "", p(r("표지")), extra='<w:docPartObj><w:docPartGallery w:val="Cover Pages"/><w:docPartUnique/></w:docPartObj>') +
    p(r("{{학년}}학년 {{반}}반, 금액 {{금액:쉼표}}원, 생일 {{생일:날짜}}"))
)
docx("word-controls.docx", body4)

# 5. text boxes, headers, footers, footnotes, nested tables
TXBX = ('<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="251659264" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">'
        '<wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>3200400</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV>'
        '<wp:extent cx="1828800" cy="457200"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapSquare wrapText="bothSides"/><wp:docPr id="1" name="글상자 1"/><wp:cNvGraphicFramePr/>'
        '<a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr txBox="1"/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr>'
        '<wps:txbx><w:txbxContent>{inner}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice>'
        '<mc:Fallback><w:pict><v:shape id="Text Box 1" o:spid="_x0000_s1026" type="#_x0000_t202" style="position:absolute;margin-left:252pt;width:144pt;height:36pt;z-index:251659264"><v:textbox><w:txbxContent>{inner}</w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback></mc:AlternateContent></w:r>')
inner = p(r("명찰: {{이"), r("름}}", B))
nested = tbl([[p(r("연락처")), p(r("{{연락"), r("처}}"))]], w=1400)
body5 = (
    p(r("글상자 옆 문단 "), TXBX.format(inner=inner)) +
    p(r("보호자 {{보호자}} 님"), '<w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteReference w:id="1"/></w:r>') +
    tbl([[p(r("학생")), p(r("{{이름}} ({{학년}}학년)"))], [p(r("연락처 표")), nested + p()]]) +
    p(r("주소: {{주소}}"))
)
HDR = DECL + f'<w:hdr {NS}>' + p(r("{{이"), r("름}} 학부모님께", B)) + '</w:hdr>'
FTR = DECL + f'<w:ftr {NS}>' + p(r("{{학년}}학년 {{반"), r("}}반 / 금액 {{금액:쉼표}}원")) + '</w:ftr>'
FN = (DECL + f'<w:footnotes {NS}>'
      '<w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>'
      '<w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>'
      '<w:footnote w:id="1"><w:p><w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteRef/></w:r>' + r(" 비상 연락처: {{연") + r("락처}}") + '</w:p></w:footnote></w:footnotes>')
SECT5 = SECT.replace("<w:sectPr>", '<w:sectPr><w:headerReference w:type="default" r:id="rIdH1"/><w:footerReference w:type="default" r:id="rIdF1"/>')
docx("word-boxes.docx", body5, sect=SECT5,
     rels=[("rIdH1", REL + "header", "header1.xml"), ("rIdF1", REL + "footer", "footer1.xml"), ("rIdFn", REL + "footnotes", "footnotes.xml")],
     extra_parts={"word/header1.xml": (CT + "header+xml", HDR), "word/footer1.xml": (CT + "footer+xml", FTR), "word/footnotes.xml": (CT + "footnotes+xml", FN)})

# 6. pictures (alternative text and a picture content control), numbered list, bookmarks, thumbnail
def picture(rid, descr, cx, cy, did):
    return (f'<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:effectExtent l="0" t="0" r="0" b="0"/>'
            f'<wp:docPr id="{did}" name="그림 {did}" descr="{descr}"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr>'
            f'<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="image{did}.png"/><pic:cNvPicPr/></pic:nvPicPr>'
            f'<pic:blipFill><a:blip r:embed="{rid}"><a:extLst><a:ext uri="{{28A0092B-C50C-407E-A947-70E740481C1C}}"><a14:useLocalDpi xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" val="0"/></a:ext></a:extLst></a:blip><a:stretch><a:fillRect/></a:stretch></pic:blipFill>'
            f'<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>')
NUM = '<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>'
body6 = (
    p('<w:bookmarkStart w:id="5" w:name="명찰"/>', r("명찰 "), r("{{이름}}", B), '<w:bookmarkEnd w:id="5"/>') +
    p(picture("rIdImg1", "{{사진}}", 1080000, 1440000, 2)) +
    p(r("도장: "), '<w:sdt><w:sdtPr><w:tag w:val="도장"/><w:id w:val="99"/><w:picture/></w:sdtPr><w:sdtContent>' + picture("rIdImg2", "", 720000, 720000, 3) + '</w:sdtContent></w:sdt>') +
    p(r("{{학년}}학년 {{반}}반", ""), ppr=NUM) +
    p(r("보호자 {{보호"), r("자}}"), ppr=NUM) +
    p(r("연락처 {{연락처}}"), ppr=NUM) +
    p(r("처음으로: "), '<w:hyperlink w:anchor="명찰" w:history="1">' + r("{{이름}} 명찰") + '</w:hyperlink>')
)
docx("word-picture.docx", body6, numbering=True, thumb=True,
     rels=[("rIdImg1", REL + "image", "media/image1.png"), ("rIdImg2", REL + "image", "media/image2.png")],
     extra_parts={"word/media/image1.png": (None, png(30, 40, (200, 200, 200))), "word/media/image2.png": (None, png(20, 20, (220, 0, 0)))})

# 7. two sections, each with its own header
SECT7A = ('<w:sectPr><w:headerReference w:type="default" r:id="rIdH1"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="851" w:footer="992" w:gutter="0"/></w:sectPr>')
SECT7B = ('<w:sectPr><w:headerReference w:type="default" r:id="rIdH2"/><w:type w:val="nextPage"/><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="851" w:footer="992" w:gutter="0"/></w:sectPr>')
body7 = (p(r("1부: {{이름}}님 안내")) + p(r("생일 {{생일:날짜}}"), ppr=SECT7A) +
         p(r("2부(가로): {{이름}} {{학년}}학년")) + p(r("금액 {{금"), r("액:쉼표}}원")))
H1 = DECL + f'<w:hdr {NS}>' + p(r("1부 머리말 {{이름}}")) + '</w:hdr>'
H2 = DECL + f'<w:hdr {NS}>' + p(r("2부 머리말 {{학"), r("년}}학년")) + '</w:hdr>'
docx("word-sections.docx", body7, sect=SECT7B,
     rels=[("rIdH1", REL + "header", "header1.xml"), ("rIdH2", REL + "header", "header2.xml")],
     extra_parts={"word/header1.xml": (CT + "header+xml", H1), "word/header2.xml": (CT + "header+xml", H2)})

# ---------------------------------------------------------------- Hangul
base = zipfile.ZipFile(BASE)
names = base.namelist()
sec0 = base.read("Contents/section0.xml").decode()
m = re.search(r'(<hp:p [^>]*>)(.*?)(</hp:p>)', sec0, re.S)
first_p_open, first_inner = m.group(1), m.group(2)
# keep the first run's section properties and column control; drop the title text
first_run = re.search(r'<hp:run [^>]*>.*?</hp:ctrl>', first_inner, re.S).group(0) + '</hp:run>'
head = sec0[:m.start()]
tail = "</hs:sec>"
pid = [100]
def hp(*runs, extra=""):
    pid[0] += 1
    return f'<hp:p id="{pid[0]}" paraPrIDRef="1" styleIDRef="1" pageBreak="0" columnBreak="0" merged="0">{"".join(runs)}{extra}</hp:p>'
def hr(t, cp=1):
    return f'<hp:run charPrIDRef="{cp}"><hp:t>{t}</hp:t></hp:run>'
LSEG = '<hp:linesegarray><hp:lineseg textpos="0" vertpos="0" vertsize="1000" textheight="1000" baseline="850" spacing="600" horzpos="0" horzsize="42520" flags="393216"/></hp:linesegarray>'
def htbl(tid, rows, width=42520):
    nc = max(len(x) for x in rows)
    cw = width // nc
    cw_last = width - cw * (nc - 1)
    trs = ""
    for ri, row in enumerate(rows):
        tcs = ""
        for ci, cell in enumerate(row):
            w = cw_last if ci == nc - 1 else cw
            tcs += (f'<hp:tc name="" header="0" hasMargin="0" protect="0" editable="0" dirty="0" borderFillIDRef="3"><hp:subList id="" textDirection="HORIZONTAL" lineWrap="BREAK" vertAlign="CENTER" linkListIDRef="0" linkListNextIDRef="0" textWidth="0" textHeight="0" hasTextRef="0" hasNumRef="0">{cell}</hp:subList>'
                    f'<hp:cellAddr colAddr="{ci}" rowAddr="{ri}"/><hp:cellSpan colSpan="1" rowSpan="1"/><hp:cellSz width="{w}" height="282"/><hp:cellMargin left="510" right="510" top="141" bottom="141"/></hp:tc>')
        trs += f'<hp:tr>{tcs}</hp:tr>'
    return (f'<hp:tbl id="{tid}" zOrder="0" numberingType="TABLE" textWrap="TOP_AND_BOTTOM" textFlow="BOTH_SIDES" lock="0" dropcapstyle="None" pageBreak="CELL" repeatHeader="1" rowCnt="{len(rows)}" colCnt="{nc}" cellSpacing="0" borderFillIDRef="3" noAdjust="0">'
            f'<hp:sz width="{width}" widthRelTo="ABSOLUTE" height="{282*len(rows)}" heightRelTo="ABSOLUTE" protect="0"/><hp:pos treatAsChar="0" affectLSpacing="0" flowWithText="1" allowOverlap="0" holdAnchorAndSO="0" vertRelTo="PARA" horzRelTo="COLUMN" vertAlign="TOP" horzAlign="LEFT" vertOffset="0" horzOffset="0"/>'
            f'<hp:outMargin left="0" right="0" top="0" bottom="0"/><hp:inMargin left="510" right="510" top="141" bottom="141"/>{trs}</hp:tbl>')

def hwpx(name, paras, extra_parts=None, manifest_extra="", sections=None):
    first = first_p_open + first_run + hr("{{이름}} 학생 안내") + "</hp:p>"
    secs = sections or [first + "".join(paras)]
    with zipfile.ZipFile(os.path.join(OUT, name), "w") as z:
        for n in names:
            info = copy.copy(base.getinfo(n))
            data = base.read(n)
            if n == "Contents/section0.xml":
                data = (head + secs[0] + tail).encode()
            elif n == "Contents/content.hpf":
                s = data.decode()
                items = manifest_extra
                spine = ""
                for k in range(1, len(secs)):
                    items += f'<opf:item id="section{k}" href="Contents/section{k}.xml" media-type="application/xml"/>'
                    spine += f'<opf:itemref idref="section{k}" linear="yes"/>'
                s = s.replace("</opf:manifest>", items + "</opf:manifest>").replace("</opf:spine>", spine + "</opf:spine>")
                data = s.encode()
            elif n == "Contents/header.xml" and len(secs) > 1:
                data = re.sub(rb'secCnt="\d+"', f'secCnt="{len(secs)}"'.encode(), data, count=1)
            elif n == "Preview/PrvText.txt":
                data = "{{이름}} 학생 안내\r\n(양식 미리보기: 김철수 010-9999-9999)".encode()
            z.writestr(info, data, compress_type=info.compress_type)
            if n == "Contents/section0.xml":
                for k in range(1, len(secs)):
                    put(z, f"Contents/section{k}.xml", (head + secs[k] + tail).encode())
        put(z, "Preview/PrvImage.png", png(8, 8, (255, 255, 255)))
        for k, v in (extra_parts or {}).items():
            put(z, k, v)

# H1. runs with different character shapes, line breaks, tables
h1 = [
    hp(hr("{{학", 1), hr("년}}학년 {{반}}반 {{번", 2), hr("호}}번", 3), extra=LSEG),
    hp(hr("보호자 {{보호", 1), hr("자}} 님<hp:lineBreak/>연락처 {{연락", 2), hr("처}}", 4), extra=LSEG),
    hp(hr("금액 {", 1), hr("{금액:쉼표}}원, 생일 {{생일:날짜}}", 3)),
    hp('<hp:run charPrIDRef="1">' + htbl(9001, [[hp(hr("이름")), hp(hr("{{이"), hr("름}}", 3))], [hp(hr("주소")), hp(hr("{{주소}}"))]]) + '<hp:t/></hp:run>'),
    hp(hr("<hp:markpenBegin color=\"#FFFF00\"/>{{학년}}<hp:markpenEnd/>학년 끝"))
]
hwpx("hangul-split.hwpx", h1)

# H2. click-here fields (누름틀): named, unnamed with guide text only, empty, mail-merge
def click(fid, name, direction, content_runs, typ="CLICK_HERE"):
    cmd = f'Clickhere:set:{40 + len(direction)}:Direction:wstring:{len(direction)}:{direction} HelpState:wstring:0: '
    begin = (f'<hp:run charPrIDRef="1"><hp:ctrl><hp:fieldBegin id="{fid}" type="{typ}" name="{name}" editable="1" dirty="0" zorder="-1" fieldid="627272811">'
             f'<hp:parameters cnt="2" name=""><hp:integerParam name="Prop">9</hp:integerParam><hp:stringParam name="Command" xml:space="preserve">{cmd}</hp:stringParam></hp:parameters></hp:fieldBegin></hp:ctrl></hp:run>')
    end = f'<hp:run charPrIDRef="1"><hp:ctrl><hp:fieldEnd beginIDRef="{fid}" fieldid="627272811"/></hp:ctrl><hp:t/></hp:run>'
    return begin + "".join(content_runs) + end
h2 = [
    hp(hr("이름: "), click(2134831701, "이름", "이름을 입력", [hr("홍길동", 3)]), hr(" 학생"), extra=LSEG),
    hp(hr("보호자: "), click(2134831702, "", "보호자", [])),
    hp(hr("연락처: "), click(2134831703, "연락처", "", ['<hp:run charPrIDRef="2"><hp:t/></hp:run>'])),
    hp(click(2134831704, "학년", "", [hr("{{학년}}")], typ="MAILMERGE"), hr("학년 "), click(2134831705, "반", "반", [hr("1", 2), hr("0", 3)]), hr("반")),
    hp(hr("금액 {{금액:쉼표}}원, 주소 {{주소}}, 생일 {{생일:날짜}}")),
]
hwpx("hangul-click.hwpx", h2)

# H3. header and footer controls, shape text, nested table
hdr_ctrl = ('<hp:run charPrIDRef="1"><hp:ctrl><hp:header id="1" applyPageType="BOTH"><hp:subList id="" textDirection="HORIZONTAL" lineWrap="BREAK" vertAlign="TOP" linkListIDRef="0" linkListNextIDRef="0" textWidth="42520" textHeight="4252" hasTextRef="0" hasNumRef="0">'
            + hp(hr("{{이"), hr("름}} 학부모님께", 3)) + '</hp:subList></hp:header></hp:ctrl><hp:ctrl><hp:footer id="2" applyPageType="BOTH"><hp:subList id="" textDirection="HORIZONTAL" lineWrap="BREAK" vertAlign="BOTTOM" linkListIDRef="0" linkListNextIDRef="0" textWidth="42520" textHeight="4252" hasTextRef="0" hasNumRef="0">'
            + hp(hr("{{학년}}학년 {{반}}반")) + '</hp:subList></hp:footer></hp:ctrl><hp:t/></hp:run>')
rect = ('<hp:run charPrIDRef="1"><hp:rect id="1143196392" zOrder="1" numberingType="PICTURE" textWrap="IN_FRONT_OF_TEXT" textFlow="BOTH_SIDES" lock="0" dropcapstyle="None" href="" groupLevel="0" instid="69454569" ratio="0">'
        '<hp:offset x="0" y="0"/><hp:orgSz width="20925" height="5000"/><hp:curSz width="0" height="0"/><hp:flip horizontal="0" vertical="0"/><hp:rotationInfo angle="0" centerX="10462" centerY="2500" rotateimage="1"/>'
        '<hp:renderingInfo><hc:transMatrix e1="1" e2="0" e3="0" e4="0" e5="1" e6="0"/><hc:scaMatrix e1="1" e2="0" e3="0" e4="0" e5="1" e6="0"/><hc:rotMatrix e1="1" e2="0" e3="0" e4="0" e5="1" e6="0"/></hp:renderingInfo>'
        '<hp:lineShape color="#000000" width="33" style="SOLID" endCap="FLAT" headStyle="NORMAL" tailStyle="NORMAL" headfill="1" tailfill="1" headSz="MEDIUM_MEDIUM" tailSz="MEDIUM_MEDIUM" outlineStyle="NORMAL" alpha="0"/>'
        '<hc:fillBrush><hc:winBrush faceColor="#FFFFFF" hatchColor="#000000" alpha="0"/></hc:fillBrush><hp:shadow type="NONE" color="#B2B2B2" offsetX="0" offsetY="0" alpha="0"/>'
        '<hp:drawText lastWidth="20925" name="" editable="0"><hp:subList id="" textDirection="HORIZONTAL" lineWrap="BREAK" vertAlign="CENTER" linkListIDRef="0" linkListNextIDRef="0" textWidth="0" textHeight="0" hasTextRef="0" hasNumRef="0">'
        + hp(hr("명찰 {{이름"), hr("}}", 3)) + '</hp:subList><hp:textMargin left="283" right="283" top="283" bottom="283"/></hp:drawText>'
        '<hc:pt0 x="0" y="0"/><hc:pt1 x="20925" y="0"/><hc:pt2 x="20925" y="5000"/><hc:pt3 x="0" y="5000"/><hp:sz width="20925" widthRelTo="ABSOLUTE" height="5000" heightRelTo="ABSOLUTE" protect="0"/>'
        '<hp:pos treatAsChar="1" affectLSpacing="0" flowWithText="1" allowOverlap="0" holdAnchorAndSO="0" vertRelTo="PARA" horzRelTo="PARA" vertAlign="TOP" horzAlign="LEFT" vertOffset="0" horzOffset="0"/>'
        '<hp:outMargin left="0" right="0" top="0" bottom="0"/><hp:shapeComment>사각형입니다.</hp:shapeComment></hp:rect><hp:t/></hp:run>')
inner_t = htbl(9003, [[hp(hr("연락처")), hp(hr("{{연락"), hr("처}}", 2))]], width=20000)
h3 = [
    hp(hdr_ctrl),
    hp(rect, hr(" 옆 글자 {{보호자}}")),
    hp('<hp:run charPrIDRef="1">' + htbl(9002, [[hp(hr("학생 {{이름}}")), hp('<hp:run charPrIDRef="1">' + inner_t + '<hp:t/></hp:run>')]]) + '<hp:t/></hp:run>'),
    hp(hr("금액 {{금액:쉼표}}원, 주소 {{주소}}, 생일 {{생일:날짜}}")),
]
hwpx("hangul-boxes.hwpx", h3)

# H4. a picture whose description is {{사진}}
pic = ('<hp:run charPrIDRef="1"><hp:pic id="1137988260" zOrder="2" numberingType="PICTURE" textWrap="SQUARE" textFlow="BOTH_SIDES" lock="0" dropcapstyle="None" href="" groupLevel="0" instid="64246437" reverse="0">'
       '<hp:offset x="0" y="0"/><hp:orgSz width="7200" height="9600"/><hp:curSz width="7200" height="9600"/><hp:flip horizontal="0" vertical="0"/><hp:rotationInfo angle="0" centerX="3600" centerY="4800" rotateimage="1"/>'
       '<hp:renderingInfo><hc:transMatrix e1="1" e2="0" e3="0" e4="0" e5="1" e6="0"/><hc:scaMatrix e1="1" e2="0" e3="0" e4="0" e5="1" e6="0"/><hc:rotMatrix e1="1" e2="0" e3="0" e4="0" e5="1" e6="0"/></hp:renderingInfo>'
       '<hp:imgRect><hc:pt0 x="0" y="0"/><hc:pt1 x="7200" y="0"/><hc:pt2 x="7200" y="9600"/><hc:pt3 x="0" y="9600"/></hp:imgRect><hp:imgClip left="0" right="2250" top="0" bottom="3000"/>'
       '<hp:inMargin left="0" right="0" top="0" bottom="0"/><hp:imgDim dimwidth="2250" dimheight="3000"/><hc:img binaryItemIDRef="image1" bright="0" contrast="0" effect="REAL_PIC" alpha="0"/>'
       '<hp:sz width="7200" widthRelTo="ABSOLUTE" height="9600" heightRelTo="ABSOLUTE" protect="0"/><hp:pos treatAsChar="1" affectLSpacing="0" flowWithText="1" allowOverlap="0" holdAnchorAndSO="0" vertRelTo="PARA" horzRelTo="PARA" vertAlign="TOP" horzAlign="LEFT" vertOffset="0" horzOffset="0"/>'
       '<hp:outMargin left="0" right="0" top="0" bottom="0"/><hp:shapeComment>{{사진}}\n원본 그림의 이름: 견본.png</hp:shapeComment></hp:pic><hp:t/></hp:run>')
h4 = [hp(pic, hr(" 사진 옆: {{이름}} ({{학년}}학년 {{반}}반)")), hp(hr("보호자 {{보호자}}, 연락처 {{연락처}}, 금액 {{금액:쉼표}}원, 주소 {{주소}}, 생일 {{생일:날짜}}"))]
hwpx("hangul-picture.hwpx", h4, extra_parts={"BinData/image1.png": png(30, 40, (200, 200, 200))},
     manifest_extra='<opf:item id="image1" href="BinData/image1.png" media-type="image/png" isEmbeded="1"/>')

# H5. two sections
s0 = first_p_open + first_run + hr("1구역 {{이름}}") + "</hp:p>" + hp(hr("{{학년}}학년 {{반}}반 {{보호자}}"))
s1 = first_p_open + first_run + hr("2구역 {{이") + hr("름}} {{연락처}}") + "</hp:p>" + hp(hr("{{금액:쉼표}}원 {{주소}} {{생일:날짜}}"))
hwpx("hangul-sections.hwpx", [], sections=[s0, s1])

if LO:
    tmp = tempfile.mkdtemp()
    for f in sorted(os.listdir(OUT)):
        if f.endswith(".docx") and f.startswith("word-"):
            subprocess.run(["soffice", "--headless", "--convert-to", "docx:MS Word 2007 XML", "--outdir", tmp, os.path.join(OUT, f)],
                           capture_output=True, timeout=180)
            src = os.path.join(tmp, f)
            if os.path.exists(src):
                shutil.move(src, os.path.join(OUT, "lo-" + f[len("word-"):]))
    shutil.rmtree(tmp, ignore_errors=True)
print("\n".join(sorted(os.listdir(OUT))))
