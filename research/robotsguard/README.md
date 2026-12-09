# research/robotsguard — 오라클 실행기와 코퍼스

`crates/robotsguard`의 `make verify-full`과 `scripts/oracle-drift.sh robotsguard`가 쓰는 스크립트. 실제 파서 6개(google/robotstxt와 CPython `urllib.robotparser` 5개 버전)를 같은 입력에 돌려 결과를 기록하고, 크레이트의 모델이 그 기록과 바이트 단위로 일치하는지 검사한다.

| 파일 | 역할 |
|---|---|
| `oracle/pins.env` | 고정 버전: google/robotstxt 커밋 22b355f, abseil 20260107.1, googletest v1.17.0, CPython 3.12.13 / 3.13.13 / 3.13(저장소 기본, 3.13.15 이상) / 3.14.4 / 3.14.6 |
| `oracle/build.sh [OUT]` | google/robotstxt를 고정 커밋으로 받아 cmake로 빌드하고 `gprobe`를 링크한다. 마지막 줄이 `gprobe` 경로, 그 앞 줄이 오라클 라벨 |
| `oracle/gprobe.cc` | C++ 드라이버. `F <hex>`(파일)에는 파싱 이벤트(줄 번호, 키, 오타·콜론 누락 플래그, 이스케이프된 값), `Q <hex agent> <hex url>`에는 `allowed`, `matching_line`, `ever_seen_specific_agent`를 출력 |
| `oracle/pythons.sh` | `uv python install`로 고정 CPython 4개를 설치하고(`python3`은 3.13.15 이상이어야 함) 경로를 출력 |
| `oracle/py_probe.py` | 한 CPython 안에서 `RobotFileParser.read()`(`urlopen` 대체)와 `can_fetch`·`crawl_delay`·`request_rate`·`site_maps` 실행, 예외는 종류만 기록 |
| `oracle/run.py CASES OUT --gprobe PATH` | 6개 오라클을 모두 돌려 한 줄에 `<케이스>\t<google>\t<python×5>`로 기록 |
| `oracle/requirements.txt` | oracle-drift의 가상환경용 `uv` 고정 버전 |
| `gen_cases.py [OUT] [--seed N] [--scale K]` | 결정적 코퍼스: RFC 9309 §5 예시, Google 문서의 URL 매칭 예시, FINDINGS 재현 케이스와 경계 사례(수작업), 무작위 파일(30%는 의도적으로 지저분하게), 실제 사이트 형태 파일, 긴 줄. 기본 시드 20261209 → 4,101 파일 / 27,576 질의 |
| `record.py RUN [OUT]` | `run.py` 출력을 커밋용 텍스트로 변환: 바이트는 퍼센트 인코딩, Google 파싱 이벤트는 FNV-1a 64 요약값으로 (`crates/robotsguard/tests/data/oracle.txt`, 약 3.8 MB) |
| `gen_tables.py [OUT]` | CPython 3.13의 `str.lower`·`isspace`·`splitlines`·`isdecimal`·`isdigit`·NFKC 표를 `crates/robotsguard/src/pytables.rs`로 생성 |

## 흐름

```
gen_cases.py → cases.txt → run.py (gprobe + CPython 5개) → run.out → record.py → tests/data/oracle.txt
                                                                 └→ ROBOTSGUARD_ORACLE=run.out cargo test --test oracle
```

`make verify`는 커밋된 기록만으로 모델을 검사한다(네트워크 불필요). `make verify-full`은 오라클을 고정 버전으로 다시 빌드·설치하고, 코퍼스와 기록을 재생성해 커밋본과 바이트 단위로 비교한 뒤, 시드 7과 8을 4배 크기로 돌려(약 22만 질의) 실제 파서와 모델을 직접 비교한다.

## 발견 (2026-12-09 기준)

[crates/robotsguard/FINDINGS.md](../../crates/robotsguard/FINDINGS.md)에 재현 파일과 함께 정리했다. 요약하면 BOM, 그룹 안의 빈 줄, 크롤러 이름 부분 일치, 규칙 순서(3.13.14 이전 Python은 첫 일치), 와일드카드 순위(3.13.14 이후 Python은 URL에서 일치한 길이로 순위를 매김), 퍼센트 인코딩, Google만 받아들이는 오타·콜론 누락, Python `read()`가 예외를 내는 파일이다. 새로운 보안 결함은 없다. `Crawl-delay: ²`로 `read()`가 예외를 내는 문제는 CPython 3.13.15에서 이미 고쳐졌다(3.14.6까지는 남아 있음).
