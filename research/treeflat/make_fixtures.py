#!/usr/bin/env python3
"""Writes the treeflat fixtures (synthetic answers in the shapes public data
APIs send; no real request was made and no real key is used) and the
committed random corpus of the oracle.

    python3 -I research/treeflat/make_fixtures.py crates/treeflat/tests/data

answers/  both treeflat and the Python oracle read these the same way
edge/     treeflat reads these differently from Python on purpose (it keeps
          what Python's json/expat refuse, or stops at its depth limit)
pages/    pages of one request, merged into one table
oracle/   random answers from oracle.py gen (seed 20261211) and, in no known
          shape, gen_free (seed 20261222), and python.txt: the oracle's
          reading of answers/ and oracle/
A file NAME.opts next to a fixture holds options: path=P, arrays=explode,
arrays=join:SEP.
"""

import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import oracle  # noqa: E402

OK = {"resultCode": "00", "resultMsg": "NORMAL_SERVICE"}


def data_go_kr(items, total, rows=10, page=1, header=OK, extra=None):
    body = {}
    if extra:
        body.update(extra)
    body.update({"items": items, "pageNo": page, "numOfRows": rows, "totalCount": total})
    return {"response": {"header": header, "body": body}}


def xml_items(items, root_items="item"):
    out = []
    for it in items:
        out.append("<%s>" % root_items + "".join("<%s>%s</%s>" % (k, v, k) for k, v in it.items()) + "</%s>" % root_items)
    return "".join(out)


def xml_answer(items_xml, total, rows=10, page=1, code="00", msg="NORMAL SERVICE.", decl='<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'):
    return ("%s<response><header><resultCode>%s</resultCode><resultMsg>%s</resultMsg></header><body>%s"
            "<numOfRows>%d</numOfRows><pageNo>%d</pageNo><totalCount>%d</totalCount></body></response>"
            % (decl, code, msg, items_xml, rows, page, total))


WEATHER = [
    ("TMP", "-3"), ("UUU", "0.7"), ("VVV", "-1.2"), ("VEC", "300"), ("WSD", "1.8"), ("SKY", "1"),
    ("PTY", "0"), ("POP", "20"), ("WAV", "0"), ("PCP", "강수없음"), ("REH", "85"), ("SNO", "적설없음"),
]


def weather_items():
    return [{"baseDate": "20250115", "baseTime": "0500", "category": c, "fcstDate": "20250115", "fcstTime": "0600",
             "fcstValue": v, "nx": 60, "ny": 127} for c, v in WEATHER]


DUST = [
    {"so2Grade": "1", "coFlag": None, "khaiValue": "75", "so2Value": "0.003", "coValue": "0.4", "pm25Flag": None,
     "pm10Flag": None, "o3Grade": "1", "pm10Value": "45", "khaiGrade": "2", "pm25Value": "21", "sidoName": "서울",
     "no2Flag": None, "no2Grade": "1", "o3Flag": None, "pm25Grade": "2", "so2Flag": None, "dataTime": "2025-01-15 14:00",
     "coGrade": "1", "no2Value": "0.025", "stationName": "종로구", "pm10Grade": "2", "o3Value": "0.021"},
    {"so2Grade": None, "coFlag": "통신장애", "khaiValue": "-", "so2Value": "-", "coValue": "-", "pm25Flag": "통신장애",
     "pm10Flag": "통신장애", "o3Grade": None, "pm10Value": "-", "khaiGrade": None, "pm25Value": "-", "sidoName": "서울",
     "no2Flag": "통신장애", "no2Grade": None, "o3Flag": "통신장애", "pm25Grade": None, "so2Flag": "통신장애",
     "dataTime": "2025-01-15 14:00", "coGrade": None, "no2Value": "-", "stationName": "중구", "pm10Grade": None,
     "o3Value": "-"},
    {"so2Grade": "1", "coFlag": None, "khaiValue": "68", "so2Value": "0.002", "coValue": "0.5", "pm25Flag": None,
     "pm10Flag": None, "o3Grade": "1", "pm10Value": "38", "khaiGrade": "2", "pm25Value": "19", "sidoName": "서울",
     "no2Flag": None, "no2Grade": "1", "o3Flag": None, "pm25Grade": "1", "so2Flag": None, "dataTime": "2025-01-15 14:00",
     "coGrade": "1", "no2Value": "0.031", "stationName": "용산구", "pm10Grade": "2", "o3Value": "0.018"},
]

