# CANDIDATES-4 — Phase 0 4차 발굴 (개발자 실무 도구 중심)

2026-12-09. 사용자 지시 "개발쪽으로도 도움이 됐으면 좋겠네"에 맞춰 이번 라운드는 **개발자가 매일 쓰는 설정/IaC 포맷의 파서 불일치**를 겨냥했다. 실측 근거는 `research/round4/`에 있다.

레드팀 통과 후 **생존 2개**(hclguard, k8squantity), **예비 1개**(yamldiff). 난제-도구 결합 구조와 자동 판정 게이트를 아래에 명시한다.

---

## ① hclguard — Terraform 호환 무의존 HCL 파서 + 스캐너 안전성 린터

### 1. 한 줄 정의 및 난제-도구 결합 구조
hashicorp/hcl v2(= Terraform이 실제로 쓰는 파서)의 **어휘·수용 집합을 형식적으로 명세하고 그와 비트 단위로 일치**하는 무의존 Rust HCL 렉서/파서. 그 위에 "이 .tf 파일이 스캐너에서 다르게(혹은 아예 안) 파싱될 위험"을 잡아내는 린터를 올린다. 난제(두 파서의 수용 집합 동치 증명)가 곧 도구의 경쟁력(스캐너 우회 탐지)이 된다.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **실제 보안 우회를 재현했다.** Checkov 3.4.14(내부 파서 bc-python-hcl2 0.4.5)에 공개 S3 버킷 + 0.0.0.0/0 SSH가 든 `main.tf`는 **위반 12건·종료코드 1**을 낸다. 거기에 **유효한 Terraform 한 줄**(`locals { retry_ms = 1e3 }` 또는 빈 heredoc `<<EOT\nEOT`)만 추가하면 Checkov는 파일 전체를 못 읽어 **위반 0건·resource_count 0·종료코드 0**이 된다. JSON 요약의 `parsing_errors`는 0으로 표시되어 CI가 조용히 통과한다. 공격자·실수 양쪽에서 트리거되는 전형적 parser-desync 우회.
- bc-python-hcl2는 과학적 표기 수(`1e3`,`1E-2`), 빈 heredoc 등 **Terraform이 받는 유효 HCL을 거부**한다(단일 구문 테스트로 격리 확인). python-hcl2 8.2.0은 strip-marker 템플릿 `"${~ "x" ~}"`도 거부.
- Rust 측 최대 크레이트 hcl-rs 0.20.2(최근 다운로드 263만, 역의존 94)도 **빈 non-indented heredoc 종결 버그**가 있다: `<<EOT\nEOT` 뒤 속성을 본문으로 빨아들인다(3010개 속성 중 실버그 1종). 즉 "Terraform과 정확히 같은 수용 집합"을 가진 무의존 크레이트가 아직 없다.
- AI 없이 5년+ 수요: Terraform/OpenTofu는 사라지지 않고, IaC 보안 스캐너(Checkov, tfsec, trivy, KICS)는 전부 비-Go 파서를 쓰거나 자체 파서를 쓴다. "스캔이 유효한데 조용히 비는" 문제는 공급망·컴플라이언스 직결.

### 3. Micro-PoC 실측 결과 (research/round4/hcl/LOG.txt)
- 수용 집합 vs Terraform(1500 docs): hcl-rs 오수용 1·오거부 0(거의 완벽), python-hcl2 오수용 120·오거부 65, bc-python-hcl2 오수용 111·오거부 113.
- 단일 구문: Terraform O / Checkov-파서 X = `1e3`, `1E-2`, `<<EOT\nEOT`.
- 엔드투엔드 Checkov: base 12 fail/exit 1 → exp 0 fail/exit 0 (한 줄 추가).
- 병목: heredoc 종결 규칙(`line_ending + space0 + delim + not(id_continue)`)과 빈 본문 처리, 수 리터럴(지수/밑줄/0x) 어휘.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: `cargo tree -e normal -p hclguard` 1줄, no_std, `forbid(unsafe_code)`, wasm32 빌드.
2. 수용 집합 차분: 저장소에 체크인한 `research/round4/hcl` 코퍼스 1500 docs + 회귀 코퍼스에서 **hclguard accept/reject == 기대 오라클 라벨 100%** (라벨은 apimachinery가 아니라 hashicorp/hcl v2 스냅샷으로 생성, 결과만 체크인).
3. 평가값 일치: 리터럴/템플릿/heredoc/컬렉션 평가 결과가 오라클 JSON과 정규화 후 완전 일치.
4. heredoc 종결 퍼즈: `<<X\n...X` 변형(빈 본문·prefix 공유 종결자·indented) 10k개 무불일치.
5. verify-full: 수/문자열 이스케이프/유니코드 스케일업 코퍼스.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
어휘·문법 규칙을 하나씩 켜가며 (a) 차분 코퍼스 생성 → (b) 불일치 최소 재현 축소(delta-debug) → (c) 규칙 수정 → (d) 전 코퍼스 재검. heredoc·수 리터럴·템플릿 strip marker 세 축이 토큰을 가장 많이 먹는다. 종료 조건: 1500+회귀+퍼즈 전부 0 불일치, Checkov 우회 재현 테스트가 "hclguard가 먼저 경고"로 통과.

---

## ② k8squantity — apimachinery와 일치하는 무의존 Quantity 엔진

