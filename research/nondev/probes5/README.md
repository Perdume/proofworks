# 5회차 프로브

- `p14_pdfpass.py`: JPEG(RGB·그레이·CMYK)·PNG를 재인코딩 없이 넣은 PDF를 손으로 짜고, pypdf로 꺼낸 바이트가 원본과 같은지, poppler가 여는지 확인. 필요: Pillow, pypdf, poppler(`pdfinfo`, `pdftoppm`).
- `p15_kakao.py`: 합성 카톡 대화를 세 형식으로 쓰고 판독하는 왕복 시험, 그리고 붙여 넣은 대화로 생기는 모호성 측정. 실제 대화는 쓰지 않는다.

실행: `python3 p14_pdfpass.py` (현재 폴더에 p14.pdf, pp-*.png를 만든다), `python3 p15_kakao.py`.
