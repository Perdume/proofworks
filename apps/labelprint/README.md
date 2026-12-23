# apps/labelprint: 주소 라벨·봉투 인쇄 화면

- `dist/labelprint.html`: 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작하고, 화면에서 바로 인쇄합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/labelprint/dist/labelprint.html)).
- `dist/labelprint.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용). 뷰어는 인쇄를 막으므로 인쇄 버튼 대신
  안내를 보이고, **인쇄용 파일 받기**로 받은 HTML(엔진이 만든 그대로, CLI `print`와 같은 바이트)을 열어 인쇄합니다.
- `src/`: `index.html`, `style.css`(인쇄할 때는 쪽만 남기고 배율 1), `app.js`, `glue.js`(WASM 호출). `build.py`가 이것들과
  `crates/labelprint`의 WASM을 한 파일로 묶습니다.
- `tests/`: 주소록 픽스처(`research/labelprint/make_fixtures.py`가 만듦), 기록값(`golden.json`, `crates/labelprint/tests/golden.rs`가 기록),
  Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`: 두 판, 받은 파일이 CLI와 같은지, 인쇄한 PDF에서 글자 위치).

쓰는 법과 알림은 [crates/labelprint/README.md](../../crates/labelprint/README.md), 라벨지 수치의 출처와 위치 검증 방법은
[research/labelprint/README.md](../../research/labelprint/README.md)에 있습니다.

```sh
python3 apps/labelprint/build.py          # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
LABELPRINT_BLESS=1 cargo test -p labelprint --test golden   # 엔진 출력이 바뀐 것이 의도일 때 기록값 다시 쓰기
make verify.labelprint                    # 빠른 게이트
make verify-full.labelprint               # + 픽스처 다시 만들기, 브라우저 시험, PDF 위치 검증
```