BUS = [
    {"arrprevstationcnt": "3", "arrtime": "235", "nodeid": "DJB8001793", "nodenm": "북대전IC", "routeid": "DJB30300002",
     "routeno": "5", "routetp": "간선버스", "vehicletp": "저상버스"},
    {"arrprevstationcnt": "7", "arrtime": "611", "nodeid": "DJB8001793", "nodenm": "북대전IC", "routeid": "DJB30300128",
     "routeno": "급행2", "routetp": "급행버스", "vehicletp": "일반차량"},
    {"arrprevstationcnt": "12", "arrtime": "1048", "nodeid": "DJB8001793", "nodenm": "북대전IC", "routeid": "DJB30300019",
     "routeno": "102", "routetp": "지선버스", "vehicletp": "일반차량"},
]

APT = [
    {"aptDong": "", "aptNm": "래미안광화문", "aptSeq": "11110-2245", "bonbun": "0123", "bubun": "0000", "buildYear": "2008",
     "dealAmount": "    82,500", "dealDay": "8", "dealMonth": "1", "dealYear": "2025", "excluUseAr": "84.97", "floor": "12",
     "jibun": "123", "rgstDate": "25.01.20", "sggCd": "11110", "umdCd": "10100", "umdNm": "사직동"},
    {"aptDong": "102", "aptNm": "경희궁자이", "aptSeq": "11110-2381", "bonbun": "0045", "bubun": "0002", "buildYear": "2017",
     "dealAmount": "   185,000", "dealDay": "21", "dealMonth": "1", "dealYear": "2025", "excluUseAr": "59.92", "floor": "3",
     "jibun": "45-2", "rgstDate": "", "sggCd": "11110", "umdCd": "11500", "umdNm": "홍파동"},
]

APT_OLD = [
    {"거래금액": "    82,500", "건축년도": "2008", "년": "2025", "법정동": " 사직동", "아파트": "래미안광화문", "월": "1",
     "일": "8", "전용면적": "84.97", "지번": "123", "지역코드": "11110", "층": "12", "법정동본번코드": "0123",
     "법정동부번코드": "0000", "법정동읍면동코드": "10100"},
    {"거래금액": "   185,000", "건축년도": "2017", "년": "2025", "법정동": " 홍파동", "아파트": "경희궁자이", "월": "1",
     "일": "21", "전용면적": "59.92", "지번": "45-2", "지역코드": "11110", "층": "3", "법정동본번코드": "0045",
     "법정동부번코드": "0002", "법정동읍면동코드": "11500"},
]


def write(d, name, data, opts=None):
    os.makedirs(d, exist_ok=True)
    if isinstance(data, str):
        data = data.encode("utf-8")
    with open(os.path.join(d, name), "wb") as f:
        f.write(data)
    if opts:
        with open(os.path.join(d, name + ".opts"), "w", encoding="utf-8") as f:
            f.write(opts + "\n")


def j(v, indent=None):
    return json.dumps(v, ensure_ascii=False, indent=indent)


