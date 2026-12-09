# apps/pseudocheck: 가명처리 적정성 검사 화면

- `dist/pseudocheck.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/pseudocheck/dist/pseudocheck.html)). CSP가 모든 네트워크 요청을 막습니다.
- `dist/pseudocheck.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 받기는 downloads 기능으로).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출). `build.py`가 이것들과 `crates/pseudocheck`의 WASM을 한 파일로 묶습니다.
- `tests/node_wasm.js`: 두 판에 든 엔진이 CLI와 같은 JSON과 같은 파일 바이트를 내는지(Node).
- `tests/e2e.js`: Playwright로 두 판을 file://에서 열어 1만 명 .xlsx·CP949 CSV → 역할 → 위험 → 후보 표 = CLI → 받기 = CLI 바이트.

쓰는 법과 재는 것은 [crates/pseudocheck/README.md](../../crates/pseudocheck/README.md)에 있습니다.

```sh
python3 apps/pseudocheck/build.py            # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.pseudocheck                      # 빠른 게이트
make verify-full.pseudocheck                 # + 전수 비교 54개 설정, 브라우저 시험, LibreOffice
```
