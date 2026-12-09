# OP-07. Go `strconv`의 최단 실수 출력(ryuFtoaShortest) 전 범위 증명

- 크레이트: `floatproof` · 브랜치: `claude/floatproof-go-ryu` · 공통 규칙: [`_common.md`](_common.md)
- 같은 방법의 선례: `crates/floatproof/PROOF.md`(zmij 1.0.23 인증서)

## 1. 문제와 근거

- Go의 `strconv.FormatFloat(x, 'g'|'e'|'f', -1, 64|32)`(그리고 이를 쓰는 `fmt`의 `%v`, `encoding/json`)는 최단 모드에서
  `ryuFtoaShortest`(`src/strconv/ftoaryu.go`, tip에서는 `src/internal/strconv/ftoaryu.go`)만 부른다. 최단 모드에서는
  `ok = true`라 `bigFtoa` 대체 경로로 가지 않는다([tip ftoa.go](https://tip.golang.org/src/strconv/ftoa.go) 125~132행,
  2026-12-09 확인). 즉 Go 프로그램의 실수 출력 정확성은 이 함수 하나에 걸려 있다.
- 이 구현은 Ulf Adams의 Ryū 논문 코드를 옮긴 것이 아니라 Go 쪽에서 새로 쓴 변형이다(128비트 곱 `mult128bitPow10`,
  자체 경계 계산). 논문의 증명은 원래 Ryū 구현에 대한 것이고, Go판의 근거는 시험(`ftoa_random_test.go` 등 무작위
  대조)이다. 전 범위 기계 검증이 공개된 적이 있는지 스레드 시작 시 한 번 더 찾고, 있으면 범위 차이를 적는다.
- 도구 가치: 모든 Go 프로그램의 실수 출력이 최단·최근접·왕복임을 인증서 하나로 판별. floatproof의 대상이 Rust
  생태계 밖으로 넓어진다.

## 2. 할 일

1. **대상 고정.** 설치된 Go 1.24.7(`scripts/oracle-pins.env`)과 최신 tip의 `ftoaryu.go`를 비교해 차이를 적는다.
   증명 대상은 릴리스 버전 하나로 고정하고, tip이 다르면 별도 항목으로.
2. **모델.** `crates/floatproof/src/goryu.rs`에 `ryuFtoaShortest`와 그것이 부르는 `computeBounds`, `ryuDigits`,
   `mult128bitPow10`, `divisibleByPower5` 등을 정수 전사. 표(`detailedPowersOfTen`)는 Go 소스에서 생성 스크립트로
   뽑아 해시로 고정한다.
3. **f32.** 2^32 전수를 Go로 직접 돌려(`research/floatproof/go/`, 4코어 수 분) floatproof `reference`와 대조한다. 이것만으로
   f32는 증명이 끝난다(전수).
4. **f64 인증서.** PROOF.md 방법을 적용해 `proofs/goryu_f64.cert`. Rust·Python 두 검사기 재유도. Go 실행 파일과 모델의
   대조는 인증서 결정점 전부 + 무작위 100만 개.
5. **(선택) 고정 정밀도.** `ryuFtoaFixed32/64`(`%e` 정밀도 15/18 이하 경로)는 별도 정리다. 최단 증명이 끝나고 시간이
   남으면 범위와 방법을 정해 시작한다.
6. **변이 시험** 결함 5개 이상 주입 시 거부.
7. 결함이 나오면 정확성 결함으로 기록하고 Go 이슈 제출은 사용자 승인 뒤. OP-04가 만드는 다른 언어 대조 표의 Go
   결과와 서로 맞춰 본다.

## 3. 검증 게이트

- `make -C crates/floatproof verify`: goryu 인증서 재유도, 변이 거부, 기존 게이트 유지(합계 60초 이내).
- `verify-full`: Go f32 전수(시간이 길면 샘플 + 커밋된 해시 비교)와 f64 결정점 대조(Go가 없으면 UNVERIFIED).

## 4. 완료 기준

- f32 전수 결과 + f64 인증서 + 두 검사기 + Go 실행 대조가 README·REPORT.md에 들어간다. 또는 결함 입력 목록과 원인.
- 중단 규칙: 6시간.

## 5. 겹치지 않게

OP-05(yy)·OP-06(xjb)과 같은 크레이트. 자기 파일만 추가하고 공용 부분은 main을 자주 병합한다.
