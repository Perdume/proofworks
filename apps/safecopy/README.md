# apps/safecopy: 신분증 사본 안전하게 화면

- `dist/safecopy.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/safecopy/dist/safecopy.html)).
- `dist/safecopy.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 저장은 뷰어의 downloads 기능).
- `src/`: `index.html`, `style.css`, `app.js`(네 모서리 펴기, 칸 틀과 칸 편집, 워터마크, 받기 전 검사, 검사만), `glue.js`(WASM 호출).
  `build.py`가 이것들과 `crates/safecopy`의 WASM을 한 파일로 묶습니다.
- `tests/`: Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`). 시험 자료는 `crates/safecopy/tests/data`에 있습니다.

쓰는 법과 보장하는 것은 [crates/safecopy/README.md](../../crates/safecopy/README.md)에 있습니다.

```sh
python3 apps/safecopy/build.py          # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.safecopy                    # 빠른 게이트
make verify-full.safecopy               # + 시험 자료 확인, 파이썬 오라클과 브라우저 시험
```
