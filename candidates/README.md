# candidates/: 발굴 라운드별 후보 보고서

Phase 0부터 발굴 라운드마다 낸 후보 보고서를 모은 폴더다. 구현 현황은 루트의
[`PROGRESS.md`](../PROGRESS.md), 남은 빈틈은 [`GAPS.md`](../GAPS.md)에 있다.

- `CANDIDATES.md`: Phase 0 최종 후보 4선 (1차)
- `CANDIDATES-<N>.md`: N차 발굴 라운드
- `CANDIDATES-NONDEV.md`, `CANDIDATES-NONDEV-<N>.md`: 비개발자용 제품 후보 (N회차)
- [`CANDIDATES-NONDEV-INDEX.md`](CANDIDATES-NONDEV-INDEX.md): 비개발자용 작업 79개와 작업별 상태

## 새 후보 문서는 이 폴더에 만든다

- 새 보고서는 저장소 루트가 아니라 여기에 `candidates/CANDIDATES-<N>.md`로 만든다.
  번호는 쓰기 직전에 `ls candidates`로 가장 큰 번호를 확인하고 그다음을 쓴다.
- `candidates/` 밖에 `CANDIDATES*.md`가 있으면 `make layout`(`make verify`에 포함)이 실패한다.
  이미 만들었다면 `git mv CANDIDATES-<N>.md candidates/`로 옮긴다.
- 문서 안의 상대 링크는 이 폴더 기준이다: `../research/<이름>/`, `../crates/<이름>/`.
- 다른 문서에서 가리킬 때는 `candidates/CANDIDATES-<N>.md` 경로로 쓴다
  (`crates/<이름>/README.md` 안에서는 `../../candidates/CANDIDATES-<N>.md`).
