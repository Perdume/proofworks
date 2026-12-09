# research/cfbkit

`crates/cfbkit`의 오라클과 시험 자료 스크립트. 오라클은 이 환경에 이미 설치된 것만 쓴다:
LibreOffice(`import uno`), openpyxl, cryptography. 공개 시험 파일은 저장소에 넣지 않고 SHA-256으로 고정해 내려받는다.

| 파일 | 하는 일 |
|---|---|
| `lo.py` | LibreOffice 한 프로세스를 띄워 쓰는 도우미: 자기 복합 문서 판독기(`com.sun.star.embed.OLESimpleStorage`)로 스트림 목록(경로·크기·SHA-256), 파일 열기(암호), CSV·글자로 저장 |
| `pycfb.py` | 명세만 보고 짠 독립 Python 작성기·판독기. cfbkit과 다른 배치(디렉터리 먼저, FAT 맨 뒤, 형제를 오른쪽 사슬로, 버전 3·4) |
| `agile.py` | P16b(`research/nondev/probes6/p16b_agile_write.py`)의 Agile 암호 걸기를 함수로, 최소 `.xlsx` 작성기 |
| `make_fixtures.py` | `crates/cfbkit/tests/data`의 고정 파일과 `expected.tsv`(LibreOffice가 본 목록)를 만든다. 손으로 가끔 돌린다 |
| `samples.tsv`, `fetch_samples.sh 폴더` | 공개 시험 파일 6개(Apache POI, olefile, msoffcrypto-tool)를 내려받고 SHA-256 확인 |
| `gate.py cfbkit 시험파일폴더 작업폴더` | verify-full의 실물 대조 105개 검사(아래) |

```sh
make -C crates/cfbkit verify-full     # 빠른 게이트 + gate.py + 퍼징 50만 건
```

`gate.py`가 보는 것:

1. 목록: 공개 시험 파일과 지금 LibreOffice가 만든 `.xls`·`.doc`·`.ppt`·암호 `.xlsx`·10 MB `.xls`를 cfbkit(`extract`)이
   LibreOffice와 같은 경로·크기·SHA-256으로 읽는다. 고정 파일은 `expected.tsv` 그대로 읽힌다(LibreOffice 쪽 변화 감지).
2. 다시 쓰기: 위 파일마다 `cfbkit rewrite` → LibreOffice와 pycfb가 원본과 같은 목록으로 읽고, LibreOffice가 같은 내용으로
   연다(`.xls` CSV, `.doc` 본문, `.ppt` 슬라이드 글자, 암호 파일은 암호로). 다시 쓴 것을 또 쓰면 같은 바이트.
3. 처음부터 쓰기(`cfbkit pack`): 작은 스트림만(.doc), 큰 스트림만(Workbook만 남긴 .xls), 섞임(.xls), 저장소 중첩(Word가 만든
   암호 .docx를 암호로), 7 MB 이상 DIFAT(.xls, P16b 방식 Agile 암호 .xlsx), 작은 Agile 암호 파일(두 스트림 모두 미니 스트림),
   합성 트리(8단, 형제 300개, 빈 저장소·빈 스트림, 윈도 파일 이름에 못 쓰는 글자), 10 MB 합성 파일. 암호 파일은 틀린 암호를 거부하는지도.
4. 빠른 게이트가 SHA-256을 고정한 출력(`target/cfbkit-written/*.cfb`)을 LibreOffice가 쓴 그대로 읽는다.

LibreOffice 24.2의 `OLESimpleStorage`는 4096바이트 섹터 파일을 읽지 못한다(머리글 버전과 상관없이). 그래서 버전 4 확인은
pycfb 판독기와, 같은 내용의 512·4096 짝(`BlockSize512.zvi`/`BlockSize4096.zvi`)으로 한다.
