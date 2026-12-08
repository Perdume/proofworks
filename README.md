# proofworks

검증 가능한 난제 결과를 핵심 엔진으로 삼는 무의존성 도구 모음 (Phase 0: 후보 발굴 중).

## 저장소 구조

- `Cargo.toml` — 루트 Cargo 워크스페이스 (첫 crate가 들어올 때 추가, `members = ["crates/*"]`)
- `crates/<후보이름>/` — 후보별 라이브러리·바이너리
- `research/<후보이름>/` — 프로브, 탐색기, 퍼저 스크립트
- `CANDIDATES.md` 등 공용 문서는 루트

## 브랜치 규칙

작업 단위별 `claude/<후보이름>-<작업>` 브랜치에서 작업하고 `main`으로 PR을 연다.
