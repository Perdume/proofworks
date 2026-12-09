# CANDIDATES-23 — Phase 0 23차 발굴 (컨테이너 이미지 레퍼런스 파싱) + 구현

2026-12-09. 생존 1개: imgref(①). 발굴과 동시에 이 스레드에서 크레이트 구현 완료(crates/imgref, make verify 통과). 근거는 `research/round23/`.

입력-값 파싱 툴킷(값→타입)과 보안 파서 스위트(HTTP 레이어)에 이어, **공급망 레이어**로 이동했다. 모든 CI·k8s admission controller·SBOM/스캐너·레지스트리 클라이언트가 `nginx`·`ghcr.io/o/r:1.2@sha256:…` 같은 이미지 레퍼런스를 파싱하는데, 3대 레퍼런스 구현이 **서로 다르게** 정규화한다. "우리가 실제로 pull/scan/sign한 이미지가 무엇인가"의 불일치를 겨냥한다.

---

## ① imgref — 무의존 이미지 레퍼런스 정규화기 + 3자 불일치 탐지기

### 1. 한 줄 정의 및 난제-도구 결합 구조
컨테이너 이미지 레퍼런스를 **distribution/reference 정규형**(`docker.io`·암묵 `library/`·기본 `:latest`)으로 파싱하는 무의존 정규화기와, "distribution·containerd·go-containerregistry가 같은 레퍼런스를 다르게 해석한다"를 잡는 3자 불일치 탐지기. 난제(세 레퍼런스 구현의 동치/불일치 판정)가 곧 도구 가치(레지스트리 인증·미러 매칭·이미지 dedup·서명 검증이 도메인 문자열/태그 처리 차이로 어긋나는 것을 차단).

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **세 레퍼런스 구현(실제 Go 라이브러리를 오라클로 실측)**: `github.com/distribution/reference` v0.6.0(OCI 사실상 표준, docker CLI·레지스트리), `github.com/containerd/containerd/reference/docker` v1.7.36(containerd/CRI), `github.com/google/go-containerregistry/pkg/name` v0.22.1(crane·ko·kaniko·buildpacks).
- **DockerHubRegistry** (`docker.io` vs `index.docker.io`): 모든 Docker Hub 레퍼런스에서 distribution/containerd는 `docker.io`, go-containerregistry는 `index.docker.io`를 방출. `nginx` → `docker.io/library/nginx:latest` vs `index.docker.io/library/nginx:latest`. 인증 설정 조회·미러 매칭·dedup이 도메인 **문자열**로 키잉되면 어긋난다.
- **TagAndDigest** (태그+다이제스트 공존): `nginx:1.25@sha256:<64>` → distribution은 `:1.25` 유지, **containerd·go-containerregistry는 태그를 버림**. "같은 이미지?" 문자열 비교와 태그 기반 정책이 갈린다.
- **UppercaseRegistry** (점 없는 대문자 첫 컴포넌트): `MyReg/nginx`·`UPPER/nginx` → distribution/containerd는 첫 컴포넌트를 **레지스트리 호스트**로 수용(경로 컴포넌트는 소문자여야 하므로 파서가 호스트로 폴백), **go-containerregistry는 거부**. (점이 있으면 `CAPS.EXAMPLE.COM/img`는 셋 다 수용.)
- **ImpliedRegistry 풋건**(파서는 일치하나 잠복 오구성): `company/app`(점 없는 소문자 첫 컴포넌트)는 조용히 `docker.io/company/app`가 되지 사설 레지스트리가 아니다. 셋 다 Docker Hub로 해석 → 위험은 파서 분기가 아니라 작성자 의도. imgref는 이를 별도 어드바이저리로 표시.
- **go-containerregistry 과관대**(distribution/containerd 거부, gcr 수용): `a..b/nginx`·`/nginx`(→`//`)·`nginx/`·`reg.io/a//b`·`reg.io:5000:6000/x`·`a-/img`·`-a/img`. crane/ko/kaniko는 받지만 레지스트리/docker CLI는 거부 → 빌드 vs 런타임 분기.
- 수렴 확인: 점 있는 레지스트리 + 단일 태그/다이제스트는 셋 다 동일(`quay.io/...`·`ghcr.io/owner/repo:main`·`registry.k8s.io/pause:3.9`·`sub.reg.io:5000/a/b/nginx:tag`). 52행 중 21행 불일치만 플래그.
- 6일 루프 적합: 3개 레퍼런스가 정밀 오라클(go get으로 실측). 수요 5년+ 확실(모든 컨테이너 파이프라인). AI 불필요.
- **정직한 스코프**: distribution을 유일 정규 오라클로 채택. no_std + 3자 불일치 탐지가 차별점. 보편 불변식: distribution이 **수용하는** 레퍼런스에 대해 `is_divergent` ⟺ (containerd 또는 go-containerregistry의 정규형 ≠ distribution).

