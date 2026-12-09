# research/vidshrink

- `make_fixtures.sh small DIR`: `apps/vidshrink/tests/fixtures`의 2초 클립 7개를 ffmpeg 6.1.1로 만든다
  (land: H.264 B-프레임 + AAC, portrait: `-display_rotation 90`, vfr: QuickTime·시간 단위 600·7장마다 1장 빠진 고르지 않은 간격,
  silent: 소리 없음, hevc: HEVC `hvc1` + AAC, frag: 조각 MP4, trim: `-ss 0.5 -c copy`로 GOP 중간에서 시작하는 편집 목록).
- `make_fixtures.sh big DIR`: 브라우저 게이트용 휴대폰 크기 영상 4개(커밋하지 않음, 약 80 MB, 4 vCPU 35초):
  big-1080(1080p 30초, 필름 잡티로 12 Mb/s, AAC 128k), big-portrait(1080p 저장, 회전 90, 10초),
  big-vfr(720p QuickTime 가변 프레임, 10초), big-silent(720p 소리 없음, 10초).
- `oracle.py`: Rust·JS 코드와 독립적으로 ffprobe·ffmpeg로 판정한다.
  `--identity DUMP FIXTURES`는 cargo 시험이 쓴 항등 배치(원본 표본을 그대로 다시 넣은 결과)가 원본과 같은 표시 시각·소리 패킷·회전을
  갖고 깨끗이 풀리는지, `--result 원본 결과 [--limit 바이트] [--mute]`는 브라우저 결과가 H.264(+원본이 AAC면 AAC)이고
  소리 패킷이 MD5까지 같으며 길이 차가 한 프레임 이내, 푼 프레임 수가 같고, 회전이 같고, 상한 이하이며 `ffmpeg -v error -f null`이 조용한지.

브라우저에서 확인한 사실(Playwright Chromium, HeadlessChrome, 2026-12-09):

| 무엇 | 결과 |
|---|---|
| 비트레이트 정확도 (1080p 잡티 영상 10초 → H.264, 소프트웨어) | 720p 2 Mb/s 목표: 1,989 kb/s(VBR)·1,990 kb/s(CBR), 1080p 4 Mb/s: 3,983, 480p Baseline 0.8 Mb/s: 800. 오차 1% 이내 |
| 속도 (같은 영상 300프레임) | 디코드 → 캔버스 축소 → 부호화 2.7초, 인코더가 직접 축소 1.4초. 1080p 30초(900프레임) → 720p 전체 4.2초 |
| 인코더 직접 축소 | 프레임 크기가 설정과 다르면 Chromium 인코더가 줄여서 부호화(ffprobe로 1280×720 확인). 실패하면 화면이 캔버스 축소로 다시 함 |
| HEVC | `VideoDecoder.isConfigSupported({codec: 'hvc1…'})`가 false |
| 내려받기 이름 | 리눅스 Chromium은 로캘이 UTF-8이 아니면 한글 파일 이름을 "download"로 바꾼다. e2e는 `LANG=C.UTF-8`로 띄운다 |
| 소리 복사 | AAC 부호화는 이 Chromium에서 불가(P22)이지만 원본 표본을 그대로 옮기므로 필요 없음 |

```sh
research/vidshrink/make_fixtures.sh small apps/vidshrink/tests/fixtures
research/vidshrink/make_fixtures.sh big target/vidshrink-work
python3 -I research/vidshrink/oracle.py --result 원본.mp4 결과.mp4 --limit 10000000
```
