# research/fairdraw

- `spec_cases.py`: drawproof SPEC.md 예시의 입력(사람이 적은 그대로)을 화면이 보내는 계획 JSON으로 옮겨
  `crates/fairdraw/tests/data/spec-cases.json`에 쓴다(`--check`는 verify-full의 drift).
- `make_fixtures.py`: openpyxl로 엑셀 명단(숨은 시트 포함), CP949 CSV, 동·호 CSV 픽스처를 만든다.
- `crosscheck.py`: fairdraw CLI가 만든 기록(모든 방법, 새 비밀)을 독립 Python 참조 구현(`research/drawproof/drawproof_ref.py`)이 검증하고,
  명단 한 줄을 바꾼 기록은 거부하는지 본다.
