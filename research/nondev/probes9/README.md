# 9회차 프로브: PDF 글자·표 꺼내기, 폴더 속 개인정보 파일 찾기, 명단으로 문서 채우기

모두 이 환경에 이미 있는 것만 쓴다(Python 3.13 + pypdf·openpyxl·reportlab, LibreOffice, poppler, Node 22 + Playwright Chromium, 저장소의 `kpii` CLI).
스크립트 폴더와 결과 폴더를 나눠 `python3 -I`로 돌린다. 한글 경로를 쓰는 Chromium 시험은 `LANG=C.UTF-8`이 필요하다(로캘이 없으면 렌더러가 멈춘다).

```sh
S=/tmp/p9 && mkdir -p $S && cd $S && export LANG=C.UTF-8 LC_ALL=C.UTF-8
sh <repo>/research/nondev/probes9/fetch_fx.sh $S/dl                 # 공개 한컴 PDF 3개(234쪽), 저장소에는 넣지 않음
python3 -I <repo>/research/nondev/probes9/mk9.py $S/fx              # 합성 PDF 7개 + truth.json (LibreOffice·reportlab·손으로 짠 PDF)
python3 -I <repo>/research/nondev/probes9/p26_pdftext.py $S/fx $S/dl
python3 -I <repo>/research/nondev/probes9/p27_pdftable.py $S/fx
cargo build --release -p kpii                                        # 저장소 루트에서
python3 -I <repo>/research/nondev/probes9/p28_piscan.py <repo>/target/release/kpii $S/pc <견본.hwpx>
node <repo>/research/nondev/probes9/p28b_folder.js <파일 3,000개 폴더>
python3 -I <repo>/research/nondev/probes9/p29_tplfill.py $S/tf <견본.hwpx>
```

`<견본.hwpx>`는 hwpxwrite 스레드가 만든 `견본-기본.hwpx`(프로젝트 파일 `nondev/hwpxwrite/`)다.

- `p26_pdftext.py`: 내용 스트림 해석기(어휘 분석, 그래픽·글자 상태, Tj/TJ/'/", Tz·Tc·Tw, 폼 XObject, ToUnicode CMap, 미리 정의된 UniKS-UCS2-H, Differences 인코딩, 표준 14 글꼴 폭)로 글자와 위치를 꺼내 줄로 묶는다. 겹쳐 찍은 같은 글자(한컴 PDF의 굵게·그림자 흉내)는 하나만 남긴다. 객체 배관(xref·압축 풀기)만 pypdf에 맡긴다. pdftotext와 글자·낱말 일치율, 정답 문장 재현율, 처리 속도를 출력.
- `p27_pdftable.py`: P26의 글자 위치와 선으로 표를 되살린다. 선이 있으면 선 격자, 없으면 여러 줄에서 반복되는 왼쪽·오른쪽 정렬선(닻)으로 열을 정한다. 엑셀 → LibreOffice PDF, reportlab 거래내역 PDF로 왕복해 원래 칸과 비교.
- `p28_piscan.py`: 합성 파일 600개(xlsx·docx·hwpx·csv(cp949)·txt·pdf, 20%에 주민번호, 음성 파일에는 880 바코드·13자리 주문번호·사업자번호)를 형식별로 글자만 꺼내 `kpii scan`에 넣는다. 파일 단위 재현율·오탐을 "모두"와 "확실(구분자·표 머리글)" 두 단계로 출력.
- `p28b_folder.js`: `<input webkitdirectory>`로 폴더(한글 하위 폴더 포함) 통째로 고른 뒤 파일 3,000개를 읽는 속도.
- `p29_tplfill.py`: 워드가 실제로 남기는 쪼갬(맞춤법 표시·책갈피·서식 바뀜)으로 `{{이름}}`이 여러 글자 묶음에 걸친 .docx 양식과, 글자 모양 번호가 다른 run에 걸친 .hwpx 양식으로 300명분을 만든다. LibreOffice로 열어 확인하고, 묶음별로만 바꾸는 단순 방식과 비교. `&`·`<>`가 든 이름 36명으로 XML 이스케이프 확인. 한글 미리보기(`Preview/PrvText.txt`)를 새로 쓰지 않으면 양식 글자가 남는 것도 확인.
- `mk9.py`, `docxmini.py`, `lo_multi.py`: 고정 파일 생성기, 최소 .docx 작성기, LibreOffice 여러 파일 변환.
