# 위원·시간 배정 (panelassign 화면)

[`dist/panelassign.html`](dist/panelassign.html)을 내려받아 더블클릭한다
([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/panelassign/dist/panelassign.html)). 인터넷 없이 동작하고
명단은 컴퓨터 밖으로 나가지 않는다(`connect-src` 없는 CSP, 외부 주소 0개).

## 면접·심사 위원 배정

1. **지원자 명단**(수험번호, 소속, 분야)과 **위원 명단**(이름, 소속, 분야1~3, 정원)을 놓는다. 엑셀·CSV·붙여넣기 모두 된다.
   정원이 빈칸이면 남은 자리를 고르게 나눈다.
2. (선택) **제척 목록**: 신고한 관계나 직접 빼고 싶은 쌍을 "지원자 번호 + 위원 이름"으로. **이웃 분야**: 한 줄에 분야와 그
   이웃 분야(1점).
3. 지원자마다 위원 수, 같은 소속 제척(기본 켬), 우선순위를 정하고 **위원 배정하기**.
4. 못 채운 자리, 분야 안 맞는 배정, 위원 부담을 먼저 보여 주고, 흔한 방식(앞에서부터 고르기)이었다면 어땠는지 한 줄로
   비교한다. 빈자리가 있으면 그 지원자와 이유(제척 n명, 정원 찬 위원 n명)가 나온다.
5. **엑셀로 받기**(지원자별 위원, 위원별 명단, 부담, 제척 내역, 증명서), **한글 명단 받기**(위원마다 한 쪽), **이 배정이
   최선인지 확인**(증명서 검사).

## 면접·상담 시간 배정

1. **신청 표**: 이름 + 1~3지망 열, 또는 구글 설문지 응답 CSV 그대로("가능한 시간을 모두 고르세요" 체크박스). 형식은 자동으로
   알아본다.
2. **시간 표**(시간, 정원): 설문지 보기 목록을 붙여 넣어도 된다. 없으면 신청에 나온 시간을 정원(기본 1명)으로 쓴다.
3. 정책(미배정 최소 / 1지망 최대)과 안내 문구(`{이름}`, `{시간}`)를 정하고 **시간 배정하기**.
4. 배정 못 받은 사람과 이유, 시간표, 개인별 안내 문구(모두 복사), 엑셀(시간표·개인별·못 받은 사람·증명서).

같은 입력이면 같은 결과가 나온다. 결과 파일은 내부용이다.

## 만들기와 시험

```sh
python3 apps/panelassign/build.py          # WASM(크기 최적화)을 넣어 dist/ 두 판을 만든다
python3 apps/panelassign/build.py --check  # dist가 src와 엔진에서 다시 만든 것과 같은지
node apps/panelassign/tests/dist.test.js   # 페이지 속 엔진 = 네이티브(golden.json), P35·P31 수치
LANG=C.UTF-8 node apps/panelassign/tests/e2e.js [스크린숏 폴더]   # Playwright
```

- `panelassign.html`: 단독판(CSP 메타). `panelassign.artifact.html`: 아티팩트판(CSP 메타 없음, 내려받기는 뷰어의 downloads 기능).
- 엔진 소스(`crates/panelassign`과 `choicealloc` 등 `build.py`의 `ENGINE` 목록)가 바뀌면 `build.py`를 다시 돌리고 `PANELASSIGN_BLESS=1 cargo test -p panelassign --test golden`으로
  golden.json을 새로 쓴다.
