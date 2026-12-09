# research/hwp5read

`crates/hwp5read`의 오라클과 시험 자료 스크립트. 문서 파일은 저장소에 넣지 않는다.

| 파일 | 하는 일 |
|---|---|
| `fetch_sample.sh 폴더` | 공개 시험 파일(pyhwp 샘플 `sample-5017.hwp`와 pyhwp가 만든 XHTML)을 내려받고 SHA-256 확인 |
| `compare_xhtml.py 출력.txt 기준.xhtml [최소]` | 공백과 옛한글 자리(내 쪽 PUA, 기준 쪽 첫가끝 자모 묶음)를 뺀 글자 일치 비율 |
| `find_pairs.py 끝쪽 [시작쪽]` | korea.kr 보도자료 목록에서 .hwp와 .pdf가 함께 붙은 보도자료 찾기(corpus.tsv를 만들 때 씀) |
| `corpus.tsv` | 보도자료 24건: 내려받기 번호, SHA-256, 기대(read/refused), 최소 비율, 메모 |
| `fetch_corpus.py 폴더` | corpus.tsv 문서를 내려받고 SHA-256 확인(있으면 건너뜀) |
| `compare_pdf.py 출력.txt 문서.pdf [--raw] [--show N]` | pdftotext와 비교: 순서·이동·근처 세 비율 |
| `run_corpus.py hwp5read 폴더` | 문서마다 비교하고 최소 비율·거절 여부로 판정 |

```sh
make -C crates/hwp5read verify-full     # sample + corpus + 퍼징 50만 건
```

비율 정의(모두 `2*M/(a+b)`, NFKC·공백·쪽 번호 줄·탭 채움 점선 제거 뒤):

- 순서: 한 번씩만 나오는 16글자 조각을 닻으로 잡은 최장 공통 부분열 근사(닻 사이는 difflib).
- 이동: 순서 + 남은 글자끼리 다시 맞춘 4자 이상 덩어리(세 번까지). 글상자·표가 PDF에서 다른 차례로 나오는 경우.
- 근처: 이동 + 남은 글자 중 정렬이 가리키는 자리에서 200자 안에 같은 글자가 남아 있으면 일치.
  PDF가 숫자·문장부호를 다른 글꼴·기준선으로 찍어 pdftotext가 줄을 따로 세우는 경우(`(12)3` → `()123`).
