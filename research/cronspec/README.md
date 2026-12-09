# cronspec 연구 자료: 오라클, 기록기, 라이브러리 조사, 결함 재현

`crates/cronspec`의 정답은 전부 여기 스크립트가 실제 구현을 돌려 만든다. 모든 수치는 2026-12-09 같은 컨테이너(4 vCPU Xeon 2.3GHz, gcc 13.3, Go 1.24.7, OpenJDK 21.0.13, Node 22.23, Python 3.13, rustc 1.97)에서 얻었다. 1차 발굴 때 프로브는 `../round2/cronspec/`에 그대로 있다.

## 오라클 (저장소에 넣지 않음)

외부 의존성 0 규칙과 cronie의 GPL 때문에 오라클 소스는 빌드할 때 받아 오고, 바이너리는 `$OUT`(기본 `/tmp/r2/bin`)에만 둔다. 세 오라클 모두 같은 표준입력 규약을 쓴다.

```
입력:  zone <TAB> expression <TAB> start(Unix 초) <TAB> n
출력:  start 이후 처음 n개 실행 시각(Unix 초, 공백 구분) | !error | !panic
```

| 오라클 | 빌드 | 무엇을 돌리나 |
|---|---|---|
| cronie | `oracles/cronie/build.sh` | cronie master `57c2913`을 클론해 `entry.c`(`load_entry`와 필드 파서)를 그대로 컴파일하고, `misc.c`에서 `get_char` 등 4개 함수를 빌드 때 잘라 붙인다. `harness.c`가 crond의 분 단위 루프(`cron.c` `main`/`find_jobs`, DST 처리 포함)를 100년 범위로 재생한다 |
| robfig/cron | `oracles/robfig/build.sh` | v3.0.1 `ParseStandard` + `SpecSchedule.Next` (Kubernetes CronJob 컨트롤러가 쓰는 코드), Go 시스템 tzdata |
| Quartz | `oracles/quartz/build.sh` | Maven Central의 Quartz 2.5.2 + slf4j-api, `CronExpression.getTimeAfter`, JDK tzdb |

cronie를 `./configure`로 빌드하지 않은 이유: 데몬 전체가 아니라 파서와 시각 계산만 필요하고, 설정 헤더 두 개를 직접 써 주면 `entry.c`가 수정 없이 컴파일된다. `DEBUGGING 1`을 켠 것은 `Debug()` 매크로가 빈 식으로 바뀌어 컴파일이 깨지는 것을 막기 위해서다.

## 기록기

| 스크립트 | 하는 일 |
|---|---|
| `cases.py` | 결정론적 케이스 생성기. cronie·K8s는 현실형 1,600 + 무작위 2,000 + DST 224(뉴욕, 베를린, 시드니, 산티아고, 로드하우), Quartz는 1,200 + 2,000 + 204 |
| `record.py` | 오라클을 돌려 `crates/cronspec/suite/<방언>/<세트>.tsv`를 쓴다. `--check`는 다시 돌려 바이트 단위로 같은지 본다(오라클·생성기 드리프트 검출) |
| `lint_record.py` | lint 말뭉치 947개 식을 고정 시작점과 lint가 낸 모든 증인 시작점(합계 1,244개)에서 cronie·robfig로 돌려 `tests/data/lint_record.tsv`에 기록. `tests/lint.rs`가 이 기록으로 lint 주장을 판정한다 |

## 라이브러리 조사 (`survey/`)

`survey/install.sh`가 고정 버전을 설치한다: croniter 7.0.0(`$PYLIB`), cron-parser 5.10.7과 croner 11.1.0(`$NODE_MODULES`), gronx 1.20.15 어댑터(`survey/gronx/`). 어댑터들은 오라클과 같은 규약을 쓰고, 거부는 `!error <메시지>`, 반복 중 예외는 `!throw:<메시지>`로 낸다.

- `survey.py`: cronie 스위트 3,824건을 각 라이브러리에 케이스의 시간대로 재생. 결과표는 `survey/results/summary.txt`(커밋됨), 불일치 행은 `results/<lib>.tsv`(재생성 가능, 커밋 안 함). `--check`는 표가 그대로인지 확인한다.
- `classify.py`: 불일치마다 그 라이브러리 출력을 정확히 재현하는 가설을 찾아 원인을 붙인다. 가설은 cronspec으로 계산한다: cronie 파서가 낸 필드 집합에 다른 일(日) 규칙(정확히 `*`일 때만 무제한 / robfig starBit / 항상 AND)을 적용, `N-N`을 필드 전체로 바꿔 쓰기, cronspec의 DST 정책 10가지(`cronspec next --dst`). 거부 사유는 라이브러리 메시지 또는 cronspec 파서 메시지(robfig 오라클은 메시지가 없어 cronspec k8s 파서를 쓴다). 결과는 `results/causes.txt`.

