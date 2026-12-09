# panelassign 시험 자료와 오라클

```sh
python3 -I research/panelassign/make_fixtures.py     # 약 30초: crates/panelassign/tests/data/ 를 다시 만든다
python3 -I research/panelassign/check_result.py panel 결과.xlsx crates/panelassign/tests/data/p35-400 crates/panelassign/tests/data/expected.json 400
python3 -I research/panelassign/check_result.py slots 시간표.xlsx crates/panelassign/tests/data/slots-checkbox crates/panelassign/tests/data/expected.json
```

- `make_fixtures.py`는 11회차 프로브 [`p35_panel.py`](../nondev/probes11/p35_panel.py)와 10회차 [`p31_alloc.py`](../nondev/probes10/p31_alloc.py)를
  모듈로 불러 오라클로 쓴다.
  - P35 생성기(시드 7)의 세 규모(120·400·1,000명)를 같은 난수 호출 순서로 다시 만들어 분야·소속을 엑셀 표로 쓰고,
    `p35_panel.inst`와 제척 집합이 같은지 확인한다(같은 소속은 앱이 찾고, 2% 신고 관계만 제척 목록에 들어간다).
  - 기대값: P35 최소 비용 흐름의 빈자리·0점 배정·점수 합, P35 탐욕(앞에서부터 고르기)의 같은 값.
  - 시간 배정: P31 생성기의 1~3지망 60명·20칸(두 정책)과, 구글 설문지 체크박스 모양의 60명·40칸(정원 1). 체크박스는 고른
    시간이 모두 같은 순위이므로 P31 흐름의 순위 비용을 모두 0으로 두고 돌린다(미배정 수만 의미가 있다).
  - 풀 수 없는 사례: 지원자 B03에게 제척 아닌 위원이 2명뿐(같은 소속 2, 제척 목록 1), r = 3. 위원 표는 CP949 CSV.
- `check_result.py`는 내려받은 결과 엑셀을 openpyxl로 열어 입력 표만으로 다시 확인한다: 서로 다른 위원 r명, 같은 소속 없음,
  제척 목록 없음, 정원 이하, 여기서 다시 계산한 점수 합 = P35 흐름. 시간 배정은 고른 시간 안, 정원 이하, 미배정 수 = P31 흐름.
  `apps/panelassign/tests/e2e.js`가 화면에서 받은 파일에 이것을 돌린다.

openpyxl로 쓴 엑셀에는 만든 시각이 들어가므로 다시 만들면 파일 바이트가 바뀐다. 그때는 `PANELASSIGN_BLESS=1 cargo test -p panelassign --test golden`으로
`apps/panelassign/tests/golden.json`도 새로 쓴다.
