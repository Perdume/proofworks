# dotenv-canon 연구 자료

`crates/dotenv-canon`의 근거가 되는 실제 로더 오라클과 기록·검증 스크립트. 원문 실행 결과는 `LOG.txt`.

## 오라클 (실제 구현 6종, 버전 고정)

| id | 구현 | 호출 |
|---|---|---|
| python | python-dotenv 1.2.4 | `dotenv_values(path)`에서 None 제외 (`load_dotenv`가 설정하는 값) |
| npm | npm dotenv 18.0.10 | `dotenv.config({path, processEnv, quiet})` |
| node | Node.js v22.23.5 | `process.loadEnvFile(path)` (`--env-file`과 같은 파서) |
| godotenv | joho/godotenv v1.5.1 | `godotenv.Read(path)` |
| compose | compose-go v2.17.0 | `dotenv.ParseWithLookup(f, nil)` (Docker Compose의 `.env`·`env_file:`) |
| dotenvy | dotenvy 0.15.7 | `from_path` 적재 의미(첫 정의 우선, 오류 시 부분 적재) |

모든 오라클은 `PATH`만 있는 깨끗한 환경에서 돈다. 결과는 `{"ok": {...}}` 또는 `{"err": ..., "partial": {...}}`.
오라클은 저장소에 넣지 않는다(외부 의존성 0 규칙). `oracles/build.sh`가 `bin/`, `python/lib/`, `node/node_modules/`에 설치한다(모두 git 무시).

## 스크립트

- `run.py`: 파일 목록을 6개 오라클에 병렬로 돌린다.
- `record.py --corpus DIR --write FILE`: `cargo run --example corpus -- DIR`로 만든 91,364개 파일을 돌려 256개 단위 FNV-1a 다이제스트를 기록한다. `crates/dotenv-canon/tests/data/oracle-record.tsv`가 그 결과이고, `tests/corpus.rs`가 Rust 모델로 같은 다이제스트를 재현한다.
- `compare.py --full F --corpus DIR`: 기록 전체(JSON lines)와 모델 출력을 파일 단위로 비교한다(모델 디버깅용).
- `canonical.py files DIR`: 정규 문법이 받아들인 파일을 실제 로더 6종이 정확히 파서의 변수로 읽는지 확인한다(`make verify-full`의 canonical 단계).
- `canonical.py conformance FILE`: 적합성 스위트의 기록된 로더 판독이 실제 로더와 같은지 확인한다.
- `generated.py [--files N] [--seed S] [--alphabet gentle|hostile]`: 고정 코퍼스에 없는 모양을 새로 만들어
  모델과 실제 로더 6종을 대조한다(`\r`만 있는 줄 끝, 공백 없는 `export`, 숫자 키, 참조). Node는 한 번 더 본다:
  이름이 자바스크립트 배열 인덱스 꼴(`0`, `5` … 4294967294)인 변수는 `--env-file`이 환경에는 넣지만
  `process.env`로는 읽히지 않고, Node 오라클은 `process.env`로 읽는다. 그 차이뿐인 파일은 파일마다 새 Node
  프로세스의 진단 보고서(실제 환경)와 모델을 대조한다.
- `expansion.py [--levels 7] [--times 10]`: 값이 줄마다 곱해지는 파일을 실제 로더에 넣어 가장 긴 값의 크기와
  시간을 잰다. 모델이 `dialect::MAX_EXPANSION`에서 멈추는 이유다(실제 로더는 멈추지 않는다).

## 결과 요약 (2026-12-09, 4 vCPU)

- 모델 = 실제 로더: 91,364개 파일 × 6개 로더 불일치 0. 실제 로더 재실행 3.8초.
- 코퍼스에서 6개 로더가 모두 같은 결과를 내지 않는 파일: 64,384개 (70.5%).
- 문법: LL(1) 충돌 0, 20개 문자 클래스가 1,112,064개 스칼라 값 전체를 분할.
- 건전성(모델): 정규 파일 약 142만 개(`verify-full` 약 1,100만 개)를 6개 모델이 모두 파서와 같은 변수로 읽음.
- 건전성(실제 로더): 정규 파일 68,685개 × 6개 실제 로더 불일치 0, 적합성 164케이스 불일치 0.
- 포매터: 6기호 이하 철자로 표현 가능한 값 78,565개(심화 702,454개)를 모두 표현, 멱등.
- 개발 중 건전성 테스트가 잡은 문제 2건을 규칙으로 추가: npm dotenv의 `__proto__` 키 소실(L08), godotenv가 인라인 주석 안의 탭 뒤 `#`에서 값을 끊음(C02 확장).
- 치환 폭발(2026-12-09 추가 실측): 392바이트 파일(10바이트 값 뒤에 앞 줄을 10번씩 참조하는 7줄)에서 python-dotenv
  1.1초, godotenv 2.0초, compose-go 1.9초, dotenvy 1.4초에 각각 1억 바이트 값을 만든다. npm dotenv와 Node는
  치환하지 않는다(50바이트). 모델은 참조가 가져오는 값이 1 MiB를 넘으면 "모델 한계"로 멈춘다.
- 새 모양 대조(`generated.py`, 같은 날): gentle 3만 개(seed 1)와 hostile 3만 개(seed 2)에서 6개 로더 불일치 0.
  Node의 배열 인덱스 꼴 이름 285개 파일은 실제 환경(진단 보고서)이 모델과 전부 같고, `process.env`는 그 이름만
  돌려주지 않는다(FINDINGS.md 25번).

## 재현

```sh
research/dotenv-canon/oracles/build.sh      # go, cargo, npm, pip, Node v22.23.5 필요(첫 빌드는 네트워크)
make verify-full.dotenv-canon               # 저장소 루트에서
```
