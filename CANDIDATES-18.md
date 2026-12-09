# CANDIDATES-18 — Phase 0 18차 (path normalization) · 발굴 광맥 종료

2026-12-09. **생존 0.** 근거는 `research/round18/`. 이 라운드는 "크리스프 3자 stdlib 오라클" 발굴 광맥의 종료를 확인한다.

---

## 탈락 — path normalization (`filepath.Clean` 3자 차분)

### 레드팀 결과
Go `path.Clean`(1.24) / Python `posixpath.normpath`(3.13) / Node `path.posix.normalize`(v22)를 19개 케이스로 3자 차분. **보안 핵심 케이스 전원 수렴.**

- 위험한 `..`-above-root 계열이 세 파서 모두 동일:
  - `a/../../b` → `../b`, `/a/../..` → `/`, `a/b/c/../../../../d` → `../d`, `foo/bar/../../../baz` → `../baz`
  - `a/b/../c` → `a/c`, `/../a` → `/a`, `a/..` → `.`, `a/b/../../..` → `..`
- 불일치는 2건뿐, 둘 다 문서화·무해:
  - `//a//b` → Python만 선행 `//` 보존(`//a/b`, POSIX implementation-defined), Go·Node `/a/b`.
  - `a/b/` → Node만 후행 슬래시 보존(`a/b/`), Go·Python `a/b`.

### 탈락 근거 (4기준)
1. 기존 SOTA 빈틈 없음: 세 stdlib가 보안 케이스에서 이미 일치. 악용 가능한 파서 혼동 간극 없음.
2. 선행-`//`/후행-`/` 차이는 보안 비핵심이고 POSIX가 허용. pathguard는 이미 합의된 동작의 재구현에 불과.
3. 난제→도구 직결성 약함.
4. (수요는 있으나 1·2로 이미 탈락.)

→ **생존 없음.** path traversal 정규화는 (이 세 stdlib 기준) 불일치 해저드가 아니라는 **유용한 음성 결과**로 기록.

---

## 발굴 단계 종료 선언
- 라운드 6~17의 "크리스프 3자 stdlib 오라클 + 파서 불일치 → 보안 우회" 광맥은 JSON(17차)에서 사실상 정점에 도달했고, 18차에서 바닥 확인.
- 남은 HTTP 씨앗(Range/If-Range, Accept q-value, chunked Transfer-Encoding)은 독립 stdlib 오라클이 1개뿐이라 차분 강도가 약함 → 발굴 가치 하락.
- **방침 전환**: 추가 발굴은 3개 이상 독립 오라클이 확보되는 크리스프 타깃이 나타날 때만 1회성으로. 비중은 (a) 생존 후보 구현 완주, (b) 보안 패리티 스위트의 단일 `httpguard` 메타 크레이트 통합으로 이동.
- 이 스레드에서 미할당 후보 2개(qsguard 16차·jsonguard 17차)를 직접 구현 완료(crates/, make verify 통과). 나머지 스위트는 각 `-core` 스레드가 담당.
