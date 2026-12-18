# proofworks 진행 현황

## 지금 상태 (2026-12-10)

| 영역 | main에 있는 것 | 남은 것 | 자세히 |
|---|---|---|---|
| 개발자 도구 | 도구 65개를 묶은 `proofkit`, MCP 서버(`proofkit mcp`), Claude Code skill 13개 | 큰 입력에 느린 엔진 4개, 요청 단위 `http` 검사, 웹 플레이그라운드, JSON 바이트 단계, 오라클 버전 갱신 | [GAPS.md](GAPS.md) G29·G32·G33 |
| 비개발자용 오프라인 도구 | 계획 79개 중 62개(앱 30/43, 엔진 32/36) | 시작 전 17개 | [작업별 상태](candidates/CANDIDATES-NONDEV-INDEX.md) |
| 난제 목록(OP) | 20개 모두의 결과 | 결론이 안 난 것은 목록의 상태 칸에 적었다 | [난제 목록](research/open-problems/README.md) |
| Lean 4 증명 | Sortnet, Covarr, Medianet, Srscert, Floatproof | | [lean/README.md](lean/README.md) |
| 배포 | 릴리스 워크플로, 게시 전 검사 | 태그와 릴리스 없음. 크레이트 149개 전부 `publish = false`이고 이름 30개는 crates.io에서 이미 쓰임 | [RELEASING.md](RELEASING.md), [GAPS.md](GAPS.md) G4·G9 |
| CI | PR마다 크레이트별 게이트 | main의 전체 검증이 2026-12-09 저녁 이후 끝까지 돈 적이 없다 | [GAPS.md](GAPS.md) G34 |

아래는 영역별 기록이다. 발굴 라운드마다 낸 보고서는 [candidates/](candidates/README.md)에 있다.

## 생존 후보 전체 (라운드별)

