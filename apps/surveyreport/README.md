# apps/surveyreport: 설문 결과 보고서 화면

- `dist/surveyreport.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/surveyreport/dist/surveyreport.html)). CSP가 모든 네트워크 요청을 막습니다.
- `dist/surveyreport.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 받기는 downloads 기능으로).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출). `build.py`가 이것들과 `crates/surveyreport`의 WASM을 한 파일로 묶습니다.
  엔진은 Web Worker에서 돌아 300명 설문의 분석과 보고서 세 개가 50 ms 안팎입니다.
- `tests/node_wasm.js`: 두 판에 든 엔진이 CLI와 같은 JSON과 같은 파일 바이트를 내는지(Node).
- `tests/e2e.js`: Playwright로 두 판을 file://에서 열어 설문 3개 × UTF-8 CSV·CP949 CSV·.xlsx → 문항 표 = CLI → 학년 교차 → 받기 = CLI 바이트,
  보기 붙여 넣기, `응답 적음`, .xls·깨진 파일 안내.

쓰는 법과 보고서 내용은 [crates/surveyreport/README.md](../../crates/surveyreport/README.md)에 있습니다.

```sh
python3 apps/surveyreport/build.py            # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.surveyreport                      # 빠른 게이트
make verify-full.surveyreport                 # + 브라우저 시험, LibreOffice
```
