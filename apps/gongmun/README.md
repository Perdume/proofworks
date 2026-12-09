# apps/gongmun: 공문서 점검기 화면

- `dist/gongmun.html`: 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/gongmun/dist/gongmun.html)).
  CSP가 모든 네트워크 요청을 막습니다.
- `dist/gongmun.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 내려받기는 `claude.use('downloads')`).
- `src/`: `index.html`, `style.css`, `app.js`, `glue.js`(WASM 호출). `build.py`가 이것들과 `crates/gongmunapp`(엔진 `crates/gongmun` 포함)의 WASM을 한 파일로 묶습니다.
- `tests/`: 픽스처 공문 10건(`fixtures/`), 기록값(`golden.json`, `crates/gongmunapp/tests/golden.rs`가 기록),
  Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`).

화면 흐름: 공문 본문 붙여 넣기(한글 프로그램에서 복사한 그대로) → 문제마다 밑줄(빨강 고칠 것, 주황 권고, `‸` 넣을 곳)과
종류별 목록(이유, 근거 쪽수, 고칠 말) → 하나씩 고치기 / 이 종류 모두 고치기 / 전부 고치기, 되돌리기, 처음 글로 →
처음 글과 비교(지운 곳 빨간 줄, 넣은 곳 초록 바탕) → 고친 글 복사·파일로 받기(UTF-8, BOM).
도구 탭: 금액 한글로(숫자·한글·`1억 2,500만`·`21,345천원` → `금113,560원(금일십일만삼천오백육십원)`), 날짜·시각 바꾸기(요일 붙이기).
설정: 쌍점 양쪽 띄움 허용, 민원 문서 모드(존칭 허용), 본문 일부만 점검.
규칙과 근거, 명령줄 사용법은 [crates/gongmunapp/README.md](../../crates/gongmunapp/README.md)와 [crates/gongmun/README.md](../../crates/gongmun/README.md)에 있습니다.

```sh
python3 apps/gongmun/build.py            # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.gongmunapp                    # 빠른 게이트
make verify-full.gongmunapp               # + 브라우저 시험
GONGMUN_SHOTS=/tmp/shots node apps/gongmun/tests/e2e.js   # 화면 사진도 남기기
GONGMUNAPP_RECORD=1 cargo test -p gongmunapp --test golden   # 엔진 규칙이 바뀌어 기록값을 다시 쓸 때 (바뀐 점을 읽고)
```