| 라운드 | 크레이트 | 한 줄 정의 | 핵심 오라클 | 구현 상태 |
|---|---|---|---|---|
| 1 | covarr, medianet, sortnet, tarsync | 초기 수치/네트워크/정렬망/동기화 커널 | 자체 검증기 | 구현됨 (crates/) |
| 2 | ignorespec | git과 일치하는 gitignore 매처 + 적합성 스펙, bash 5.3 글롭 레이어 | `git check-ignore` 2.56.1/2.43.0, bash 5.3 | 구현됨 (crates/ignorespec, FINDINGS 14건 + 글롭 15건, GLOB.md) |
| 2 | cronspec | cronie 기준 cron 적합성 + 엔진 | cronie 소스 | 구현됨 |
| 2 | patchguard | 모호하면 거부하는 unified diff 적용기 | GNU patch/git apply | 구현됨 (PR #16) |
| 2 | dotenv-canon | 이식성 있는 .env 로더 | 6종 구현 차분 | 구현됨 |
| 3 | fastdate | Joffe 2025 64비트 날짜 알고리즘 증명 + RFC3339 커널 | 전범위 차분 | 구현됨 |
| 3 | floatproof | serde_json 실수 포맷(Żmij) 증명 | ryu 차분 | 구현됨 (crates/floatproof, PR #30) |
| 4 | hclguard | Terraform(hashicorp/hcl v2) 호환 HCL 파서 + 스캐너 안전성 | hcl v2.25.0 + go-cty v1.19.0, Checkov 3.4.14 | 구현됨 (crates/hclguard, 차분 17,681건+새 시드 10만 건 0 불일치, Checkov 우회 재현·자동수정) |
| 4 | k8squantity | apimachinery 일치 Quantity 엔진 (+ C ABI/WASM, 린터) | apimachinery v0.37.3 | 구현됨 (crates/k8squantity, 오라클 152,072건 0 불일치, FINDINGS 10건) |
| 5 | dockerguard | buildkit 호환 Dockerfile 파서 + 스캐너 안전성 | buildkit v0.35.1 파서·dockerfile2llb, docker run | 구현됨 (crates/dockerguard, 차분 14만 건+공식 이미지 1,078개 0 불일치) |
| 5 | gitconfig | git과 일치하는 git-config 파서·라이터 | `git config` | 구현됨 (crates/gitconfig, PR #28/#31) |
| 6 | urlguard | WHATWG 일치 URL 호스트 추출기 (SSRF) | WPT urltestdata | 구현됨 (crates/urlguard) |
| 7 | mimeguard | WHATWG 일치 Content-Type 파서 (charset/XSS) | WPT mime-types | 구현됨 (crates/mimeguard) |
| 8 | dataurlguard | WHATWG 일치 data: URL 파서 (CSP/XSS) | WPT data-urls | 구현됨 (crates/dataurlguard) |
| 9 | ipresolve | OS connect()(glibc·musl) 일치 IP/호스트 해석기 + SSRF 판정 | 실제 glibc 2.39·musl 64/32비트 (FFI 오라클) | **구현됨 (crates/ipresolve, PR #49, 라이브 차분 7,500만 × 3 libc 0 불일치, make verify 통과)** |
| 10 | idnaguard | UTS-46(브라우저) 일치 IDNA 처리기 (호모글리프) | Unicode IdnaTestV2 | 구현됨 (crates/idnaguard, IdnaTestV2 전 줄 통과, make verify 통과) |
| 11 | tomlguard | TOML 1.0/1.1 버전 핀 스펙 정확 파서 + 최소 버전 판정·1.1→1.0 다운그레이드·이식성 린터 | toml-test 공식 러너(1.0·1.1) + 13개 파서 기록 | 구현됨 (crates/tomlguard, toml-test 1.0·1.1 0 실패, FINDINGS 7건) |
| 12 | csvguard | RFC 4180 축자 보존 CSV 리더 + 8개 리더 불일치 린터·이식성 검사·정규 포매터 | 실제 리더 8종(CPython csv·pandas·Go·Rust csv·papaparse·csv-parse·Ruby·PHP) 320,062건 기록 | **구현됨 (crates/csvguard, 모델 8종 0 불일치, 이식 문서 24만 건 실제 리더 0 불일치, FINDINGS 17건+, make verify 통과)** |
| 13 | b64strict | RFC 4648 정규형 전용 base64 코덱(전단사 전수 검증) + 실제 디코더 25종 모델·lint·가변성 측정 | CPython·Go·Node·JDK·Ruby·PHP·Perl 실제 런타임 61만 문자열 기록 | **구현됨 (crates/b64strict, PR #42, FINDINGS 10건, make verify 통과)** |
| 14 | cookieguard | RFC 6265bis 쿠키 저장·전송 알고리즘 + 접두사 강제 + Cookie 헤더 역함수 리더 + 10개 서버 스택 불일치 탐지기 | WPT cookies 886건 + 실제 파서 10종(Go·Python·Django·Werkzeug·Express cookie 0.7·cookie 2·Rack·Tomcat·PHP·Rust cookie) 673,811건 기록 | **구현됨 (crates/cookieguard, WPT 885/886(나머지 1건은 모든 브라우저도 실패하는 WPT 버그), 모델 10종 0 불일치, 감사 미탐 0, FINDINGS 11건, make verify 통과)** |
| 15 | multiguard | RFC 7578 멀티파트 검증기(11개 파서가 같게 읽는 바디만 수용) + 파일명 traversal 검사 | Go ×2 · Starlette · Werkzeug · Django · busboy · formidable · undici · multer · Rack · PHP 실제 파서 기록 32,272건 | **구현됨 (crates/multiguard, 타깃별 건전성 위반 0, 새 시드 15.6만 건 위반 0, FINDINGS 18건+보류 1, make verify 통과)** |
| 16 | qsguard | x-www-form-urlencoded/쿼리스트링 파서 + HPP 불일치 탐지기 | Go url.ParseQuery · Python parse_qs · Node querystring | **구현됨 (crates/qsguard, 이 스레드 PR #41, make verify 통과)** |
| 17 | jsonguard | 무손실 JSON 파서 + Go/Python/Node 상호운용 불일치 탐지기 | Go encoding/json · Python json.loads · Node JSON.parse | **구현됨 (crates/jsonguard, 이 스레드 PR #43, make verify 통과)** |
| 19 | numguard | strict 정수 문자열 파서 + 4자 불일치(검증 우회) 탐지기 | Go strconv · Python int() · Node parseInt · C strtol | **구현됨 (crates/numguard, 이 스레드 PR #48, make verify 통과)** |
| 20 | floatparse | strict float 문자열 파서 + 4자 불일치 탐지기 | Go ParseFloat · Python float() · Node Number · C strtod | **구현됨 (crates/floatparse, 이 스레드, make verify 통과)** |
| 21 | hexguard | strict hex 디코더 + 3자 불일치 탐지기 | Go encoding/hex · Python bytes.fromhex · Node Buffer.from | **구현됨 (crates/hexguard, 이 스레드, make verify 통과)** |
| 22 | pctguard | strict percent(`%XX`) 디코더 + 3자 불일치 탐지기 | Python unquote · Node decodeURIComponent · Go QueryUnescape/PathUnescape | **구현됨 (crates/pctguard, 이 스레드, make verify 통과)** |
| 23 | imgref | distribution 정규형 이미지 레퍼런스 파서 + 3자 불일치 탐지기 (공급망) | distribution/reference · containerd · go-containerregistry (실제 Go 라이브러리) | **구현됨 (crates/imgref, 이 스레드, golden 52행 0 불일치, make verify 통과)** |
| 24 | ecfg | 무의존 EditorConfig 코어 (글롭 `**`·`{a,b}`·`{1..9}`·`[seq]` + root 워크 + 속성 전처리) | 공식 EditorConfig Python core v0.17.1 (적합성 스위트 통과) | **구현됨 (crates/ecfg, 이 스레드, 레퍼런스 대조 1099케이스 0 불일치, make verify 통과)** |
| 25 | verdiff | 무의존 버전 문자열 교차-생태계 차분 코어 (SemVer 2.0.0 / PEP 440 / Go 수용·순서 + Hazard 분류) | node-semver · Python packaging · golang.org/x/mod/semver (실행 가능 레퍼런스 3종) | **구현됨 (crates/verdiff, 이 스레드, accepts 1155 문자열 0 불일치·compare 96쌍 0 불일치, make verify 통과)** |
| 26 | codeowners | 무의존 CODEOWNERS 매처 + GitHub/gitignore 방언 불일치 탐지기 (소유권 리뷰 게이트 갭) | github.com/hmarr/codeowners(Go, GitHub) · codeowners-utils(npm `ignore`, gitignore) | **구현됨 (crates/codeowners, 이 스레드, 양 오라클 5352 케이스 0 불일치·307 방언-불일치, make verify 통과)** |
| 27 | semverreq | 무의존 npm 호환 semver 범위 매처 (`satisfies` — ^·~·x-range·하이픈·`||` + 프리릴리즈 규칙) | node-semver `satisfies` (npm 레퍼런스) | **구현됨 (crates/semverreq, 이 스레드, node-semver 9274 케이스 0 불일치, make verify 통과)** |
| 28 | purl | 무의존 Package URL(purl) 파서/정규화기/캐노니컬 인코더 (SBOM·취약점 피드 공통 식별자) | packageurl-go v0.1.7 (Syft/Grype 내장) | **구현됨 (crates/purl, 이 스레드, 6989 케이스(1441 유효) 0 불일치·50만 퍼즈 무패닉·멱등, make verify 통과)** |
| 29 | spdx | 무의존 SPDX 라이선스 표현식 파서/검증기 (매니페스트·SBOM `license` 필드) | npm spdx-expression-parse v5.0.0 (npm 자체 검증기) | **구현됨 (crates/spdx, 이 스레드, 11471 케이스(3785 유효) 0 불일치·전 734+66 ID·40만 퍼즈 무패닉, make verify 통과)** |
| 30 | spdx::satisfies | 무의존 SPDX 라이선스 만족 판정 (라이선스 정책 게이트; 29차 spdx 크레이트 확장) | npm spdx-satisfies v6.0.1 (+ spdx-ranges 2.1.1) | **구현됨 (crates/spdx에 satisfies 추가, 이 스레드, 8028 케이스(923 만족) 0 불일치, make verify 통과)** |
| 31 | uritemplate | 무의존 RFC 6570 URI Template 확장기 (REST/하이퍼미디어 API) | 공식 uritemplate-test 적합성 스위트 (스펙 저자 관리) | **구현됨 (crates/uritemplate, 이 스레드, 공식 스위트 270 케이스(양성234·음성36) 0 불일치·40만 퍼즈 무패닉, make verify 통과)** |
| 32 | sfield | 무의존 RFC 8941 HTTP Structured Fields 파서·직렬화기 (Cache-Status·Priority·Signature 등 현대 HTTP 헤더) | 공식 httpwg/structured-field-tests 스위트 (HTTP WG 관리) | **구현됨 (crates/sfield, 이 스레드, 공식 스위트 807 케이스(거부538·can-fail5·정규형왕복264) 0 불일치·40만 퍼즈 무패닉·멱등, make verify 통과)** |
| 33 | cbor | 무의존 RFC 8949 CBOR 디코더 + Core Deterministic 인코더 (COSE·WebAuthn·CoAP·임베디드) | 공식 RFC 8949 Appendix A 테스트 벡터 (cbor/test-vectors) | **구현됨 (crates/cbor, 이 스레드, 공식 벡터 82개(비선호17) 0 불일치·디코드+결정론 재인코딩 바이트일치·EDN 60건·50만/20만 퍼즈 무패닉·멱등, make verify 통과)** |
| 34 | jsonpatch | 무의존 RFC 6902 JSON Patch 엔진 + RFC 6901 Pointer (자체 JSON 파서; k8s·설정·HTTP PATCH) | 공식 json-patch/json-patch-tests 스위트 (크로스 구현) | **구현됨 (crates/jsonpatch, 이 스레드, 공식 스위트 108 케이스(성공74·오류34) 0 불일치·50만/30만 퍼즈 무패닉·파서 왕복 멱등, make verify 통과)** |
| 35 | jsonpatch::merge_patch | 무의존 RFC 7386 JSON Merge Patch (34차 jsonpatch 확장; application/merge-patch+json) | RFC 7386 부록 A + npm json-merge-patch 레퍼런스 차분 | **구현됨 (crates/jsonpatch에 merge_patch 추가, 이 스레드, 부록15+차분4000=4015 케이스 0 불일치·RFC6902 108 케이스 유지, make verify 통과)** |
| 36 | jcs | 무의존 RFC 8785 JSON Canonicalization Scheme (서명·해시 입력용 정준 바이트열; JWS·검증가능 자격증명) | cyberphone/json-canonicalization 공식 벡터 + ECMAScript JSON.stringify 숫자 차분 | **구현됨 (crates/jcs, 이 스레드, 공식 벡터 6/6 + 숫자 30032/30032 0 불일치·50만 텍스트 멱등·100만 더블 왕복, make verify 통과)** |
| 37 | base32 | 무의존 RFC 4648 strict base32 + base32hex 코덱 (정규형 전용; base32 malleability 제거 — TOTP/2FA 시크릿·콘텐츠 주소·서명) | CPython base64 (b32/b32hex) + Go encoding/base32 (인코드 일치) + RFC 4648 §10 벡터 | **구현됨 (crates/base32, 이 스레드, 13차 b64strict 자매; 인코드 2507 + 디코드 33150 케이스 0 불일치·비정규 12018개 거부(CPython 수용)·전수 꼬리 전단사·300만 퍼즈, make verify 통과)** |
| 38 | punycode | 무의존 RFC 3492 Punycode(Bootstring) 트랜스코딩 (IDN `xn--` 변환 계층; `idna` 크레이트 트리 없이) | CPython punycode 코덱 + node punycode.js (인코드 일치) + RFC 3492 §7.1 권위 예제 | **구현됨 (crates/punycode, 이 스레드, 인코드 8002 + 디코드 14937 케이스 0 불일치·오버플로 전수 체크·서로게이트(비-스칼라) 거부 3건·200만 퍼즈, make verify 통과)** |
| 39 | ipcanon | 무의존 strict IPv4/IPv6 파서 + RFC 5952 캐노니컬 텍스트 (로깅·dedup·허용목록 정규화; 텍스트 우회 차단) | CPython ipaddress (.compressed = RFC 5952) + Go net/netip (일치) | **구현됨 (crates/ipcanon, 이 스레드, 28285 케이스 0 불일치·비정준 13634개 플래그·멱등·300만 퍼즈, make verify 통과)** |
| 40 | ipcanon::prefix | 무의존 RFC 4632 CIDR 프리픽스 파싱·정준화·포함 판정 (39차 ipcanon 확장; 방화벽·허용목록·서브넷 검사) | CPython ipaddress ip_network (strict + strict=False) + Go net/netip (일치) | **구현됨 (crates/ipcanon에 prefix 추가, 이 스레드, 프리픽스 17749 + 포함 6002 케이스 0 불일치·39차 28285 유지·400만 퍼즈, make verify 통과)** |
| 41 | uriref | 무의존 RFC 3986 URI 참조 해석(§5.2 strict) + remove_dot_segments (`<a href>`·HTTP 리다이렉트·링크 재작성; `url` 크레이트 트리 없이) | RFC 3986 §5.4 권위 예제표 + Go net/url ResolveReference (§5.4 전표 일치) | **구현됨 (crates/uriref, 이 스레드, §5.4 42 + Go 차분 27816 케이스 0 불일치·parse/recompose 항등·220만 퍼즈, make verify 통과)** |
| 42 | httpdate | 무의존 RFC 9110 HTTP-date 파서/포매터 (IMF-fixdate·RFC 850·asctime; Date·Expires·Last-Modified·HTTP 캐시) | Go net/http.ParseTime + http.TimeFormat | **구현됨 (crates/httpdate, 이 스레드, 56984 케이스 0 불일치·7518 거부·연 0000~9999 왕복 200만·300만 퍼즈, make verify 통과)** |
| 43 | checksum | 무의존 CRC-32(IEEE)·CRC-32C(Castagnoli)·Adler-32·CRC-64/XZ 체크섬 (일괄+증분; gzip·zlib·PNG·ext4·Btrfs·.xz 무결성) | Go hash/crc32(IEEE+Castagnoli)·hash/adler32·hash/crc64(ECMA) + Python zlib(crc32·adler32 2차) | **구현됨 (crates/checksum, 이 스레드, 명시 2201 + 시드 64 케이스 최대 1 MB 0 불일치·증분=일괄 4000분할·NMAX 경계·랜덤 20만 퍼즈, make verify 통과)** |
| 44 | maildate | 무의존 RFC 5322 email Date: 파서 (요일·2/4자리 연도·숫자/명명 존·RFC850·초 생략; 메일·MIME 날짜) | CPython email.utils.parsedate_to_datetime(§4.3 obs-zone 충실) + Go net/mail 교차검증(파싱 서브셋 일치) | **구현됨 (crates/maildate, 이 스레드, 6150 케이스 0 불일치·550 거부·연 0100~9999 왕복 100만·랜덤 토큰 50만 퍼즈·Go 665/665, make verify 통과)** |
| 45 | base85 | 무의존 Ascii85(Adobe/btoa; PDF·PostScript·git diff) + base85/RFC1924 코덱 (인코드/디코드; z 숏컷·엄격 오버롱) | Python base64.a85/b85(골드) + Go encoding/ascii85 인코드 교차검증 | **구현됨 (crates/base85, 이 스레드, 269 인코드 + 3109 디코드 0 불일치·바이트열 20만 왕복·랜덤 40만 퍼즈·Go 269/269, make verify 통과)** |
| 46 | qprint | 무의존 quoted-printable(RFC 2045 §6.7) 코덱 (text/binary/header 모드; 메일·MIME CTE) | CPython binascii.b2a_qp/a2b_qp(quopri; 권위 C 소스 포팅) | **구현됨 (crates/qprint, 이 스레드, 807×4 인코드 + 1669×2 디코드 0 불일치·바이트열 30만 왕복·랜덤 50만 퍼즈, make verify 통과)** |
| 47 | mimeword | 무의존 RFC 2047 encoded-word(=?cs?B/Q?…?=) 헤더 디코더 (Subject·From 비-ASCII; bytes+charset 세그먼트) | CPython email.header.decode_header(+ 관용 a2b_base64 권위 C 소스 포팅) | **구현됨 (crates/mimeword, 이 스레드, 6832 케이스 0 불일치·정상 워드 20만 왕복·랜덤 =?-laden 50만 퍼즈, make verify 통과)** |
| 48 | uucode | 무의존 uuencode/uudecode (라인 코덱 b2a_uu/a2b_uu + begin/end 파일 봉투; .uu·sharutils·구 메일/Usenet) | CPython binascii.b2a_uu/a2b_uu (상위 uu 모듈은 3.13서 제거 → 라인 함수만 라이브 오라클) | **구현됨 (crates/uucode, 이 스레드, 인코드 556×2 + 디코드 3182 0 불일치·라인 왕복 30만·파일 봉투 왕복 2만·랜덤 라인 50만 퍼즈, make verify 통과)** |
| 49 | fnv | 무의존 FNV-1/FNV-1a 해시 32·64·128비트 (증분+원샷+core::hash::Hasher; 해시테이블·블룸필터·캐시) | Go hash/fnv (New32/New32a/New64/New64a/New128/New128a) | **구현됨 (crates/fnv, 이 스레드, 6변형×1825 0 불일치·청크 스트리밍=원샷 100만, make verify 통과)** |
| 50 | shlex | 무의존 POSIX 셸 단어 분리 + 셸-안전 인용 (split/quote/join; 명령줄 파싱·조립, 주입 회피) | Python shlex.split / shlex.quote (표준 라이브러리) | **구현됨 (crates/shlex, 이 스레드, split 1906 + quote 767 0 불일치·split∘join 왕복 20만·랜덤 50만 퍼즈, make verify 통과)** |

## 보안 파서 패리티 스위트

6~10라운드의 다섯 후보는 하나의 테마로 묶인다: **"레이어마다 파서가 같은 입력을 다르게 본다"** → 그 불일치가 보안 우회가 된다.

| 후보 | 레이어 | 공격 클래스 | 대표 증거 |
|---|---|---|---|
| urlguard | 브라우저 URL 호스트 | SSRF 허용목록 우회 | `evil.com\@127.0.0.1` → Python 127.0.0.1 / 브라우저 evil.com |
| ipresolve | OS 소켓/리졸버 | SSRF (connect 다이얼) | `0177.0.0.1` → glibc 127.0.0.1 / Python·Go 거부 |
| idnaguard | 도메인 IDNA | 호모글리프·허용목록 | `faß.de` → 브라우저 xn--fa-hia.de / Python fass.de |
| mimeguard | Content-Type 헤더 | charset 혼동 XSS | `text/html;test;charset=gbk` → 브라우저 gbk / Go None |
| dataurlguard | data: URL | CSP/XSS 우회 | `data:; base64,WA` → 브라우저 "X" / Python "WA" |
| b64strict | base64 토큰 | 토큰 malleability (서명/JWT 우회) | `aGVsbG8=`·`aGVsbG9=` 둘 다 "hello"로 디코드(비정규) |
| cookieguard | Cookie/Set-Cookie 헤더 | 세션 고정·쿠키 하이딩·접두사 우회 | `a=b; ; c=d` → Python이 c=d 버림 / Go 유지 |
| multiguard | multipart/form-data 바디 | 업로드 필터 우회·필드 스머글링 | `filename=../../etc/passwd` → Go `passwd` / Python 전체 경로 |
| qsguard | 쿼리스트링/form-urlencoded (파라미터 레이어) | HTTP 파라미터 폴루션·캐시 포이즈닝 | `a=1;b=2&c=3` → Go `{c:3}` / Python·Node `{a:"1;b=2",c:3}` |
| jsonguard | JSON 페이로드 (수치/문자열) | 상호운용 취약성 (id/금액 불일치) | `100000000000000000001` → Python 정확 / Go·Node 반올림 |

이들을 한 크레이트군(공용 오라클 하네스 공유, 각각 독립 크레이트)으로 묶으면 "브라우저·프런트가 실제로 하는 파싱 vs 백엔드가 검증에 쓰는 파싱"의 HTTP 입력 전 레이어(호스트·IP·도메인·MIME·data:·base64·쿠키·멀티파트·파라미터·JSON)를 커버하는 무의존 보안 검증 툴킷이 된다. 이 통합은 별도 `httpguard` 크레이트 대신 proofkit의 `check`로 했다(아래 "통합 제품 레이어", PR #116). `multiguard`는 `proofkit multiguard`로 쓴다.

## 탈락(레드팀 컷) 기록

정직한 레드팀을 위해 "이미 해결됨/오라클 없음"으로 탈락시킨 것도 기록한다.

| 후보 | 라운드 | 탈락 사유 |
|---|---|---|
| verscmp (버전 비교) | 2 | 주요 구현 전부 일치(해결됨) |
| shellquote, ssrfguard(분류) | 2 | 결함이 이미 CVE화됨 / 강한 구현 존재 |
| npmrange, jcs, imgref | 3 | 해결됨 또는 예비 |
| JSON Patch/Pointer | 6 | python 108/108 적합(해결됨) |
| Structured Fields(RFC 8941) | 9 | 성숙한 적합 파서 다수 존재 |
| yamldiff | 4 | 유명 문제라 난제 축 약함(예비) |
| path normalization | 18 | Go/Python/Node 3자 수렴(보안 케이스 전원 일치), 해저드 아님 |

## 발굴 성숙도 메모 (18차 기준: 발굴 단계 종료)

4~17라운드에서 개발자 실무 포맷·보안 파서를 집중 발굴해 **16개 후보가 생존**했다(1차 수치/정렬 커널 4개 별도). "크리스프 3자 stdlib 오라클 + 파서 불일치 → 보안 우회" 광맥은 JSON(17차)에서 정점에 도달했고, 18차 path normalization이 3자 수렴(생존 0)으로 바닥을 확인했다. 남은 HTTP 씨앗(Range/If-Range, Accept q-value, chunked)은 독립 오라클이 1개뿐이라 차분 강도가 약하다.

**방침 전환**: 추가 발굴은 3개 이상 독립 오라클이 확보되는 크리스프 타깃이 나타날 때만 1회성으로. 비중은 (1) 생존 후보 구현 완주와 (2) 보안 패리티 스위트의 단일 `httpguard` 메타 크레이트 통합으로 이동.

## 구현 현황 요약 (2026-12-09)

- **구현 완료(crates/, main 병합)**: covarr·medianet·sortnet·tarsync(1차), ignorespec·cronspec·patchguard·dotenv-canon(2차), fastdate·floatproof(3차), k8squantity(+ffi)·hclguard·dockerguard·gitconfig·tomlguard, urlguard·mimeguard·dataurlguard·ipresolve, **qsguard·jsonguard·numguard·floatparse·hexguard·pctguard·imgref·ecfg·verdiff·codeowners·semverreq·purl·spdx(+satisfies)·uritemplate·sfield·cbor·jsonpatch**(이 스레드).
- **multiguard**(15차): 구현됨 (crates/multiguard). 48개 규칙, 11개 실제 파서 차분에서 타깃별 위반 0. formidable 결함 3건(동명 파일 순서 뒤섞임, boundary 키워드로 파서 오선택) 등 FINDINGS 18건, 가용성 문제 1건은 메인테이너 통지 전까지 공개 보류.
- **idnaguard**(10차)·**b64strict**(13차): 구현 완료 (crates/, main 병합).
- **남은 빈틈과 후속 작업**: [GAPS.md](GAPS.md) (2026-12-09 감사).
- **csvguard**(12차): 구현 완료 (claude/csvguard-core). 8개 CSV 리더 실행 모델 + 이식성 프로필 19규칙 + lint/fmt CLI.
- qsguard(16차)·jsonguard(17차)·numguard(19차)·floatparse(20차)는 구현 스레드가 없던 미할당 후보라 이 발굴 스레드에서 직접 구현했다(모두 make verify 통과). 나머지 보안 스위트도 모두 main에 들어왔고, 통합은 proofkit이 맡았다(PR #116).

## 입력-값 파싱 불일치 툴킷

보안 스위트가 "레이어마다 파서가 입력을 다르게 본다"(호스트~바디)를 겨냥한다면, 그 위에서 **애플리케이션이 사용자 값을 실제 타입으로 해석하는 지점**의 불일치를 겨냥하는 그룹이 따로 자란다. 모두 이 발굴 스레드에서 직접 구현(no_std, 무의존, 실제 다자 파서 코퍼스를 오라클로):

| 크레이트 | 레이어 | 대표 불일치 |
|---|---|---|
| qsguard | 쿼리/form 파라미터 추출 | `a=1;b=2&c=3` → Go `{c:3}` / Python·Node `{a,c}` |
| jsonguard | JSON 수치/문자열 | `100000000000000000001` → Python 정확 / Go·Node 반올림 |
| numguard | 정수 문자열 | `010` → C/Go base-0 =8 / Python·Node =10; `١٢٣` → Python =123 |
| floatparse | 실수 문자열 | `0x1p4` → Go·C =16 / Python·Node 거부; `Number("")`=0 |
| hexguard | hex 디코딩 | `dead beef` → Python deadbeef(ws skip) / Go 거부 / Node dead(절삭); `dea` → Node de |
| pctguard | percent(`%XX`) 디코딩 | `%2`·`100%` → Python 리터럴 유지 / Node throw / Go 거부; `%C0%80` → Python U+FFFD / Node throw / Go raw 바이트 |

## 공급망 레이어 (23차~)

입력-값 파싱(값→타입) 광맥이 22차로 완결된 뒤, 코디네이터 지정 미소유 시드 중 **컨테이너 이미지 레퍼런스**로 이동했다. 오라클이 "3개 stdlib 파서"가 아니라 **3개 레퍼런스 구현**(실제 Go 라이브러리)인 광맥.

| 크레이트 | 레이어 | 대표 불일치 |
|---|---|---|
| imgref | 이미지 레퍼런스 정규화(공급망) | `nginx` → distribution/containerd `docker.io` / go-containerregistry `index.docker.io`; `nginx:1.2@sha256:…` → distribution 태그 유지 / containerd·gcr 태그 버림; `MyReg/nginx` → distribution 호스트 수용 / gcr 거부 |
| purl (28차) | Package URL 파싱/정규화(SBOM·취약점 피드 공통 식별자) | 오라클 packageurl-go v0.1.7(Syft/Grype 내장). 스킴·슬래시·서브패스/쿼리 분리·우측-우선 `@`/`/` 분할·세그먼트별 percent·타입별 규칙(pypi `_`→`-`, mlflow databricks, chrome-extension/cpan/julia/swift…) 바이트 단위 재현. crates.io `packageurl`의 percent-encoding·phf 의존 제거(의존성 0). no_std·wasm. 6989 케이스(1441 유효) 0 불일치 |
| spdx (29차) | SPDX 라이선스 표현식 파싱/검증(매니페스트·SBOM `license` 필드) | 오라클 npm spdx-expression-parse v5.0.0(npm이 package.json 검증에 사용) + spdx-license-ids 3.0.24 + spdx-exceptions 2.5.0. 연산자 대소문자 무시/ID 민감, `+`/공백 규칙, `AND`>`OR` 우결합, 괄호=구조, LicenseRef/DocumentRef를 바이트 단위 재현. ID 테이블(734+66) 임베드. cargo-deny의 crates.io `spdx`(smallvec 의존) 대비 의존성 0. no_std·wasm. 11471 케이스(3785 유효) 0 불일치 |
| spdx::satisfies (30차) | SPDX 라이선스 만족 판정(정책 게이트) | 오라클 npm spdx-satisfies v6.0.1 + spdx-ranges 2.1.1(동일 ID 버전 해석). replace_gpl(`-or-later`/`-only`) + DNF 전개 + 범위 호환성(예외 일치·4-케이스 plus·spdx-ranges 인덱스) 재현. 29차 크레이트 확장(파서 재사용 → 의존성 0 유지). range 테이블(36) 임베드. no_std·wasm. 8028 케이스(923 만족) 0 불일치 |

## 웹/API 인프라 레이어 (31차~)

식별자/공급망 레이어에서 **웹·API 인프라 포맷**으로 인접 확장. 지금까지 중 가장 크리스프한 오라클 유형 — 스펙 저자가 관리하는 **공식 적합성 스위트**(실행 프로세스 불필요, 기대 출력이 JSON에 공개). 36차 jcs는 여기에 **ECMAScript 레퍼런스 고정 숫자 차분**을 더함(부동소수 정준화 = big-integer 정확 산술이 코어).

| 크레이트 | 레이어 | 오라클 / 핵심 |
|---|---|---|
| uritemplate | RFC 6570 URI Template 확장(REST/하이퍼미디어) | 공식 uritemplate-test 스위트(스펙 저자 관리). 연산자 `+ # . / ; ? &` + prefix(`:N` 코드포인트)·explode(`*`) + list/map 비대칭 + reserved-vs-unreserved 인코딩 + 무효 템플릿 거부. 기존 Rust 크레이트와 달리 공식 스위트 전통과 + 의존성 0. no_std·wasm. 270 케이스(양성234·음성36) 0 불일치. (31차 CPE는 유일 오라클이 빌드 불가 2015 파이썬 패키지뿐이라 보류 — 오라클 품질이 타깃 선정을 좌우) |
| sfield | RFC 8941 HTTP Structured Fields 파서·직렬화기(Cache-Status·Priority·Signature 등) | 공식 httpwg/structured-field-tests 스위트(HTTP WG 관리). Item·List·Dictionary + Integer·Decimal(이진부동소수 금지, i64 천분위)·String·Token·ByteSeq(엄격 base64)·Boolean + 파라미터·inner list. `canonical`이 파싱값에서 유도돼 **파서·직렬화기 동시 검증**(수용→정규형 재직렬화, 거부→실패). 최상위 SP-only vs 내부 OWS, 중복키 위치/승리, Boolean 축약. no_std·wasm. 807 케이스(거부538·can-fail5·정규형왕복264) 0 불일치·2.7M ops/s. |
| cbor | RFC 8949 CBOR 디코더 + Core Deterministic 인코더(COSE·WebAuthn·CoAP·임베디드) | 공식 RFC 8949 Appendix A 벡터(cbor/test-vectors). 전 major type·indefinite→definite·태그 보존(bignum 포함)·simple/undefined·half/single/double. 결정론 인코딩(§4.2.1): 최단 정수·**값 보존 최단 부동소수**(NaN→캐노니컬 half)·맵 키 바이트열 정렬. 디코드 + 결정론 재인코딩 바이트일치로 **디코더·인코더 동시 검증**. no_std·wasm. 벡터 82개(비선호17) 0 불일치·EDN 60건·멱등. |
| jsonpatch | RFC 6902 JSON Patch + RFC 7386 Merge Patch 엔진 + RFC 6901 Pointer(k8s·설정·HTTP PATCH) | 공식 json-patch/json-patch-tests 스위트(크로스 구현) + RFC 7386 부록 A·npm json-merge-patch 레퍼런스. 6연산(add·remove·replace·move·copy·test)·**오류 경계**(부모 존재·재귀 금지·배열 인덱스 규칙·대상 존재·심층 동치) + RFC 7386 재귀 오버레이(null 키 제거·배열 비병합) + 자체 RFC 8259 JSON 파서·RFC 6901 포인터 2단계 이스케이프. no_std·wasm. RFC6902 108 + RFC7386 4015 케이스 0 불일치. |
| jcs | RFC 8785 JSON Canonicalization Scheme(서명·해시 입력; JWS·검증가능 자격증명·결정론 로그) | cyberphone/json-canonicalization 공식 벡터(스펙 저자 관리) + ECMAScript JSON.stringify 숫자 차분. 공백 제거·객체 키 UTF-16 코드유닛 정렬·문자열 최소 이스케이프 + **ECMAScript Number::toString 숫자 포맷**. 핵심 난제: 정확 등거리에서 Rust 최단-부동소수(홀수 택) vs ECMAScript(round-half-to-even) 분기 → **정확 big-integer tie 판정기**(`halfway_partner`/`eq_scaled`/base-2³² `Big`)로 `2a==C·10^p` 무오차 검출·짝수 보정. 기존 Rust JCS 크레이트의 serde_json·ryu 의존 제거(자체 파서+포매터, 의존성 0). no_std·wasm. 공식 벡터 6/6 + 숫자 30032/30032 0 불일치·50만 멱등·100만 왕복. |

남은 미소유/인접 시드: relative JSON Pointer·JSONPath(RFC 9535 CTS 공식 스위트)·JSON Schema(JSON-Schema-Test-Suite), dCBOR/CDE(RFC 8949 §4.2.2)·COSE(RFC 9052)·CBOR 시퀀스(RFC 8742, `decode_prefix` 기 지원), RFC 9651(SF 개정 — Date·Display String), RFC 3986 URI 참조 분해·정규화, RFC 7239 Forwarded, RFC 8288 Link, 버전 범위 번역(cargo/pip/maven; npm은 27차 semverreq 완료), CPE(cpe:2.3) 파싱·바인딩. JSON 계열은 파싱(jsonguard)·포인터/패치/머지(jsonpatch)·정규화(jcs)로 성숙 — 다음은 쿼리(JSONPath)나 스키마. glob(ignorespec PR #56)·보안 스위트는 소유됨. RFC 4648 코덱 계열은 base64(13차 b64strict)·base32/base32hex(37차 base32)로 성숙 — 전이 커널(정규형 전단사+잔여비트/패딩 강제)은 base64url·Crockford base32·z-base-32로 확장 가능. 38차 punycode(RFC 3492)는 국제화 변환으로 인접 확장 — full IDNA(UTS-46, 10차 idnaguard)의 핵심 부품이며 오버플로/비-스칼라 하드닝 포함. 39차 ipcanon(RFC 5952)은 IP 텍스트 정규화 — std `Ipv6Addr::Display`가 완전히 따르지 않는 공백을 무의존으로 메우고(유일 정준형 부재 → ACL/SSRF 텍스트 우회), ipaddress·netip 두 레퍼런스에 일치. 40차는 ipcanon에 CIDR 프리픽스(RFC 4632) 파싱·정준화·포함 판정을 더해 주소+네트워크를 한 크레이트로 제공(파서 재사용, 의존성 0 유지). 41차 uriref(RFC 3986 §5)는 URI 참조 해석 — `url` 크레이트의 무거운 트리 없이 §5.2 해석만 무의존으로; §5.4 권위 예제표를 하드코딩하고 Go net/url의 충실 서브셋으로 대규모 차분(Go 특이점은 스코프 아웃). 42차 httpdate(RFC 9110 §5.6.7)는 HTTP 날짜 세 포맷 파싱 + IMF-fixdate 생성 — Go net/http.ParseTime 차분, Hinnant epoch로 연 0000~9999 왕복. 43차 checksum은 파서 계열에서 **알고리즘 커널**로 축을 넓혀 CRC-32(IEEE)·CRC-32C(Castagnoli)·Adler-32·CRC-64/XZ 네 체크섬을 일괄+증분으로 제공 — Go hash/*(crc32c·crc64/xz 정식 레퍼런스) 차분 + Python zlib 2차 교차검증(crc32·adler32), RevEng 카탈로그 체크값으로 즉시 검증, 공유 xorshift64* 스트림으로 1 MB 케이스를 코퍼스 1행에 담고 증분=일괄 불변식 확인. 인접 광맥: FNV·CRC-16 계열, 체크 문자(Luhn·Verhoeff·ISO 7064), zlib/gzip 헤더 파서(Adler-32 재사용), CRC 파라미터 일반화(RevEng 모델 테이블). 44차 maildate는 날짜 축을 HTTP(42차)→email(RFC 5322 §3.3/§4.3)로 확장 — 오라클 선정을 **프로브로 검증**해, §4.3 obs-zone 표에 충실한 CPython email.utils를 골드로 쓰고(Go net/mail은 명명 존을 0으로 처리해 불충실 → 파싱 서브셋 교차검증만), `_parsedate_tz`를 바이트 단위 포팅. 68/69 정수 피벗·±HHMM 분 스케일·`-0000` 존-미상이 핵심 특이점. 인접: RFC 5322 주소(parseaddr), cookie Expires. 45차 base85는 코덱 계열(b64strict 13차·base32 37차·punycode 38차)을 base-85로 확장 — Ascii85(Adobe/btoa; PDF·PostScript·git diff)와 base85/RFC1924를 한 크레이트로. 오라클은 Python base64.a85/b85(골드)·Go encoding/ascii85(인코드 교차검증 269/269). Go가 오버롱을 침묵 오버플로하는 반면 Python/base85는 거부 — `z` 숏컷·오버롱 거부(full/partial)·공백 스킵(\f 제외)·lone-char 패딩 검사가 핵심. 인접: Z85(ZeroMQ RFC 32), Adobe 프레이밍/foldspaces, Base58, quoted-printable(quopri). 46차 qprint는 코덱(base85)과 이메일(maildate)을 quoted-printable(RFC 2045 §6.7)로 연결 — quopri가 위임하는 binascii.b2a_qp/a2b_qp(C 구현)를 권위 소스에서 바이트 단위 포팅. CRLF 자동 감지·76열 소프트 랩·행말 공백 제자리 인코딩·whole-line `.`→=2E·header `_` 모드가 인코드의 핵심, 디코드는 절대 실패 없는 관용. text/binary/header 세 플래그 모두 지원. 인접: RFC 2047 encoded-word(=?Q?/=?B?; header 모드 + b64strict 재사용), Go mime/quotedprintable 2차 오라클. 47차 mimeword는 이메일 3부작(maildate·qprint·mimeword)을 완결 — RFC 2047 encoded-word(=?cs?B/Q?…?=)를 (bytes, charset) 세그먼트로 디코드. CPython email.header.decode_header + 관용 a2b_base64(strict=False)를 권위 C 소스에서 바이트 단위 포팅. ecre 정규식의 비-regex 결정적 스캔·Q(`_`→space)·B(관용 base64·깨진 입력도 디코드)·인접어 공백 제거·동일 charset run 병합이 핵심. charset 변환은 호출자 몫(decode_header 동형). 인접: encoded-word 인코더, RFC 2231 파라미터, parseaddr, Go mime/encodedword 2차 오라클. 48차 uucode는 binascii 코덱 광맥(base64 13차·base32 37차·base85 45차·QP 46차·encoded-word 47차)의 남은 고전 **uuencode**를 추가 — binascii.b2a_uu/a2b_uu(6↔8비트 누산기)를 바이트 단위 포팅하고 그 위에 begin/end 파일 봉투를 얹음. 짧은 줄 제로 패딩·작은 len의 잉여 본문=Trailing garbage·`` ` ``(0x60) 제로 수용·빈 줄 Missing length가 핵심. 상위 `uu` 모듈이 3.13서 제거돼 라이브 오라클은 라인 함수뿐이라 파일 봉투는 라운드트립+구조로 규정. 이 라운드 시작 시 `crates/punycode`(38차)와 이름 충돌을 발견·원복(원본 보존) → 이후 **크레이트 인벤토리 확인**을 선행 규칙으로. 인접: binascii BinHex(a2b_hqx/rlecode_hqx), Go hash/fnv, base16/base32hex, Z85, 체크 숫자(Luhn/Verhoeff). 49차 fnv는 43차 checksum(CRC/Adler) 이후 처음으로 **비-CRC 해시 축**을 열어 FNV-1/FNV-1a를 32·64·128비트로 제공 — Go hash/fnv(6변형) 바이트 단위 일치, 128비트 prime(2^88+2^8+0x3b)·`Sum(nil)` big-endian 출력까지. 순수 정수 폴드라 **무할당 no_std**이고 `core::hash::Hasher`(32·64)+`FnvBuildHasher`(Fnv64a)로 `HashMap` 드롭인. 자명한 알고리즘이라 "빠른 승리"지만 상수·순서·바이트 순서의 바이트 단위 검증이 가치. 인접: base32hex/base16(RFC 4648, base32 크레이트 미포함 확인), 일반화 CRC, stdlib 오라클 부재 해시(xxHash·Murmur3·SipHash)는 공개 벡터+자작 레퍼런스 필요. 50차 shlex는 보안·파싱 guard 계열(csvguard·dockerguard·qsguard·urlguard)에 **POSIX 셸 단어 분리 + 셸-안전 인용**을 더함 — Python shlex(split/quote/join)의 4상태 토크나이저를 바이트 단위 포팅. 단일 인용=전부 리터럴·이중 인용=`"`/`\`만 이스케이프·비인용 백슬래시·빈 인용 토큰·2종 ValueError가 핵심이고 `split(join(parts))==parts` 왕복 보장. 셸을 띄우지 않고 명령줄을 파싱/조립하는 주입 회피 안전 원시연산. crates.io `shlex`와 달리 Python과 바이트 단위 일치. 인접: Go time.ParseDuration/Duration.String, Go strconv.Quote/Unquote, Go path.Clean/filepath.Clean, base32hex/base16.

## 개발 설정 레이어 (24차~)

24차부터는 "실행 가능한 레퍼런스/적합성 스위트가 있는 개발 환경 설정 포맷"으로 확장. 오라클은 공식 레퍼런스 구현 1개면 충분(Track D).

| 크레이트 | 레이어 | 오라클 / 핵심 |
|---|---|---|
| ecfg | `.editorconfig` 속성 해석 | 공식 EditorConfig Python core v0.17.1(적합성 스위트 통과). 글롭 `**`/`{a,b}`/`{1..9}`/`[seq]` + root 워크 + indent/tab 전처리. no_std·wasm. 1099케이스 0 불일치 |

## 버전 의미 레이어 (25차~)

25차는 "같은 버전 문자열을 서로 다르게 해석하는 폴리글랏 생태계"로 확장. 단일 레퍼런스가 아니라 **교차-불일치 자체**가 도구 가치. 오라클은 실행 가능한 레퍼런스 3종을 동시에 사용(Track B/D).

| 크레이트 | 레이어 | 오라클 / 핵심 |
|---|---|---|
| verdiff | 버전 문자열 교차-생태계 해석 | node-semver · Python packaging · golang.org/x/mod/semver. SemVer 2.0.0 수용·순서 + PEP 440 수용(VERSION_PATTERN) + Go 수용. `Hazard`로 AcceptanceDiverges/Pep440PostNotPre/Pep440BuildIsLocal 분류. no_std·wasm. accepts 1155 문자열(923 수용-불일치) 0 불일치, compare 96쌍 0 불일치 |
| semverreq | npm semver 범위 만족 판정 (27차) | node-semver `satisfies`(npm 레퍼런스). 범위 문법 전체(`^`·`~`·x-range·하이픈·`||`·비교자) + 프리릴리즈 규칙 정확 재현. Cargo `semver` 크레이트가 못 하는 npm 범위를 무의존으로 제공. no_std·wasm. 9274 케이스(1509 만족) 0 불일치 |

## 소유권/리뷰 게이트 레이어 (26차~)

26차는 "같은 CODEOWNERS 파일을 서로 다르게 해석하는 방언"으로 확장(verdiff와 동형: 교차-불일치 자체가 가치). 레퍼런스 2종을 동시에 오라클로 사용.

| 크레이트 | 레이어 | 오라클 / 핵심 |
|---|---|---|
| codeowners | CODEOWNERS 소유권 해석 | github.com/hmarr/codeowners(Go, GitHub) · codeowners-utils(npm `ignore`, gitignore). GitHub 매처 = hmarr 충실 포팅, gitignore 매처 = `ignore` 조상-디렉터리 드라이버 역설계. `Hazard`로 GithubUnowned/GitignoreUnowned/DifferentOwner 분류. no_std·wasm. 양 오라클 5352 케이스(307 방언-불일치) 0 불일치 |

## 통합 제품 레이어 (51차~): proofkit

51차부터는 작은 크레이트를 더 늘리지 않고, 지금까지의 엔진을 한 제품으로 묶는다. GAPS.md §G8의 `httpguard` 통합도 별도 크레이트가 아니라 proofkit의 모듈로 흡수한다.

| 단계 | 내용 | 상태 |
|---|---|---|
| 1 | `crates/proofkit`: 단일 바이너리 CLI. `check` 10종(url·base64·hex·int·float·percent·json·query·image·version), `canon` 5종, 코덱 13종, 체크섬 10종, 셸 단어 분리·인용, `explain`·`list`, `--json`·`--lines`·`--fail-on`, 종료 코드 0/1/2 | 완료 |
| 1.5 | httpguard 흡수: `check` 5종 추가(ip·domain·cookie·content-type·data-url), 합계 15종(PR #410에서 email을 더해 16종). ip에는 URL 파서 행을 더해 `127.0.0.1.`·`①②⑦.0.0.1`·`%31%32%37.0.0.1`처럼 URL 파서만 주소로 읽는 호스트를 잡는다 | 완료 |
| 2 | `scan`: 저장소 파일 7종(Dockerfile·.env·Terraform·TOML·JSON·CSV·git 설정)을 git이 보는 대로 훑어 파일·줄 번호로 보고. 심각도 한 척도(high 서로 다르게 읽음, medium 한쪽만 거부 또는 비교 못 함, low 참고), 출력 4종(text·json·github·sarif), `--only`·`--exclude`·`--disable`·`--as`·`--show-values`, 종료 코드 0/1/2 | 완료 |
| 2b | 요청 단위 `http` 검사(URL·Host·쿠키·Content-Type·쿼리·본문 JSON·멀티파트를 한 번에) | 시작 전 (GAPS G33) |
| 3 | `mcp`: 같은 검사를 MCP 서버로 제공. 도구 9개(`check_value`·`scan_files`·`scan_text`·`canonical_form`·`explain_rule`, PR #410에서 `find_secrets`·`mask_secrets`, 셸 단어 `quote_shell_words`·`split_shell_words`), 전부 읽기 전용. 프로토콜 층은 `mcpserve`(2026-07-28 무상태 프로토콜과 2024-11-05~2025-11-25 `initialize` 핸드셰이크). `proofkit mcp call TOOL JSON`으로 클라이언트 없이 한 번 호출 | 완료 |
| 4 | 브라우저 플레이그라운드(같은 라이브러리의 wasm 빌드) | 시작 전. wasm 빌드가 원본과 같은 답을 내는 것까지 확인 (GAPS G33) |
| 5 | 흩어진 개발자 도구를 한 바이너리로: `proofkit mcp`가 devfacts의 MCP 도구까지 같은 서버에서 제공(플러그인은 MCP 서버 하나만 등록, `mcp call --summary`), 워크스페이스의 개발자 도구 65개(globdiff·cronspec·lockdiff·shlex 등)는 `proofkit <도구>` 하위명령. 각 도구의 `src/bin` 소스를 그대로 포함해 옵션·출력·종료 코드가 원래 바이너리와 같고, 원래 바이너리는 호환용으로 남는다 | 완료 (#317, #384) |

게이트(`make verify.proofkit`, 빌드된 상태에서 약 6초): 생성 입력 64,038건에서 판정이 엔진 판정과 일치(15종 중 12종), 적대적 입력 79,289건에서 패닉 없음·출력 안전·JSON 유효, 정규형 4,793건 재검사(정규형은 다시 넣어도 일치 판정이고 자기 자신이 정규형), README 콘솔 예시 24개 바이트 단위 재현, ip의 URL 파서 행은 Node.js 22 기록 4,000건(`crates/proofkit/tests/data/whatwg-host.tsv`, 생성기 `research/proofkit/whatwg-host.mjs`)과 대조. 외부 의존성 0은 번들 규칙(워크스페이스 내부 경로 의존만 허용)으로 확인한다(엔진 32개). 1단계 수치는 40,643건·55,894건·3,684건·예시 18개였다.

2단계(`scan`)가 게이트에 더한 것:

- 생성 파일 15,533개(7종)에서 모든 지적이 엔진의 지적과 같다(같은 규칙, 같은 줄). 엔진이 증명한 portable 프로파일 안의 파일에는 지적이 없다.
- 적대적 파일 42,028개에서 패닉 없음, 모든 지적에 설명이 있음, 출력은 인쇄 가능한 텍스트이고 JSON·SARIF가 유효.
- 파서를 고갈시키도록 만든 파일 299개(중첩 100만 단계, 키 한 개에 점 10만 개, 끝없는 주석 블록 등)가 1 MiB 스택에서 전부 보고로 끝난다(80개는 `not-checked`).
- 표시한 값을 넣은 `.env`·CSV·JSON·git 설정 15,000개(지적이 나온 것 14,373개)에서 어떤 지적도 그 값을 인용하지 않는다(`--show-values`를 줄 때만 값이 나온다).
- git 인덱스 리더: 실제 git 2.43이 쓴 인덱스 4종(버전 2·3·4, SHA-1·SHA-256) 282개 경로가 `git ls-files`와 같고, 분할 인덱스는 거부하며, 손상된 인덱스 48,304개에서 패닉도 부분 목록도 없다. `research/proofkit/git-index.sh`가 기록을 다시 만들고, 무시·강제 추가·부정 패턴·중첩 저장소가 섞인 실제 저장소에서 걷기 전체를 git과 대조한다.
- 통합 테스트 11개(`tests/scan.rs`): 종료 코드, git이 보는 대로 걷기, 읽지 못한 인덱스는 추측하지 않고 경고, 심볼릭 링크 미추적, `--exclude`·`--only`·`--disable`, `--as`, 값 비노출, 네 출력 형식의 지적 일치, 너무 큰 파일, 파서 고갈 파일, 옵션 범위.

3단계(`mcp`)가 게이트에 더한 것:

- 실제 바이너리를 클라이언트처럼 띄운 대화 테스트 6개(`tests/mcp.rs`): 2025 핸드셰이크와 2026 무상태 요청 모두 응답, 표준 출력에는 JSON-RPC 메시지만, 루트 밖으로 나가는 경로(절대 경로, `..`, 심볼릭 링크)는 전부 거부, 루트는 `--root` → 클라이언트가 알려 준 프로젝트 디렉터리(`CLAUDE_PROJECT_DIR`) → 시작 디렉터리 순, 디스크 파일의 값은 결과에 나오지 않고 호출자가 요청할 수도 없음, 한 번의 호출은 파일 10,000개 또는 64 MiB까지만 읽고 넘으면 `complete: false`.
- 도구 호출 41,439건(생성 입력과 적대적 인자, 그중 9,768건은 이유를 붙여 거부): 전부 도구의 출력 스키마 안의 결과로 응답하고, `check_value`의 판정·`scan_text`의 지적·`canonical_form`의 결과가 명령줄과 같다.
- README 콘솔 예시 26개.

5단계(한 바이너리)가 게이트에 더한 것:

- `tests/tools.rs`: 65개 도구 각각의 `--help`·`--version`(`proofkit <도구> 0.1.0`)·알 수 없는 옵션(종료 코드 2, `Try 'proofkit <도구> --help'.`)과 실제 호출 몇 가지(셸 단어 분리, CRC-32, 숫자 판정, glob 방언 차이, npm 범위).
- `make cli`: `proofkit <도구> --help`의 내용이 `<도구> --help`와 같고(이름만 다름), 알 수 없는 옵션에 대한 응답도 같은지 65개 전부 대조.
- `tests/mcp.rs`: devfacts 도구가 `--root`와 클라이언트가 알려 준 프로젝트 디렉터리를 proofkit 도구와 똑같이 따르는지.

MCP 서버가 만질 수 있는 범위는 일부러 좁다. 파일을 읽는 도구는 `scan_files` 하나이고 루트 아래만 읽는다. 쓰기·프로그램 실행·네트워크 접속은 없다. `.env`·CSV·JSON 파일의 값은 `scan_files` 결과에 절대 나오지 않는다(명령줄의 `--show-values`에 해당하는 인자가 없다).

게이트 밖 기록: SARIF 출력 5종(데모, 실제 패키지, 적대적 파일, 대형, 빈 결과)이 OASIS SARIF 2.1.0 스키마를 통과한다(`research/proofkit/sarif-validate.py`). PyPI·npm·crates.io에 공개된 패키지 117개를 풀어 돌린 결과는 해당 종류 파일 2,789개에 16초, 기본 기준(medium 이상)에서 Dockerfile 0/98, TOML 0/469, Terraform 0/5, JSON 3/1,964(2^53 초과 정수 2건, 짝 없는 서러게이트 1건, 모두 실제로 있는 것), `.env` 3/7과 git 설정 1/5(모두 bat·environs의 시험용 파일), CSV 45/237(대부분 csvkit·agate·bat·papaparse가 일부러 깨뜨려 둔 시험 파일, 나머지는 Latin-1 데이터와 줄바꿈 혼용)이다. 실제 파일에서 `not-checked`는 한 건도 나오지 않았다.

scan의 원칙은 "비교하지 못한 것을 깨끗하다고 보이게 두지 않는다"이다. 엔진이 받아들이지 못하는 파일(너무 깊은 중첩, UTF-8이 아닌 텍스트, 4 MiB를 넘는 설정 파일)은 medium `<종류>/not-checked`로 보고하고, 건너뛴 파일은 모든 출력 형식에 남기며, `.gitignore`에 줄을 더해도 커밋된 파일은 검사에서 빠지지 않는다(git 인덱스를 직접 읽는다). `.env`·CSV·JSON의 값과 git 설정 URL의 비밀번호는 보고서에 나오지 않는다.

scan을 만들며 드러난 엔진 쪽 빈틈 다섯 가지(proofkit 쪽에서는 한도를 두어 `not-checked`로 보고하고, 엔진 수정은 엔진 빈틈 스레드로 넘김): tomlguard는 점으로 이은 키가 10만 개쯤이면 재귀로 스택이 넘친다. dotenv-canon은 `${...}` 중첩에서 시간과 메모리가 제곱으로 늘고, 주석 줄이 연속되면 줄마다 한 번씩 재귀한다(`get_statement_start`, Go 원본의 재귀를 그대로 옮긴 부분; 1 MiB 스택에서 약 3만 줄). gitconfig는 `insteadOf` 항목 검사가 제곱 시간이다. csvguard는 리더 8개의 표를 모두 메모리에 두어 짧은 칸으로 채운 파일에서 입력 1바이트당 약 400바이트를 쓴다.

proofkit은 엔진을 `version = "=0.1.0"`으로 정확히 고정한다. README 예시와 판정 대조가 엔진 출력과 바이트 단위로 묶여 있고, `make publish-check`의 dry run이 crates.io에 이미 있는 같은 이름의 다른 크레이트(예: `shlex` 0.1.1)로 해석되는 것을 막기 위해서다. 엔진의 `version`을 올리면 `crates/proofkit/Cargo.toml`의 해당 줄도 같이 올려야 워크스페이스가 풀린다.

Node 대조에서 드러난 표준 판본 차이(urlguard README에 이미 적혀 있던 것 하나, 새로 본 것 하나): ASCII 도메인의 잘못된 `xn--` 라벨은 2026년 URL 표준에서 소문자화만 하고 통과시키지만 Node 22는 거부한다(72건). 비ASCII 도메인에서 ASCII로만 풀리는 `xn--` 라벨은 UTS #46 현행 규칙으로는 오류인데 Node 22는 받아들인다(1건). 두 경우 모두 ip 검사의 해당 행에 문구로 표시하고, 주소 판정에는 영향이 없다.

묶는 과정에서 드러난 엔진 쪽 빈틈 세 가지는 PR #113에서 고쳐졌다: verdiff의 Go 판정이 `v1.2.3`과 `1.2.3`을 같은 태그로 보고(proofkit 어댑터의 보정 코드는 삭제), `1.2.3-post.1`·`-rev1`·`-r1`처럼 SemVer는 프리릴리스로, PEP 440은 post 릴리스로 읽는 표기를 모두 잡으며, spdx에는 표기용 중위 정규형 `spdx::infix`가 생겼다.

## 난제 공략: 이름난 미해결 문제 (2026-12-10)

넷 다 풀리지 않았다. 아래는 그 과정에서 남은, 다시 확인할 수 있는 부분 결과다.

| 크레이트 | 한 줄 정의 | 결과 | 상태 |
|---|---|---|---|
| ramsey | 램지 그래프 검증기 + RUP 반박을 남기는 한 정점 확장 + 다정점 재확장 + 정규 표지 + 대칭 램지 CNF + DRAT 검사기 | 43 ≤ R(5,5) ≤ 46 개선 없음. 656개 (5,5,42) 확장 불가 인증, 3정점 교체 폐포(39정점 부분그래프 377만 개) 새 그래프 0, (5,5,43)의 소수 차수 자기동형 65가지 순환 유형 중 42가지 배제(p ≥ 11 전부) | main (PR #206·#377·#395), [RESULTS](research/ramsey/RESULTS.md) |
| srscert | 콜라츠: 재작성 시스템 종료성 증명서 검사기 + 잔여류 명제의 정확 판정기 | 콜라츠 추측은 그대로. Yolcu–Aaronson–Heule 표 1을 11/11 재현, 잔여류 정리 45건을 Lean 4로 검증(mod 16·32는 논문에 없는 것). $500 추측 4개는 900초씩 시도해 첫 단계도 못 찾음 | main (PR #188·#401), [RESULTS](research/collatz/RESULTS.md) |
| unitdist | 평면 색칠 문제: 단위거리 그래프 검사기 | 새 기록 없음. 449정점 그래프 G449가 4색으로 안 칠해진다는 것을 저자 도구와 겹치지 않는 도구로 재검증 | main (PR #278·#394), [RESULTS](research/hadwiger-nelson/RESULTS.md) |
| (크레이트 없음) | P vs NP: 시도 기록 | 증명 없음. 4·5입력 대칭함수 28종의 최소 회로 크기 증명서와 3.5n 하한 기법의 한계 분석이 남음 | main (PR #341), [README](research/pvsnp/README.md) |