def main(out):
    a = os.path.join(out, "answers")
    e = os.path.join(out, "edge")
    p = os.path.join(out, "pages")

    # 기상청 단기예보 (getVilageFcst): 12 of 1,062 rows on the first page.
    write(a, "weather-vilagefcst.json", j(data_go_kr({"item": weather_items()}, 1062, rows=12,
                                                    extra={"dataType": "JSON"}), indent=2))
    xml_w = "".join("<item>" + "".join("<%s>%s</%s>" % (k, v, k) for k, v in it.items()) + "</item>" for it in weather_items())
    write(a, "weather-vilagefcst.xml", xml_answer("<dataType>XML</dataType><items>%s</items>" % xml_w, 1062, rows=12))
    # 에어코리아 실시간 측정정보: items is an array; "-" for no measurement, null flags.
    write(a, "airkorea-dust.json", j(data_go_kr(DUST, 23, rows=3, header={"resultMsg": "NORMAL_CODE", "resultCode": "00"})))
    # TAGO 버스도착정보 (XML).
    write(a, "bus-arrival.xml", xml_answer("<items>%s</items>" % xml_items(BUS), 3))
    # 아파트 매매 실거래가: amounts with leading spaces and thousands separators, codes with leading zeros.
    write(a, "apt-trade.xml", xml_answer("<items>%s</items>" % xml_items(APT), 2, rows=100, code="000", msg="OK"))
    write(a, "apt-trade-old.xml", xml_answer("<items>%s</items>" % xml_items(APT_OLD), 2, rows=100))
    # One result: an object, not an array (the classic pitfall), in JSON and XML.
    one = {"stationName": "종로구", "pm10Value": "45", "dataTime": "2025-01-15 14:00"}
    write(a, "one-item.json", j(data_go_kr({"item": one}, 1)))
    write(a, "one-item.xml", xml_answer("<items>%s</items>" % xml_items([one]), 1))
    # No result: items is "" (JSON) or empty (XML).
    write(a, "empty-items.json", j(data_go_kr("", 0)))
    write(a, "empty-items.xml", xml_answer("<items/>", 0))
    write(a, "nodata-03.xml", '<?xml version="1.0" encoding="UTF-8"?>\n<response><header><resultCode>03</resultCode>'
          '<resultMsg>NODATA_ERROR</resultMsg></header></response>\n')
    # Errors: the gateway's XML answer (even when JSON was asked for), the JSON header form, limits.
    write(a, "service-key-error.xml", "<OpenAPI_ServiceResponse>\n\t<cmmMsgHeader>\n\t\t<errMsg>SERVICE ERROR</errMsg>\n"
          "\t\t<returnAuthMsg>SERVICE_KEY_IS_NOT_REGISTERED_ERROR</returnAuthMsg>\n\t\t<returnReasonCode>30</returnReasonCode>\n"
          "\t</cmmMsgHeader>\n</OpenAPI_ServiceResponse>")
    write(a, "service-key-error.json", j({"response": {"header": {"resultCode": "30", "resultMsg": "SERVICE_KEY_IS_NOT_REGISTERED_ERROR"}}}))
    write(a, "limit-exceeded.json", j({"response": {"header": {"resultCode": "22", "resultMsg": "LIMITED_NUMBER_OF_SERVICE_REQUESTS_EXCEEDS_ERROR"},
                                                    "body": {"items": "", "totalCount": 0}}}))
    # Result codes under other names: no header around them, odcloud, DART (its 013 is no data),
    # city buses (their 4 is no data), and 200 for a list that is fine.
    write(a, "flat-error.json", j({"resultCode": "30", "resultMsg": "SERVICE_KEY_IS_NOT_REGISTERED_ERROR"}))
    write(a, "odcloud-error.json", j({"code": -401, "msg": "유효하지 않은 인증키 입니다."}))
    write(a, "dart-nodata.json", j({"status": "013", "message": "조회된 데이타가 없습니다."}))
    # page 1 of 2: the counts go by other names
    write(a, "dart-list.json", j({"status": "000", "message": "정상", "page_no": 1, "page_count": 2, "total_count": 3, "total_page": 2,
                                  "list": [{"corp_code": "00000001", "corp_name": "가나식품", "report_nm": "사업보고서 (2025.12)", "rcept_dt": "20260331"},
                                           {"corp_code": "00000002", "corp_name": "다라건설", "report_nm": "분기보고서 (2026.03)", "rcept_dt": "20260515"}]}))
    write(a, "citybus-nodata.xml", '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><ServiceResult><comMsgHeader/><msgHeader>'
          "<headerCd>4</headerCd><headerMsg>결과가 없습니다.</headerMsg><itemCount>0</itemCount></msgHeader><msgBody/></ServiceResult>")
    write(a, "code-200.json", j({"resultCode": 200, "resultMessage": "성공적으로 데이터를 가지고 왔습니다.", "result": {
        "pagging": {"totCount": 2, "pageNum": 1, "pageSize": 10},
        "policyList": [{"plcyNo": "0001", "plcyNm": "가 정책"}, {"plcyNo": "0002", "plcyNm": "나 정책"}]}}))
    write(a, "plain-error.txt", "SERVICE_KEY_IS_NOT_REGISTERED_ERROR")
    write(a, "not-json.txt", "Internal Server Error\n")
    write(a, "html-page.html", '<!DOCTYPE html>\n<html lang="ko"><head><meta charset="utf-8"><title>오류</title></head>'
          "<body><p>요청하신 페이지를 찾을 수 없습니다.</p></body></html>\n")
    write(a, "empty.json", "  \n")
    write(a, "broken.json", '{"response": {"body": {"items": [{"a": 1},]}}}')
    write(a, "broken.xml", "<response><body><items><item><a>1</b></item></items></body></response>")
    # Encodings: EUC-KR declared with ASCII only (fine), EUC-KR bytes (not UTF-8), BOMs, UTF-16.
    write(a, "euc-kr-declared-ascii.xml", xml_answer("<items>%s</items>" % xml_items([{"stationName": "Jongno-gu", "pm10Value": "45"}]), 1,
                                                    decl='<?xml version="1.0" encoding="EUC-KR"?>'))
    write(a, "euc-kr.xml", xml_answer("<items>%s</items>" % xml_items([{"stationName": "종로구", "pm10Value": "45"}]), 1,
                                      decl='<?xml version="1.0" encoding="EUC-KR"?>').encode("cp949"))
    write(a, "utf8-bom.xml", b"\xef\xbb\xbf" + xml_answer("<items>%s</items>" % xml_items(BUS[:1]), 1).encode())
    write(a, "utf16le-bom.json", b"\xff\xfe" + j(data_go_kr({"item": [one]}, 1)).encode("utf-16-le"))
    write(a, "utf16be.xml", xml_answer("<items>%s</items>" % xml_items([one]), 1, decl='<?xml version="1.0" encoding="UTF-16"?>').encode("utf-16-be"))
    write(a, "bad-utf16.json", b"\xff\xfe" + '[{"a": "'.encode("utf-16-le") + b"\x00\xd8" + '"}]'.encode("utf-16-le"))
    # Other shapes: Seoul open data, odcloud, a root array, generic nested JSON.
    write(a, "seoul-subway.json", j({"CardSubwayStatsNew": {"list_total_count": 600, "RESULT": {"CODE": "INFO-000", "MESSAGE": "정상 처리되었습니다"},
                                                           "row": [{"USE_DT": "20250115", "LINE_NUM": "1호선", "SUB_STA_NM": "서울역", "RIDE_PASGR_NUM": 50123.0, "ALIGHT_PASGR_NUM": 48210.0, "WORK_DT": "20250118"},
                                                                   {"USE_DT": "20250115", "LINE_NUM": "1호선", "SUB_STA_NM": "시청", "RIDE_PASGR_NUM": 24001.0, "ALIGHT_PASGR_NUM": 25520.0, "WORK_DT": "20250118"}]}}))
    write(a, "seoul-nodata.json", j({"RESULT": {"CODE": "INFO-200", "MESSAGE": "해당하는 데이터가 없습니다."}}))
    # NEIS, 경기데이터드림, 열린국회정보: the header and the records are elements of an array (2 of 3 schools).
    write(a, "neis-schools.json", j({"schoolInfo": [
        {"head": [{"list_total_count": 3}, {"RESULT": {"CODE": "INFO-000", "MESSAGE": "정상 처리되었습니다."}}]},
        {"row": [{"ATPT_OFCDC_SC_CODE": "B10", "SD_SCHUL_CODE": "0000001", "SCHUL_NM": "가나초등학교", "ORG_RDNZC": "00001 "},
                 {"ATPT_OFCDC_SC_CODE": "B10", "SD_SCHUL_CODE": "0000002", "SCHUL_NM": "다라초등학교", "ORG_RDNZC": None}]}]}))
    write(a, "odcloud.json", j({"currentCount": 2, "data": [
        {"사업자등록번호": "1234567890", "상호": "가나상사", "우편번호": "03154", "전화번호": "02-123-4567", "종업원수": 12},
        {"사업자등록번호": "2208162517", "상호": "다라마트", "우편번호": "48058", "전화번호": "051-765-4321", "종업원수": 3}],
        "matchCount": 2, "page": 1, "perPage": 10, "totalCount": 2}))
    stores = {"meta": {"source": "합성 데이터", "count": 2}, "stores": [
        {"id": 1, "name": "김밥천국 종로점", "addr": {"road": "서울특별시 종로구 종로 1", "zip": "03154"}, "tags": ["분식", "포장"],
         "menus": [{"name": "김밥", "price": 3500}, {"name": "라면", "price": 4500}], "open": True, "rating": 4.5},
        {"id": 2, "name": "Cafe \"Q\"", "addr": {"road": "부산광역시 해운대구 해운대로 2", "zip": "48058"}, "tags": [],
         "menus": [{"name": "아메리카노", "price": 4000, "hot": True}], "open": False, "rating": None}]}
    write(a, "stores-nested.json", j(stores, indent=1))
    write(a, "stores-explode.json", j(stores), "arrays=explode")
    write(a, "stores-join.json", j(stores), "arrays=join:;")
    write(a, "stores-path.json", j(stores), "path=stores[0].menus")
    write(a, "path-missing.json", j(stores), "path=response.body.items.item")
    # Values beside the list: one library with its hours; the field names of data.go.kr's standard
    # data files, with and without records.
    write(a, "library-hours.json", j({"id": "0001", "name": "가 도서관", "tel": "02-0000-0000", "hours": [
        {"day": "월", "open": "0900"}, {"day": "화", "open": "0900"}]}))
    fields = [{"id": "도서관명"}, {"id": "시도명"}, {"id": "휴관일"}]
    write(a, "fields-records.json", j({"fields": fields, "records": [
        {"도서관명": "가 도서관", "시도명": "서울특별시", "휴관일": "월"}, {"도서관명": "나 도서관", "시도명": "부산광역시", "휴관일": "화"}]}))
    write(a, "fields-only.json", j({"fields": fields, "records": []}))
    # data.go.kr's shape with a list of another name in the body, and with one record there.
    write(a, "body-datalist.json", j({"response": {"header": OK, "body": {"dataList": [
        {"storeCd": "0012", "storeNm": "가나약국"}, {"storeCd": "0345", "storeNm": "다라약국"}], "totalCount": 2}}}))
    write(a, "body-one-record.xml", xml_answer("<storeCd>0012</storeCd><storeNm>가나약국</storeNm>", 1))
    # One record and no list of records: a list of plain values, and KOPIS's one performance.
    write(a, "one-record-tags.json", j({"id": "00123", "name": "가 공원", "tags": ["산책", "분수"]}))
    write(a, "one-performance.xml", '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<dbs>\n    <db>\n        <mt20id>PF000001</mt20id>\n'
          "        <prfnm>가나 이야기</prfnm>\n        <styurls>\n            <styurl>http://example.go.kr/1.jpg</styurl>\n"
          "            <styurl>http://example.go.kr/2.jpg</styurl>\n        </styurls>\n    </db>\n</dbs>\n")
    write(a, "root-array.json", j([{"시도명": "서울특별시", "인구": 9386034}, {"시도명": "부산광역시", "인구": 3293362, "비고": "광역시"}]))
    write(a, "numbers.json", '{"items":[{"big":12345678901234567890,"huge":1e999,"tenths":0.1000,"negzero":-0,'
          '"code":"00123","small":-3.5E-7,"int":42,"flag":true,"none":null,"amount":"1,234,567","pct":"12%"},'
          '{"big":1,"huge":2.5,"tenths":0.25,"negzero":0,"code":"00456","small":1,"int":7,"flag":false,"none":null,"amount":"89","pct":"3%"}]}')
    # Text a number would rewrite, beside text that is a quantity.
    write(a, "text-numbers.json", j([
        {"월": "2024.09", "국가": "+82", "경유노선": "140,144,145", "동": "101", "버전": "1.9", "증감": "+300", "금액": "    82,500", "o3Value": "0.030", "면적": "1.0E7"},
        {"월": "2024.10", "국가": "82", "경유노선": "9401", "동": "1E5", "버전": "1.10", "증감": "-150", "금액": "1,185,000", "o3Value": "0.025", "면적": "84.97"}]))
    write(a, "nan.json", '[{"v": NaN, "w": Infinity, "x": -Infinity, "y": 1}]')
    write(a, "dup-keys.json", '{"data": [{"a": 1, "b": {"x": 1, "y": 2}, "a": 2, "b": {"x": 3}}]}')
    write(a, "dotted-keys.json", '[{"a.b": "dotted", "a": {"b": "nested"}, "c": 1}]')
    write(a, "control-char.json", '[{"memo": "tab\there and \x01 there", "n": 1}]')
    write(a, "explode-capped.json", j({"data": [{"id": 1, "a": list(range(120)), "b": list(range(100))}]}), "arrays=explode")
    # 120 elements with a key each: joined, 14,400 parts of which 120 hold a value.
    write(a, "join-capped.json", j({"data": [{"id": 1, "a": [{"k%03d" % i: i} for i in range(120)],
                                              "b": [{"x": 1, "y": 2}, {"x": 3}]}]}), "arrays=join:;")
    write(a, "namespaces.xml", '<?xml version="1.0" encoding="utf-8"?>\n'
          '<!-- 합성 예시 -->\n<ns2:response xmlns:ns2="http://example.go.kr/api" xmlns="http://example.go.kr/default">\n'
          '  <ns2:header><ns2:resultCode>00</ns2:resultCode></ns2:header>\n'
          '  <list count="2">\n'
          '    <row id="r1" kind=\'a&amp;b\'><title><![CDATA[<b>굵게</b> & 그대로]]></title><memo>줄1&#10;줄2 &lt;태그&gt; &#x1F600;</memo><?pi skip?></row>\n'
          '    <row id="r2"><title lang="ko">둘째</title><memo/>섞인 글</row>\n'
          '  </list>\n</ns2:response>\n')
    write(a, "crlf.xml", "<response>\r\n<body>\r\n<items>\r\n<item>\r\n<a>x\r\ny</a>\r\n<b>  </b>\r\n</item>\r\n</items>\r\n</body>\r\n</response>\r\n")

    # Edge: what treeflat keeps and Python refuses, or stops at.
    write(e, "leading-zero.json", '[{"code": 00123, "n": 1}]')
    write(e, "bad-escape.json", '[{"path": "C:\\Users\\x", "n": 1}]')
    write(e, "lone-surrogate.json", '[{"s": "a\\ud800b"}]')
    write(e, "unknown-entity.xml", "<rows><row><name>가&nbsp;나</name><memo>&copy; 2025</memo></row></rows>")
    write(e, "bare-amp.xml", "<rows><row><name>R&D 센터</name><q>a & b</q></row></rows>")
    write(e, "dtd.xml", '<?xml version="1.0"?>\n<!DOCTYPE rows [\n  <!ENTITY co "주식회사">\n]>\n<rows><row><name>&co; 가나</name></row></rows>')
    write(e, "xml-control-char.xml", "<rows><row><memo>a\x01b</memo></row></rows>")
    write(e, "deep.json", "[" * 300 + "]" * 300)
    write(e, "deep.xml", "<a>" * 300 + "</a>" * 300)

    # Pages of one request: the second page completes it; a third file is another answer.
    page1 = data_go_kr({"item": weather_items()[:6]}, 12, rows=6, page=1)
    page2 = data_go_kr({"item": weather_items()[6:]}, 12, rows=6, page=2)
    write(p, "page1.json", j(page1))
    write(p, "page2.json", j(page2))
    write(p, "page2.xml", xml_answer("<items>%s</items>" % "".join(
        "<item>" + "".join("<%s>%s</%s>" % (k, v, k) for k, v in it.items()) + "</item>" for it in weather_items()[6:]), 12, rows=6, page=2))
    write(p, "other.json", j({"data": [{"x": 1}], "totalCount": 1, "currentCount": 1}))

    # The oracle's committed random corpus.
    oracle.gen(os.path.join(out, "oracle"), 120, 20261211)
    oracle.gen_free(os.path.join(out, "oracle"), 80, 20261222)

    # How the oracle reads answers/ then oracle/ (files in name order, as
    # tests/oracle.rs reads them): the quick gate compares treeflat with this.
    lines = []
    for d in ("answers", "oracle"):
        for name in sorted(os.listdir(os.path.join(out, d))):
            if name.endswith((".opts", ".expected")) or name == "python.txt":
                continue
            with open(os.path.join(out, d, name), "rb") as f:
                lines.extend(oracle.dump(name, f.read()))
    with open(os.path.join(out, "oracle", "python.txt"), "wb") as f:
        f.write(("\n".join(lines) + "\n").encode("utf-8"))


if __name__ == "__main__":
    main(sys.argv[1])
