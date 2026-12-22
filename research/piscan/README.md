# piscan 연구 자료

- `gen_cases.py cases --out DIR`: 게이트가 쓰는 합성 파일 29개와 `manifest.tsv`(심은 값의 개수: 확실·확인 필요 주민·외국인등록번호, 그 밖의 종류, 상태와 이유). 커밋본은 `cases/`. 숫자는 모두 지어낸 값이다.
  다른 프로그램이 쓴 파일이다: openpyxl(엑셀), reportlab(PDF, 한글 CID 글꼴), pypdf(빈 암호·`1234` 암호 PDF), Info-ZIP(`zip -P 1234`, ZipCrypto), LibreOffice(.xls, .doc, .odt). HWPX는 doctext의 표본 `hx-00.hwpx`에 문단을 넣어 만든다.
- `gen_cases.py bulk --out DIR`와 `check-bulk --bin piscan --dir DIR`: 탐침 P28(`research/nondev/probes9/p28_piscan.py`)의 폴더 600개(xlsx·docx·hwpx·CP949 csv·txt·pdf, 20%에 주민등록번호, 나머지에 880 바코드·13자리 주문번호)를 같은 방식으로 다시 만들어 실제 엔진으로 잰다. 심은 값을 모두 찾고 '확실' 오탐 0을 요구한다.
- 필요한 것: `requirements.txt`(가상환경 권장: `python3 -m venv target/piscan-venv && target/piscan-venv/bin/pip install -r research/piscan/requirements.txt`), `zip`, `soffice`.
