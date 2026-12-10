# Phase 0 6차 발굴 프로브 (candidates/CANDIDATES-6.md의 실측 근거)

2026-12-09, 같은 컨테이너. 오라클은 외부 테스트 스위트/표준이라 저장소에 넣지 않고 fetch 명령만 둔다. 원문 수치는 각 폴더 `LOG.txt`.

| 폴더 | 후보 | 판정 | 핵심 수치 |
|---|---|---|---|
| `url/` | WHATWG 일치 무의존 URL 호스트 추출기 + 파서 불일치(SSRF) 탐지기 | 생존 ① | 백엔드 SSRF 필터가 쓰는 Go net/url·Python urllib이 WHATWG(브라우저/fetch)와 호스트가 다름. 성공 277건 중 Go 126 / Python 77 불일치, 그중 양쪽 비어있지 않고 다른 호스트가 Go 50 / Py 59. `http://evil.com\@127.0.0.1/` → Python 127.0.0.1, 브라우저 evil.com. `http://2130706433/` → Go/Py 그대로, 브라우저 127.0.0.1. |
| `rejected/jsonpatch/` | JSON Patch/Pointer (RFC 6902/6901) 적합성 | 탈락 | python jsonpatch 108/108 적합. go evanphx 6건 발산(리딩제로 인덱스·test value 누락 수용 등). 이미 해결된 문제라 탈락, 예비로만 문서화. |

## 재현

```sh
# URL 오라클 = WHATWG WPT 스위트 + Node 내장 URL
mkdir -p /tmp/probe_r6/url && cd /tmp/probe_r6/url
curl -s -o urltestdata.json https://raw.githubusercontent.com/web-platform-tests/wpt/master/url/resources/urltestdata.json
python3 <repo>/research/round6/url/prep.py        # cases.json + conf.json 생성
node   <repo>/research/round6/url/node_oracle.js  # WHATWG 기준
python3 <repo>/research/round6/url/py.py           # Python urllib
(cd /tmp/r2/go && cp <repo>/research/round6/url/gu.go.txt gu/main.go && go run ./gu)  # Go net/url
# JSON Patch 오라클 = json-patch-tests
curl -s -o tests.json      https://raw.githubusercontent.com/json-patch/json-patch-tests/master/tests.json
curl -s -o spec_tests.json https://raw.githubusercontent.com/json-patch/json-patch-tests/master/spec_tests.json
```

`conf.json`은 고전 SSRF/URL-confusion 페이로드(백슬래시·탭·개행 authority 트릭, 10진/16진/전각/원문자 IP 인코딩, `%E3%80%82`=。 등) 20개다. 세 파서가 같은 문자열에서 서로 다른 호스트를 뽑는 것을 보여준다.
