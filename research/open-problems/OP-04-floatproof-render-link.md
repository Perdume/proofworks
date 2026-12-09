# OP-04. serde_json 실수 출력의 끝단까지 증명: 렌더링 증명 + 실제 zmij와의 기계적 연결

- 크레이트: `floatproof` · 브랜치: `claude/floatproof-render-link` · 공통 규칙: [`_common.md`](_common.md)
- 출처: `crates/floatproof/PROOF.md` 1절("Rendering ... is tested, not proved", "The model is a transcription"),
  `research/floatproof/REPORT.md` "남은 일"

## 1. 문제

floatproof의 인증서는 zmij 1.0.23(serde_json의 f64/f32 출력기)의 `to_decimal`이 모든 유한 입력에서 최단·최근접
십진수를 고른다는 것을 보인다. 남은 두 구멍:

1. **렌더링.** 자릿수와 지수를 문자열로 쓰는 단계(zmij의 버퍼 쓰기, 2자리 LUT, 지수 표기, 소수점 위치)는 시험만 했다.
   serde_json 사용자가 보는 것은 문자열이므로 "비트 -> 텍스트" 전체가 증명되려면 이 단계가 필요하다.
2. **모델과 실제 코드의 연결.** `src/zmij.rs`는 손으로 옮긴 정수 전사본이다. 실제 크레이트와는 f32 전수, f64
   인증서 값 13,281개, 무작위 100만 개 비교로만 이어져 있다.

## 2. 할 일

1. **렌더링 증명.**
   - zmij의 쓰기 함수(고정 1.0.23 소스, crates.io tarball SHA-256 고정)를 읽고, 출력이 (유효 자릿수 문자열, 십진 지수,
     부호)만의 함수임을 구조로 보인다. 그 함수는 (자릿수 길이 1..17, 지수 범위, 부호) 클래스마다 고정된 틀이므로
     클래스 전수 + 클래스 안에서 자릿수가 그대로 복사됨을 보이면 된다.
   - 자릿수 추출에 쓰는 곱셈-시프트 트릭(예: 1e8 미만 값을 2자리씩 쪼개는 상수)은 정의역이 u32 이하라 전수로
     증명한다(1e8개, 수 초).
   - 기대 출력의 명세는 serde_json 문서·ECMAScript가 아니라 zmij 자신의 형식 규칙(예: `1e16`부터 지수 표기)을
     먼저 글로 적고, 그 규칙을 `floatproof::render`의 독립 구현으로 만든 뒤 클래스별로 대조한다.
   - 결과물: `proofs/zmij_render.cert`(클래스 목록과 결과), `floatproof zmij-render check`.
2. **기계적 연결.**
   - 고정한 zmij tarball에서 `to_decimal` 관련 소스를 추출해, 결정적 변환(예: 매크로 전개, 타입 별칭 정규화)으로
     `src/zmij.rs`의 해당 부분과 토큰 단위로 같은지 확인하는 스크립트를 `research/floatproof/link/`에 둔다.
     다른 부분이 있으면 그 차이가 의미를 바꾸지 않음을 한 줄씩 적는다(허용 목록).
   - 더 강한 방법이 가능하면 그쪽: 실제 zmij 소스를 그대로 컴파일하고, 인증서가 이름 붙인 모든 결정점(컷·갭·창)의
     입력을 실제 함수에 넣어 같은 결정을 내는지 확인한다(이미 13,281개는 함. 이것을 "인증서의 모든 결정점"으로
     넓히고 누락 0을 게이트로).
3. **다른 언어 출력기 대조 (도구 가치).** `corpus/f64_hard.tsv.gz`·`f32_hard.tsv`를 Go `strconv.FormatFloat(-1)`,
   Node `Number.prototype.toString`, CPython `repr`, Java `Double.toString`(JDK 19+), libstdc++ `std::to_chars`에
   돌려 최단·최근접 여부를 표로 남긴다. 고정 버전은 `scripts/oracle-pins.env` 계열에 맞춘다.
   Go 결과는 OP-07이 쓰므로 먼저 끝내고 경로를 OP-07 스레드에 알린다.

## 3. 검증 게이트

- `make -C crates/floatproof verify`에 렌더링 인증서 재유도와 링크 스크립트 추가(합계 60초 이내 유지).
- 변이 시험: 렌더링 구현에 결함 3개(지수 경계 1 어긋남, 0 채움 누락, 음수 지수 부호)를 주입하면 검사기가 각각 거부.
- `verify-full`에 다른 언어 대조(오라클이 없으면 UNVERIFIED로 명시, 통과로 치지 않음).

## 4. 완료 기준

- PROOF.md 1절의 "tested, not proved" 두 줄이 증명 또는 기계적 연결로 바뀐다. README 2절에 "비트에서 텍스트까지"
  범위를 정확히 적는다.
- 다른 언어 대조 표가 REPORT.md에 들어간다. 최단이 아닌 출력이 나오면 정확성 결함으로 기록하되, 업스트림 보고는
  사용자 승인 뒤.
