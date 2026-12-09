# apps/renamer: 파일 이름 정리 화면

- `dist/renamer.html`: 비개발자용 단독 파일. 내려받아 더블클릭하면 인터넷 없이 동작합니다
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/renamer/dist/renamer.html)).
  크롬·엣지는 고른(또는 끌어 놓은) 폴더에서 바로 이름을 바꾸고, 다른 브라우저는 이름 바꾼 사본을 zip으로 줍니다.
- `dist/renamer.artifact.html`: 같은 화면에서 CSP 메타만 뺀 판(Claude 아티팩트 뷰어용, 저장은 뷰어의 downloads 기능).
  뷰어 안(다른 출처의 틀)에서는 폴더 고르기가 막혀 있어 사본 zip 경로만 보입니다.
- `src/`: `index.html`, `style.css`, `app.js`(폴더·파일 읽기, 사진 앞부분으로 찍은 날짜, 규칙 줄 편집, 명단·대응표, 미리 보기 표,
  폴더에서 바꾸기·되돌리기, 저장한 목록으로 되돌리기, zip 엮기, 예시), `glue.js`(WASM 호출, 조각 CRC `renamerCrc`, 단계 실행기
  `renamerRun`과 되돌리는 단계 `renamerBack`: 페이지와 Node 시험이 같은 코드를 씀). `build.py`가 이것들과 `crates/renamer`의
  WASM을 한 파일로 묶습니다.
- `tests/`: 표 픽스처(`fixtures/`, `research/renamer/make_fixtures.py`가 만듦: 제목 줄이 있는 명렬표 .xlsx, 대응표 .xlsx와
  CP949 CSV), 기대값(`golden.json`: fname 사례와 무작위 요청, 그 계획·미리 보기·되돌리기 CSV·실행 뒤 이름;
  `RENAMER_BLESS=1 cargo test -p renamer --test gate`가 씀), Node 시험(`dist.test.js`), Playwright 시험(`e2e.js`).

쓰는 법과 보장하는 것은 [crates/renamer/README.md](../../crates/renamer/README.md)에 있습니다.

```sh
python3 apps/renamer/build.py      # dist 두 판 다시 만들기 (엔진이나 화면을 고친 뒤)
make verify.renamer                # 빠른 게이트
make verify-full.renamer           # + LibreOffice·zipfile 오라클과 브라우저 시험
```

브라우저 시험은 폴더 고르기 창을 띄울 수 없어서, `showDirectoryPicker`가 출처 전용 파일 시스템(OPFS)의 폴더를 돌려주게 하고
페이지를 localhost에서 엽니다(file://에서는 OPFS가 막힘). 그 밖의 경로(이름 바꾸기, 되돌리기, 목록으로 되돌리기)는 실제
페이지 코드 그대로입니다.
