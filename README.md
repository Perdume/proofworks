# proofworks

검증 가능한 난제 결과를 핵심 엔진으로 삼는 무의존성 도구 모음 (Phase 0: 후보 발굴 중).

## 저장소 구조

- `Cargo.toml` — 루트 Cargo 워크스페이스 (`members = ["crates/*"]`, 새 crate는 폴더만 만들면 자동 합류)
- `Makefile` — 루트 게이트. `make verify`는 각 crate의 `crates/<이름>/Makefile`의 `verify`를 이름 순으로 실행하고, 그 전에 `scripts/hygiene.sh`로 외부 의존성 0을 확인한다. `make verify-full`, `make verify.<이름>`, `make list`도 있다.
- `crates/<후보이름>/` — 후보별 라이브러리·바이너리
- `research/<후보이름>/` — 프로브, 탐색기, 퍼저 스크립트
- `CANDIDATES.md` 등 공용 문서는 루트

## crate가 게이트에 참여하는 방법

`crates/<이름>/Makefile`에 `verify`(4 vCPU 60초 이내)와 `verify-full` 타깃을 둔다. 두 타깃은 crate 폴더 안에서 실행된다. no_std, `forbid(unsafe_code)`, wasm32 빌드 같은 crate별 규칙은 각 crate의 `verify`가 검사한다.

## 브랜치 규칙

작업 단위별 `claude/<후보이름>-<작업>` 브랜치에서 작업하고 `main`으로 PR을 연다.
