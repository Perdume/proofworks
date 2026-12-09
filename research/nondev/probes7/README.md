# 7회차 프로브: PDF·동영상 용량 줄이기, 한글 .hwp

이 환경에 이미 설치된 것만 쓴다(Pillow, poppler, Playwright Chromium, Node). 빈 작업 폴더에서:

```sh
W=$(mktemp -d); P=$PWD; cd "$W"
sh $P/fetch_fx.sh fx && python3 $P/p20_hwp5.py fx/sample-5017.hwp fx/sample-5017.xhtml   # P20
python3 $P/p21_pdfshrink.py $P/../probes5                                                # P21 (5회차 p14의 PDF 작성 함수 사용)
node $P/p22_webcodecs.js                                                                 # P22
node $P/p23_mp4.js rec.mp4 && ffprobe -v error -show_entries stream=codec_name rec.mp4  # P23
```

- `p20_hwp5.py`: HWP 5.0 본문 추출(6회차 p16의 CFB 판독기 재사용) → pyhwp HTML과 글자 비교.
- `p21_pdfshrink.py`: 300dpi 컬러 스캔 모양 PDF를 150dpi 흑백 q70으로 다시 짠 크기, 빈 쪽 판별 지표.
- `p22_webcodecs.js`: Chromium WebCodecs 코덱 지원표와 H.264 부호화 속도(localhost와 file:// 모두 보안 문맥).
- `p23_mp4.js`: ffmpeg 없이도 MediaRecorder로 MP4 픽스처를 만들 수 있는지(조각 MP4가 나옴). 이 환경엔 ffmpeg 6.1.1도 있다.
