# proofworks — 발굴 종합 현황 (Phase 0 roundup)

마지막 갱신: 2026-12-09. 이 문서는 지금까지의 발굴 라운드(CANDIDATES-*.md)와 구현 상태를 한눈에 모은다.

## 생존 후보 전체 (라운드별)

| 라운드 | 크레이트 | 한 줄 정의 | 핵심 오라클 | 구현 상태 |
|---|---|---|---|---|
| 1 | covarr, medianet, sortnet, tarsync | 초기 수치/네트워크/정렬망/동기화 커널 | 자체 검증기 | 구현됨 (crates/) |
| 2 | ignorespec | git과 일치하는 gitignore 매처 + 적합성 스펙 | `git check-ignore` 2.56.1/2.43.0 | 구현됨 (crates/ignorespec, FINDINGS 14건) |
| 2 | cronspec | cronie 기준 cron 적합성 + 엔진 | cronie 소스 | 구현됨 |
| 2 | patchguard | 모호하면 거부하는 unified diff 적용기 | GNU patch/git apply | 구현됨 (PR #16) |
| 2 | dotenv-canon | 이식성 있는 .env 로더 | 6종 구현 차분 | 구현됨 |
| 3 | fastdate | Joffe 2025 64비트 날짜 알고리즘 증명 + RFC3339 커널 | 전범위 차분 | 구현됨 |
| 3 | floatproof | serde_json 실수 포맷(Żmij) 증명 | ryu 차분 | (요청) |
| 4 | hclguard | Terraform(hashicorp/hcl v2) 호환 HCL 파서 + 스캐너 안전성 | hcl v2 | 요청됨 |
| 4 | k8squantity | apimachinery 일치 Quantity 엔진 (+ C ABI/WASM, 린터) | apimachinery v0.37.3 | 구현됨 (crates/k8squantity, 오라클 152,072건 0 불일치, FINDINGS 10건) |
| 5 | dockerguard | buildkit 호환 Dockerfile 파서 + 스캐너 안전성 | buildkit v0.35.1 파서·dockerfile2llb, docker run | 구현됨 (crates/dockerguard, 차분 14만 건+공식 이미지 1,078개 0 불일치) |
| 5 | gitconfig | git과 일치하는 git-config 파서·라이터 | `git config` | 요청됨 |
| 6 | urlguard | WHATWG 일치 URL 호스트 추출기 (SSRF) | WPT urltestdata | 요청됨 |
| 7 | mimeguard | WHATWG 일치 Content-Type 파서 (charset/XSS) | WPT mime-types | 요청됨 |
| 8 | dataurlguard | WHATWG 일치 data: URL 파서 (CSP/XSS) | WPT data-urls | 요청됨 |
| 9 | ipresolve | OS connect()(glibc) 일치 IP 정규화기 (SSRF) | glibc inet_aton/gai | 요청됨 |
| 10 | idnaguard | UTS-46(브라우저) 일치 IDNA 처리기 (호모글리프) | Unicode IdnaTestV2 | 요청됨 |
| 11 | tomlguard | TOML 1.0 스펙 정확 파서 + 적합성 린터 | TOML 1.0 스펙 | 요청됨 |
| 12 | csvguard | RFC 4180 축자 보존 CSV 리더 + 불일치 린터 | RFC 4180 | 요청됨 |
| 13 | b64strict | RFC 4648 정규형 전용 base64 코덱(전단사 전수 검증) + 실제 디코더 25종 모델·lint·가변성 측정 | CPython·Go·Node·JDK·Ruby·PHP·Perl 실제 런타임 61만 문자열 기록 | 구현됨 (crates/b64strict, FINDINGS 10건) |

## 보안 파서 패리티 스위트

6~10라운드의 다섯 후보는 하나의 테마로 묶인다: **"레이어마다 파서가 같은 입력을 다르게 본다"** → 그 불일치가 보안 우회가 된다.

| 후보 | 레이어 | 공격 클래스 | 대표 증거 |
|---|---|---|---|
| urlguard | 브라우저 URL 호스트 | SSRF 허용목록 우회 | `evil.com\@127.0.0.1` → Python 127.0.0.1 / 브라우저 evil.com |
| ipresolve | OS 소켓/리졸버 | SSRF (connect 다이얼) | `0177.0.0.1` → glibc 127.0.0.1 / Python·Go 거부 |
| idnaguard | 도메인 IDNA | 호모글리프·허용목록 | `faß.de` → 브라우저 xn--fa-hia.de / Python fass.de |
| mimeguard | Content-Type 헤더 | charset 혼동 XSS | `text/html;test;charset=gbk` → 브라우저 gbk / Go None |
| dataurlguard | data: URL | CSP/XSS 우회 | `data:; base64,WA` → 브라우저 "X" / Python "WA" |

이들을 한 크레이트군(공용 오라클 하네스 공유, 각각 독립 크레이트)으로 묶으면 "브라우저가 실제로 하는 파싱 vs 백엔드가 검증에 쓰는 파싱"의 전 레이어를 커버하는 무의존 보안 검증 툴킷이 된다.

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

## 발굴 성숙도 메모

4~12라운드에서 개발자 실무 포맷·보안 파서를 집중 발굴해 11개 후보가 생존했다. 깨끗한 ground-truth 오라클 + 미해결 + 비중복 조건을 모두 만족하는 벤은 점차 얇아지는 중이며(쿠키·멀티파트는 오라클 확보가 과제, 구조화 필드·JSON·TOML 코어는 상당 부분 해결), 앞으로는 (1) 남은 깨끗한 오라클 타깃 발굴과 (2) 구현 스레드 지원·통합을 병행한다.