| 라이브러리 | cronie와 일치 | 불일치 | 원인 미분류 |
|---|---|---|---|
| croner 11.1.0 | 3,374 (88%) | 450 | 0 |
| gronx 1.20.15 | 3,085 (81%) | 739 | 0 |
| robfig/cron v3.0.1 | 2,620 (69%) | 1,204 | 0 |
| cron-parser 5.10.7 | 2,606 (68%) | 1,218 | 9 (8건은 F2 예외, 1건은 F2c) |
| croniter 7.0.0 | 2,434 (64%) | 1,390 | 20 (`*`가 섞인 목록 + `N-N/1` 같은 이례적 조합) |

## 결함 재현 (`findings/findings.py`)

`crates/cronspec/FINDINGS.md`의 23개 케이스를 해당 라이브러리로 돌려 기록된 출력이 그대로 나오는지, 그리고 cronspec이 기록된 정답을 내는지 확인한다. croniter·cron-parser는 조사 어댑터, robfig·Quartz는 오라클을 쓴다. `make -C crates/cronspec verify-full`의 `findings` 단계다.

버전 경계는 각 버전을 따로 설치해 확인했다(스크립트에는 넣지 않음).

- croniter: 2.0.7, 3.0.0, 3.0.4, 4.0.0은 `5-5`를 5로 읽고, 5.0.1, 6.0.0, 6.2.4, 7.0.0은 필드 전체로 읽는다.
- cron-parser: 4.9.0은 `*/15,30`을 받고 5.0.0부터 거부한다. `0,7`은 5.10.0까지 받고 5.10.1부터 거부한다(`CronField.validate`의 `if (duplicate)`가 `!== undefined`로 바뀜).

## 자율 판단 기록

1. **cronspec은 문서가 아니라 구현을 따른다.** cronie, robfig, Quartz 방언은 실제 코드가 정답이다. 예외는 Quartz `W` 결함(FINDINGS F5) 하나로, 문서의 의미를 계산하고 `quartz-w` 경고를 낸다. 결함을 그대로 복제하면 사용자가 원하는 날을 잃기 때문이다. 스위트의 Quartz 무작위 케이스 12건이 이 차이이고, `tests/suite.rs`가 12건 모두 바로 그 결함인지 따로 확인한다.
2. **Quartz DST 정책은 측정값이다.** 처음에는 shift/early로 가정했으나 오라클이 skip/late를 보여 그대로 바꿨다.
3. **스케줄이 아닌 입력은 거부한다.** cronie의 `~`(로드할 때 난수), `@reboot`, robfig `@every`는 `Unsupported`, Quartz가 받아 놓고 엉뚱하게 도는 `0W`, `9#2`, `0#2`, 음수 step과 robfig가 패닉하는 `CRON_TZ=`(공백 없음)는 `Erratic`.
4. **GitHub Actions와 AWS는 오라클이 없다.** 공개 구현이 없어 문서에 적힌 문법과 DST 동작만 구현했고, README와 `Dialect::source()`에 그렇게 밝혔다. GitHub의 겹친 시간(fold) 동작은 문서에 없어 한 번 실행으로 두었다.
5. **K8s 방언 속도.** robfig의 `Next`를 한 단계씩 옮긴 포트는 정확하지만 UTC에서 초당 33만 건이었다. 시각 변경이 없는 구간에서는 robfig의 결과가 단순한 다음 벽시계 일치(5년 한도 안)와 같으므로, 그 구간만 빠른 탐색으로 처리해 초당 740만 건이 됐다. `next.rs`의 `robfig_fast_path_matches_port` 테스트가 뉴욕·로드하우·산티아고·UTC에서 식 400개 × 최대 8회(2,000건 이상)로 두 경로를 비교하고, 빠른 경로의 전이 검사를 지우면 이 테스트가 실패하는 것을 확인했다.
6. **업스트림에 보고하지 않았다.** 저장소 소유자의 결정 사항으로 남긴다.
