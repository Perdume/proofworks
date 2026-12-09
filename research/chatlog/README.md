# research/chatlog

- `make_fixtures.py`: `apps/chatlog/tests/fixtures`의 합성 카카오톡 내보내기(PC·안드로이드·아이폰 한국어, CP949, 휴대폰 .zip, PC 영어, PC·맥 .csv, 대화가 아닌 파일)를 씁니다.
  이름·번호·내용은 모두 지어낸 것이고, 실제 대화는 개인정보라 저장소에 넣지 않습니다. 기대 표(`*.expected.tsv`)는 손으로 써서 따로 둡니다.
  모든 기대 표는 `kakaolog --tsv`로도 의심 표시까지 똑같이 나오는 것을 확인했습니다(CP949는 `iconv`로 UTF-8로 바꾼 뒤).
- `open_evidence.py`: verify-full 오라클. CLI가 쓴 증거 문서를 Python `hashlib`·`html.parser`·openpyxl·LibreOffice로 열어
  원본 해시, 줄 번호, 확인 필요 칠하기, 시트 구성을 확인합니다.