### 1. 한 줄 정의 및 난제-도구 결합 구조
Kubernetes `resource.Quantity`의 파싱·정규화(canonical String)·비교를, **API 서버가 쓰는 apimachinery inf.Dec 정확 산술과 비트 단위로 일치**하게 구현한 무의존 Rust+WASM 크레이트. 난제(정확 산술·접미사 정규화 동치)가 곧 도구 가치(비-Go 생태계에서 올바른 수량 계산).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **현실 입력에서 기존 클라이언트가 틀린다.** apimachinery가 전부 받는 유효 수량 1336개에서 `@kubernetes/client-node`는 **320개를 거부**(`0.05G`, `0.05Gi` 같은 소수 SI)하고 밀리값 7개에서 부동소수 오차(`1.05m`→0.0010500000000000002, 정확값 0.00105).
- **랜덤 2081개에서 세 비-Go 클라이언트 전부 apimachinery와 양방향 불일치**: Python 오수용 122·오거부 27, JS 오수용 30·오거부 612, Rust kube_quantity 0.9 오수용 19·오거부 155. 즉 **apimachinery와 정확히 일치하는 비-Go 구현이 없다.**
- 문법이 작고 apimachinery에 완전 명세돼 있어 6일 루프로 전수에 가깝게 닫을 수 있다. K8s 생태계 수요는 5년+ 확실, AI 불필요.

### 3. Micro-PoC 실측 결과 (research/round4/k8squantity/LOG.txt)
- 오라클: apimachinery v0.37.3. 현실 코퍼스에서 python·rust는 0 불일치, JS는 320 오거부 + 7 값오차.
- 랜덤 코퍼스에서 세 클라이언트 모두 양방향 불일치(위 수치).
- 병목: 소수 SI(k/M/G…)와 2진 SI(Ki/Mi…) 혼합, 밀리/마이크로/나노의 정확 10진 산술, canonical suffix 선택 규칙.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: 무의존 1줄, no_std(+alloc), `forbid(unsafe_code)`, wasm32 빌드.
2. 파싱/정규화 차분: 체크인한 코퍼스(현실 1336 + 랜덤 2081)에서 apimachinery 라벨과 accept/reject/canonical-String 100% 일치.
3. 비교 일관성: `a<=b` 전순서가 apimachinery `Cmp`와 일치(쌍 10k).
4. 왕복: parse→String→parse 고정점, canonical 형태 안정.
5. verify-full: 지수·접미사 경계값 전수 스케일업 + 큰 정수(inf.Dec) 범위.

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
접미사군(소수 SI·2진 SI·지수)별로 (a) 경계 코퍼스 생성 → (b) apimachinery와 차분 → (c) 정확 10진 산술/정규화 규칙 수정 → (d) 비교·왕복 불변식 재검. 밀리 정확 산술과 canonical suffix 선택이 토큰을 가장 많이 먹는다. 종료: 전 코퍼스 0 불일치 + 비교·왕복 불변식 통과.

---

## 예비 — yamldiff (YAML 모호성 린터)

세 주요 엔진(pyyaml 6, go yaml.v2, go yaml.v3) 간 **같은 YAML이 다른 데이터로 파싱되는 지점**을 잡아내는 무의존 린터. 33개 프로브 중 23개가 3-way 불일치: 중복 키(pyyaml·v2 last-wins vs v3 에러), Norway 불리언(on/off/yes/no → 1.1은 bool, 1.2는 문자열), 8진수 `0o17`, 날짜 타임스탬프 강제, 머지 키 `<<` 반복, 앵커 재정의. 개발 실무 가치는 분명하나(설정/매니페스트 이식성·정책 우회 탐지), **"미해결 난제" 축이 유명 문제라 약하고** 강한 무의존 Rust YAML 파서(saphyr/yaml-rust2)가 이미 존재한다. 따라서 이번 라운드는 **예비**로 문서화하고, 검증 축을 "알려진 발산 클래스 100% 탐지 코퍼스"로 좁혀 다음 라운드에서 재평가한다. 근거: `research/round4/yaml/LOG.txt`.

---

## 탈락 / 재검토

- **(기존 탈락 번복) k8squantity**: 3차까지의 예비 판단은 현실 코퍼스만 봤을 때 python·rust가 일치해 약해 보였으나, 랜덤 코퍼스에서 세 클라이언트 전부 apimachinery와 발산함을 확인해 **생존②로 승격**.

## 구현 계획

| 크레이트 | 폴더 | 브랜치 | 출발 자산 |
|---|---|---|---|
| hclguard | `crates/hclguard/` | `claude/hclguard-core` | research/round4/hcl 코퍼스·오라클, hashicorp/hcl v2 어휘 명세 |
| k8squantity | `crates/k8squantity/` | `claude/k8squantity-core` | research/round4/k8squantity 코퍼스·apimachinery 오라클 |

## 5라운드 씨앗
- Dockerfile: buildkit(Go) vs hadolint/dockerfile-parse 파서 차분 + 무의존 안전 파서.
- `.netrc`/`.gitconfig`(gcfg)/`.editorconfig` 파서 이식성.
- GitHub Flavored Markdown 헤딩 앵커 생성 규칙(`gh api markdown` 오라클) + 무의존 앵커라이저.
- JSON Pointer/JSON Patch(RFC 6901/6902) 경계 케이스 적합성 스위트.
