# OP-09. Joffe 날짜·시간 알고리즘 시리즈의 범위 주장 증명 (요일 64비트, 서수 날짜, 윤년, 하루 중 시각)

- 크레이트: `fastdate` · 브랜치: `claude/fastdate-joffe-series` · 공통 규칙: [`_common.md`](_common.md)
- 같은 방법의 선례: `crates/fastdate/PROOF.md`(Joffe 64비트 날짜 알고리즘의 전 범위 증명, 1.38e15일을 2,002,962건으로 축약)

## 1. 문제와 근거

fastdate는 Ben Joffe의 "very fast 64-bit date algorithm"이 글에 적힌 범위 전체에서 맞고 그 범위가 정확히 최대임을
증명했다(저자는 증명이 없고 전수에 한 달이 걸린다고 추정). 같은 저자의 후속 글들도 범위를 주장하지만, 64비트 쪽은
증명도 전수도 없다(2026-12-09 확인).

| 글 | 알고리즘 | 주장 범위 | 근거(글에 적힌 것) |
|---|---|---|---|
| [fast-day-of-week](https://benjoffe.com/fast-day-of-week) (2026-08) | 일수 -> 요일, 곱셈 1회 + LEA + 시프트 (Variant 3), 64비트 확장판 | 32비트 전 범위, 64비트판 | 8·16·32비트는 전수. **64비트는 10억 일 구간 4개 + 무작위 표본뿐**. 일반 항등식만 증명(상수별 증명 없음) |
| [fast-ordinal-date](https://www.benjoffe.com/fast-ordinal-date) (2026-01, 초안) | 일수 -> (연, 연중 일, 윤년), (연, 서수) -> (월, 일) | 32비트: -869,850,215 ~ +869,848,022일 | 범위 표만 있음, 검증 방법 미기재, 64비트 없음 |
| [safe-date](https://benjoffe.com/safe-date) (2025-11) | 오버플로 안전 32비트 날짜 변환(2^20일 버킷) | 32비트 입력 100% | 상수 설명만, 검증 방법 미기재 |
| [fast-leap-year](https://www.benjoffe.com/fast-leap-year) (2025-12) | Hüffner 32·64비트, Joffe "fuzzy-century" | Hüffner 64비트: 0 ~ 5,965,232,499년 | 상수는 자동 솔버로 찾음, 검증 방법 미기재 |
| [fast-time-of-day](https://www.benjoffe.com/fast-time-of-day) (2026-09) | 초 -> 시:분:초 V1~V3, Neri 2020, Consroe | V1 [0, 2,257,198] 등 | 저장소의 전수 시험 |

## 2. 할 일

1. **고정.** 각 글의 코드(글 본문과 연결된 GitHub 저장소 커밋 SHA)를 `research/fastdate/joffe-series/`에 기록하고,
   상수와 연산을 `crates/fastdate/src/`의 새 모듈(예: `joffe_dow.rs`, `ordinal.rs`, `leap.rs`, `tod.rs`)로 옮긴다.
2. **32비트 주장은 전수로 확정.** safe-date(2^32), 서수 날짜 32비트(주장 구간 + 양쪽 이웃이 틀림 = 정확히 최대),
   요일 32비트, Hüffner 32비트 윤년, 시각 V1~V3의 범위를 `fastdate exhaustive` 계열 명령으로. 4코어 Rust에서 각 수 초~수 분.
   "주장 범위가 정확히 최대인가"를 함께 판정한다(fastdate가 joffe64에서 한 것처럼 경계 바로 밖이 틀리는지).
3. **64비트 주장은 증명으로.** 요일 64비트판과 Hüffner 64비트 윤년(0 ~ 5,965,232,499년은 전수도 가능하지만 i64 전체로
   넓힐 수 있는지가 관심사), 서수 날짜의 64비트판(글에 없으면 joffe64처럼 최대 범위를 직접 구한다)을 PROOF.md의 방법
   (나머지류로 나누고 곱셈-상위 연산의 오차를 구간마다 한 번씩 확인)으로 증명하고, 인증서 + Rust·Python 두 검사기를 둔다.
4. **도구 반영.** 증명된 것 중 기존 fastdate 경로보다 빠른 것은 같은 프로세스 교차 벤치(기준: 같은 실행의 Hinnant)로
   확인한 뒤 공개 API(`weekday`, `ordinal_from_days`, `is_leap` 등)에 넣는다. 범위 밖 입력의 처리 방식(패닉/None/포화)은
   기존 API 관례를 따른다.
5. **결함.** 주장 범위 안에서 틀리는 입력이 나오면 최소 반례와 함께 `crates/fastdate/FINDINGS.md`에 적는다(정확성
   결함이라 공개 가능). 저자 연락은 사용자 승인 뒤.

## 3. 검증 게이트

- `make -C crates/fastdate verify`: 새 인증서 재유도(Rust·Python), 32비트 결과는 커밋된 결과 해시와 대조하는 빠른 판(전수
  재실행은 `verify-full`), 상수 변이 시험(각 상수 1 바꾸면 반례가 나와야 함), 성능 게이트는 Hinnant 대비 비율.

## 4. 완료 기준

- 위 표의 각 행에 "증명됨(범위, 최대 여부)" 또는 "반례"가 붙고 PROOF.md·README·FINDINGS.md에 반영.
- 중단 규칙: 6시간. 64비트 증명이 닫히지 않은 행은 축약 후 남은 경우 수와 시간 추정을 남긴다.