### 3. Micro-PoC 실측 결과 (research/round23/img/)
- 오라클: distribution `ParseNormalizedNamed`+`TagNameOnly`, containerd `ParseDockerRef`, go-containerregistry `ParseReference().Name()`. 52개 입력. `golden.tsv`에 3자 출력 스냅샷.
- 불일치 3클래스(DockerHubRegistry·TagAndDigest·UppercaseRegistry) + 풋건(ImpliedRegistry) + gcr 과관대 7케이스. 21/52 불일치, 16/52 거부, 15 수렴.
- `make verify.imgref`: normalize가 52행 전부 distribution와 일치, is_divergent가 containerd/gcr와 일치. 강건성 20만 무패닉 + 정규형 멱등 + 불일치 판정 불변.
- 병목: `splitDockerDomain` 호스트 판정(점/콜론/localhost/대문자), `library/` 접두사, 태그 vs 다이제스트 vs 포트 콜론 구분, 다이제스트 알고리즘·길이 검증.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. 정규화: 52행 전부 distribution 정규형과 문자열 일치 + distribution 거부분 전수 거부. ✓
3. 불일치 탐지: 4클래스 검증, 수렴 케이스 무플래그, is_divergent ⟺ (containerd∨gcr ≠ distribution). ✓
4. 강건성: 랜덤 20만 무패닉 + 정규형 멱등(재파싱 동일) + 불일치 판정 정규화 불변. ✓
5. verify-full: go 존재 시 `gen.go`로 golden.tsv 재캡처(오라클 드리프트 감지).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
`splitDockerDomain` 분기(호스트 vs 경로 첫 컴포넌트)와 distribution 문법(경로 컴포넌트 분리자 `._-`, 도메인 라벨, 태그 128자, 다이제스트 알고리즘·길이)별 3자 차분 → 최소 재현 → 규칙 수정 → golden 회귀 + 수렴 회귀 재검. 대문자-호스트 폴백과 태그-다이제스트 상호작용, gcr 과관대 경계가 토큰을 가장 많이 먹는다. 종료: 수렴 0 회귀 + 불변식 유지 + golden 전행 일치.

---

## 발굴 광맥 이동 메모
- 입력-값 파싱(값→타입) 광맥은 22차 pctguard로 완결(정수·실수·hex·percent·JSON·쿼리 6종). 프리미티브/디코딩 타깃 소진.
- 23차는 코디네이터가 지정한 **미소유 시드**(컨테이너 이미지 레퍼런스) 중 첫 타깃. 오라클은 "3개 stdlib 파서"가 아니라 **3개 레퍼런스 구현**(distribution·containerd·go-containerregistry)이며, 레드팀 기준(초 단위 제3자 검증·실수요·AI 불필요)을 모두 통과.
- 남은 미소유 시드: CODEOWNERS 매칭(GitHub vs GitLab), 버전 범위 번역(npm/cargo/pip/maven), .editorconfig 해석. glob·보안 스위트는 소유됨(중복 회피).
