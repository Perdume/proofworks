# clubassign 시험 자료와 오라클

```sh
python3 -I research/clubassign/make_fixtures.py      # 약 2초: crates/clubassign/tests/data/ 를 다시 만든다
python3 -I research/clubassign/check_result.py check 결과.xlsx crates/clubassign/tests/data/p31-600 crates/clubassign/tests/data/expected.json min-unassigned
python3 -I research/clubassign/check_result.py edit 결과.xlsx 옮김.xlsx 정렬.xlsx
cargo build --release -p clubassign && python3 -I research/clubassign/compare_p31.py   # README의 "우리 학교 방식과 비교" 표
```

- `make_fixtures.py`는 10회차 프로브 [`p31_alloc.py`](../nondev/probes10/p31_alloc.py)를 모듈로 불러 오라클로 쓴다.
  - p31-600: P31 생성기 `inst(600, 25, 99)`를 세 가지 설문 파일로 쓴다. 구글 설문지 CSV(UTF-8 BOM, 도착 순서, 타임스탬프·이메일,
    그리드 열 "희망 동아리를 순서대로 골라 주세요 [1지망]"), 교사 명단 엑셀(학번 숫자 순, 한글 자모가 풀린 이름 섞임), 엑셀의
    "CSV로 저장"(CP949, CR LF, 학년·반·번호). 셋 다 "코딩 반"·"로봇 공학부" 같은 철자 실수가 들어 있다. 기대값은 P31 흐름의
    두 정책 값.
  - cond-120: 1~3학년 120명·8곳, 두 번 응답한 학생 하나(나중 응답), 고정.csv(축구부 4명), 작년.xlsx(2·3학년의 작년 동아리),
    3학년 → 2학년 → 1학년 우선. 기대값은 이 파일의 `flow`(P31과 같은 최단 경로 반복 흐름을 학년 층·고정·금지 쌍을 넣어 다시
    쓴 것, 엔진과 코드를 나누지 않음), 학년별 수치까지.
- `check_result.py check`는 내려받은 결과 엑셀을 openpyxl로 열어 사례 파일만으로 다시 확인한다: 모든 학생이 한 번씩, 지망 안
  (고정 제외), 작년 동아리 없음, 정원 이하, 여기서 다시 센 1·2·3지망·고정·미배정 = 오라클, 요약 시트의 "이 결과" 줄과 동아리
  시트 명단도 같은지. `edit`은 사람이 손으로 고치듯 한 학생을 빈자리가 있는 다른 동아리로 옮긴 파일(동아리 시트도 맞춤)과
  학생 시트를 이름순으로 정렬한 파일을 만든다. `apps/clubassign/tests/e2e.js`가 화면에서 받은 파일에 이것을 돌린다(옮긴
  파일은 "바뀐 결과", 정렬한 파일은 "최선"이어야 한다).
- `compare_p31.py`는 P31의 큰 사례 세 개(300·600·1,200명)를 CSV로 써서 CLI로 풀고, 두 최적 정책이 P31 흐름과 같은지 확인한
  뒤 학교 방식 두 가지를 공개 시드 20개로 평균 낸다.
- `crates/clubassign/tests/data/small/`: CLI 적합성 검사(`scripts/cli-conformance.py`)용 4명 사례와, 그 결과 엑셀에서
  한 학생을 옮긴 `결과-옮김.xlsx`(`check_result.py edit`로 만듦; 옮긴 학생 이름에 따옴표·역슬래시·U+2028이 들어 있다).

openpyxl로 쓴 엑셀에는 만든 시각이 들어가므로 다시 만들면 파일 바이트가 바뀐다(읽은 내용은 같다). 내용이 바뀌었다면
`CLUBASSIGN_BLESS=1 cargo test -p clubassign --test golden`으로 `apps/clubassign/tests/golden.json`도 새로 쓴다.
