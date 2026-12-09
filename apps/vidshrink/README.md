# apps/vidshrink: 동영상 용량 줄이기 화면

- `dist/vidshrink.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/vidshrink/dist/vidshrink.html)).
- `dist/vidshrink.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 저장은 뷰어의 downloads 기능).
- `src/`: `index.html`, `style.css`, `app.js`(목록, 목표·해상도·소리 고르기, 진행 막대, 취소, 다시 하기, 받기),
  `glue.js`(WASM 호출), `engine.js`(WASM 모듈의 파일 읽기, WebCodecs 디코드 → 크기 줄이기 → H.264 부호화, 결과 조립).
  `glue.js`와 `engine.js`는 한 `<script>`로 들어가 Web Worker의 소스도 됩니다. `build.py`가 이것들과
  `crates/vidshrink`의 WASM을 한 파일로 묶습니다.
- `tests/`: 2초짜리 픽스처 7개(`research/vidshrink/make_fixtures.sh small`이 만듦), Node 시험(`dist.test.js`),
  Playwright 시험(`e2e.js`, 큰 픽스처는 `make_fixtures.sh big`이 `target/vidshrink-work`에 만듦).

쓰는 법과 보장하는 것은 [crates/vidshrink/README.md](../../crates/vidshrink/README.md)에 있습니다.

```sh
python3 apps/vidshrink/build.py        # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.vidshrink                  # 빠른 게이트
make verify-full.vidshrink             # + 브라우저에서 실제로 줄이고 ffprobe·ffmpeg로 판정
```
