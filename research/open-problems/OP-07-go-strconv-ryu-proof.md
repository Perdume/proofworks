# OP-07. Go `strconv` 실수 변환(uscale)의 독립 인증서 (최단 출력 + 파싱)

- 크레이트: `floatproof` · 브랜치: `claude/floatproof-go-uscale` · 공통 규칙: [`_common.md`](_common.md)
- 같은 방법의 선례: `crates/floatproof/PROOF.md`(zmij 1.0.23 인증서)
- **우선순위 낮음 (2026-12-09 재조정).** 처음 브리프는 Go의 Ryū 변형(`ryuFtoaShortest`)을 대상으로 했지만, Go 개발 트리는 이미
  Russ Cox의 새 알고리즘으로 바뀌었고 저자의 증명이 공개돼 있다. 아래처럼 "독립 재확인"으로 범위를 바꿨다.

## 1. 문제와 근거

- Go 개발 트리의 `src/internal/strconv/uscale.go`는 "빠른 비반올림 스케일링"(`uscale(x, e, p) = unround(x * 2^e * 10^p)`) 하나로
  최단 출력(`shortFloat`), 고정 자릿수 출력(`fixedWidthFloat`), 파싱(`parseFloat64`, `parseFloat32`)을 모두 한다
  ([글](https://research.swtch.com/fp), 2026-01).
- 저자의 [증명](https://research.swtch.com/fp-proof)은 손 증명(보조정리 1~8)과, 남은 경우를 Ivy(임의 정밀도 계산기) 프로그램으로
  10의 거듭제곱마다 검사하는 계산으로 되어 있다. 증명 보조기(Lean 등) 형식화는 아니고, **Go 소스 코드 자체가 아니라 글의
  알고리즘에 대한 증명**이다.
- 같은 알고리즘이 Zig 표준 라이브러리에도 들어갔다(Codeberg ziglang/zig PR #37793, 2026-12-02 병합, f16~f128, 근거는 f16·f32 전수와
  나머지 퍼즈).
- 이 스레드의 가치: 실제 Go 코드에 대한 **독립적인 두 번째 확인**과, floatproof의 첫 **파싱 방향** 인증서. 새 기록이라기보다 검증
  인프라의 확장이므로 다른 OP보다 뒤에 둔다.

## 2. 할 일

1. **대상 고정.** uscale이 처음 들어간 Go 릴리스와 커밋을 확인해 적는다(릴리스 노트·`git log`). 그 릴리스 툴체인을 받아 쓴다
   (`go install golang.org/dl/go1.xx@latest` 방식, 버전·해시 고정).
2. **모델.** `crates/floatproof/src/gouscale.rs`에 `uscale`, `shortFloat`, `parseFloat64`의 정수 전사. 10의 거듭제곱 표는 Go 소스에서
   스크립트로 뽑아 해시 고정.
3. **최단 출력.** f32는 Go로 2^32 전수, f64는 PROOF.md 방법의 인증서(`proofs/gouscale_f64.cert`) + Rust·Python 검사기.
4. **파싱.** 정의: 십진 문자열 d * 10^p를 최근접 짝수로 반올림. 저자 증명과 같은 정의역(유효숫자 19자리 이하 등, 글에서 정확히
   옮길 것)에서, p마다 uscale의 오차 구간이 반올림 경계를 넘지 않음을 인증서로. 정의역 밖은 Go가 어떤 대체 경로를 쓰는지 적는다.
5. **저자 증명과 대조.** 저자의 Ivy 검사와 같은 결론인지, 우리 인증서가 더 넓거나 좁은 곳이 있는지 표로.
6. **(선택) 이전 Ryū 경로.** uscale 이전 릴리스의 `ryuFtoaShortest`는 시간이 남으면 같은 방법으로.
7. 결함이 나오면 정확성 결함으로 기록하고 Go 이슈는 사용자 승인 뒤.

## 3. 검증 게이트

- `make -C crates/floatproof verify`: 인증서 재유도(Rust·Python), 변이 5개 이상 거부, 기존 게이트 유지(합계 60초 이내).
- `verify-full`: Go 실행 대조(툴체인이 없으면 UNVERIFIED).

## 4. 완료 기준

- 최단 출력과 파싱 각각 "인증됨/반례/닫히지 않은 p 목록"이 README·REPORT.md에 들어간다.
- 중단 규칙: 6시간.

## 5. 겹치지 않게

OP-05(yy)·OP-06(xjb)·OP-12(Swift)·OP-15(정수↔실수)와 같은 크레이트. 자기 파일만 추가하고 공용 부분은 main을 자주 병합한다.
