# 동아리·방과후·선택과목 희망 배정 (clubassign 화면)

[`dist/clubassign.html`](dist/clubassign.html)을 내려받아 더블클릭한다
([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/clubassign/dist/clubassign.html)). 인터넷 없이 동작하고
명단은 컴퓨터 밖으로 나가지 않는다(`connect-src 'none'` CSP, 외부 주소 0개, 네트워크 요청 0).

1. **희망 조사**: 구글 설문지·네이버 폼에서 내려받은 CSV, 엑셀 명단, 엑셀에서 복사한 범위. 학번·이름·지망 열을 알아서
   찾고("희망 동아리 [1지망]" 같은 그리드 열도), 틀렸으면 "열 짝짓기 바꾸기"에서 고친다.
2. **정원**: 지망에 나온 동아리가 표로 나온다. 정원을 적거나 정원 표 파일을 넣는다. 띄어쓰기·전각 글자만 다른 이름은 한
   동아리로 묶고, 한 글자만 다른 이름은 "같은 동아리인가요?"로 묻는다. 정원 합이 학생 수보다 적으면 미리 알린다.
3. **조건**(선택): 고정 배정(운동부 등), 작년 명단(같은 동아리 피하기), 학년 우선(3,2,1).
4. **정책과 추첨**: 미배정 최소(기본) 또는 1지망 최대. 공개 시드(예: "2026-03-05 담당 1234")를 적고 **배정하기**.
5. **결과**: 배정되지 않은 학생이 맨 위에 빨간색으로, 그 학생이 아직 들어갈 수 있는 남은 자리와 함께 나온다. 네 방식(두 최적
   정책, 1지망 추첨 후 남은 자리, 추첨 순서대로 고르기)을 1·2·3지망·미배정 막대로 나란히, 동아리별 정원 대비 인원,
   학생 전체 표(검색). **엑셀로 받기**(증명서 시트 포함), **한글 명단 받기**, **CSV로 받기**.
6. **이 배정이 최선인지 확인**: 결과 엑셀을 다시 넣으면 "최선이에요" 또는 "최선이 아니거나 바뀐 결과예요"(달라진 학생 이름).

같은 파일·같은 시드면 같은 결과, 같은 파일 바이트가 나온다. "예시 자료로 해 보기" 단추는 36명·6곳 예시를 채운다.

## 만들기와 시험

```sh
python3 apps/clubassign/build.py          # WASM(크기 최적화)을 넣어 dist/ 두 판을 만든다
python3 apps/clubassign/build.py --check  # dist가 src와 엔진에서 다시 만든 것과 같은지
node apps/clubassign/tests/dist.test.js   # 페이지 속 엔진 = 네이티브(golden.json), P31 세 형식, 조건 사례
LANG=C.UTF-8 node apps/clubassign/tests/e2e.js [스크린숏 폴더]   # Playwright, 두 판
```

- `clubassign.html`: 단독판(CSP 메타). `clubassign.artifact.html`: 아티팩트판(CSP 메타 없음, 내려받기는 뷰어의 downloads 기능).
- 크기 예산 1.5 MB(지금 약 1.40 MB, 그중 WASM 약 1.0 MB). 엔진 소스(`crates/clubassign`)가 바뀌면 `build.py`를 다시 돌리고
  `CLUBASSIGN_BLESS=1 cargo test -p clubassign --test golden`으로 golden.json을 새로 쓴다.
- 막대 색: 1·2·3지망은 한 색(파랑)의 진하기, 미배정은 빗금 친 빨강 + 글자. 막대 위에 마우스를 두면 수와 비율, "표로 보기"에
  같은 수치 표가 있다.
