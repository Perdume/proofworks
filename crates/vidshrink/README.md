# vidshrink · 동영상 용량 줄이기

과제·공모전·보험 청구 제출의 용량 제한, 메일·메신저 전송 제한 때문에 휴대폰 동영상을 줄여야 할 때,
영상을 어디에도 올리지 않고 브라우저 안에서 줄이는 안올림 제품입니다. 무료 웹 도구는 업로드형에
크기·워터마크 제한이 있고, 인코더 프로그램은 회사·학교 PC에 설치할 수 없으며, 아이·가족 영상은 올리기 꺼림칙합니다.

- **오프라인 HTML 한 파일**: [`apps/vidshrink/dist/vidshrink.html`](../../apps/vidshrink/dist/vidshrink.html)
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/vidshrink/dist/vidshrink.html), 326 KB).
  내려받아 더블클릭하면 인터넷 없이 동작하고, 외부 주소가 하나도 없으며 CSP가 모든 네트워크 요청을 막습니다.
  `file://`로 열어도 보안 문맥이라 WebCodecs가 켜집니다.
- **CLI**: `vidshrink plan 영상.mp4 --size 10`(무엇을 할지), `vidshrink check 원본.mp4 결과.mp4 --size 10`(약속을 지켰는지).
  다시 압축 자체는 브라우저(WebCodecs)가 하므로 CLI는 계획과 점검을 맡습니다.

## 나눠 맡기

| 누가 | 무엇을 |
|---|---|
| 브라우저 WebCodecs | 원본 영상 풀기(`VideoDecoder`), 크기 줄이기(인코더가 직접, 안 되면 `OffscreenCanvas`), H.264 압축(`VideoEncoder`). 그래픽 하드웨어를 쓰는 경우가 많음 |
| [mp4kit](../mp4kit) | MP4·MOV 읽기(조각 MP4 포함, FFmpeg와 같은 표시 시각·편집 목록), 앞에 색인(moov)이 오는 MP4 쓰기, 소리를 바이트 범위로 복사 |
| vidshrink | 어떤 트랙을 쓸지, 목표에 맞는 설정(비트레이트·해상도·H.264 레벨), 새 프레임 + 원본 소리를 한 파일로 배치, 결과 점검 |

원본 파일과 소리 데이터는 WebAssembly 메모리를 거치지 않습니다. 엔진은 파일의 상자 머리·`moov`·`moof`만
가져오기 함수(`vidshrink.src_read`)로 읽고, 결과는 "이 바이트들 + 원본 파일의 이 범위 + 압축된 영상의 이 범위"라는
목록으로 돌려줍니다. 화면은 그 목록을 `File.slice`와 `Blob`으로 이어 붙여 내려받게 합니다.

## 무엇을 보장하나

| 약속 | 어떻게 | 게이트 |
|---|---|---|
| **n MB 이하** | 1 MB = 1,000,000바이트. 목표의 96%에서 소리 몫과 색인 몫(프레임당 20바이트 등 위에서 어림)을 빼고 영상 길이로 나눠 비트레이트를 정함. 넘으면 넘친 만큼 낮춰 한 번 더, 그래도 넘으면 해상도 한 단계 낮추기를 제안 | e2e: 1080p 30초 45.9 MB → 10 MB 목표에 9.54 MB(720p 자동, 한 번에, 4.2초), 세로·가변 프레임 영상 4 MB 목표, 인공물 페이지 2 MB 목표 |
| **소리는 원본 그대로** | AAC(그리고 Opus 등 쓸 수 있는 모든 소리)는 다시 압축하지 않고 원본의 표본을 바이트 범위로 복사, 편집 목록(AAC 앞부분 건너뛰기)도 그대로 | ffprobe 패킷별 MD5·pts·dts·크기·플래그가 원본과 같음, `vidshrink check`가 표본 바이트를 비교 |
| **길이와 장면** | 원본의 모든 표시 프레임을 FFmpeg 시간표 그대로의 시각에 둠. 원본 시간 단위를 유지해 가변 프레임 간격도 틱 단위로 같음. 첫 프레임이 늦게 시작하면 빈 편집으로 지연을 보존, B-프레임 순서가 오면 디코드 시각을 표시 시각 순으로 당겨 맞춤 | ffmpeg가 푼 프레임 수가 원본과 같고 길이 차 ≤ 1프레임(실측 0), 원본 표본을 그대로 다시 넣은 항등 결과는 ffprobe 표시 시각이 원본과 같음 |
| **회전 유지** | 원본 `tkhd` 회전(0·90·180·270)을 새 트랙에 그대로, 화면은 저장 방향 그대로 줄임 | ffprobe `rotation` 같음 |
| **앞에 색인** | mp4kit faststart: `ftyp` `moov` `mdat`, 4 GB 넘으면 `co64` | `check`의 `index-at-end` |
| **HEVC는 될 때만** | `VideoDecoder.isConfigSupported`로 미리 판별, 못 풀면 이유와 "설정 → 카메라 → 포맷 → 높은 호환성" | e2e: 이 Chromium(HEVC 불가)에서 안내가 보이고 시작 단추가 꺼짐 |
| **안 올림** | 네트워크 코드 없음, 단독판 CSP `default-src 'none'` | e2e: 요청 0건, 콘솔 오류 0 |

위치(GPS)·기종 같은 `udta`/`meta` 정보, 자막·시간 코드 트랙은 결과에 담지 않습니다.

## 계획 (plan)

| 목표 | 해상도 "자동" | 비트레이트 |
|---|---|---|
| 용량 | 원본·1080·720·480 중 화소당 0.045비트 이상 받는 가장 큰 단계 | (목표 × 0.96 − 소리 − 색인) × 8 ÷ 길이, 원본 영상 비트레이트의 95%를 넘지 않음 |
| 화질 높게/보통/낮게 | 1080p 이하 | 화소당 0.10 / 0.065 / 0.04비트 × 가로 × 세로 × fps |

화소당 0.012비트 아래(그 해상도에서 덩어리져 보이는 선)면 `too_small`과 함께 그 해상도에서 되는 최소 목표를,
원본이 이미 목표보다 작으면 `already_small`을, 화질 단계가 원본의 90% 이상이면 `low_gain`을 돌려줍니다.
H.264 코덱 문자열은 크기·초당 매크로블록·비트레이트로 고른 가장 낮은 레벨의 High → Main → Baseline 순서이고,
화면은 `VideoEncoder.isConfigSupported`가 받는 첫 번째를 씁니다.

## CLI

```text
vidshrink info FILE... [--json]
vidshrink plan FILE [--size MB | --quality high|medium|low]
               [--res auto|original|1080|720|480] [--mute] [--json]
vidshrink check ORIGINAL RESULT [--size MB] [--json]
```

```console
$ vidshrink info big-portrait.mp4
big-portrait.mp4: 10.0 s, avc1.640028 1080×1920 (stored 1920×1080, turned 270°), 30.00 fps, 13.94 Mb/s, sound mp4a.40.2 48000 Hz 2 ch, 17593372 bytes
$ vidshrink plan big-1080.mp4 --size 10
big-1080.mp4: 1280×720 H.264 at 2425 kb/s, about 9.6 MB (from 45.9 MB); try avc1.64001f / avc1.4d001f / avc1.42001f
```

(`big-*`는 `research/vidshrink/make_fixtures.sh big`이 만드는 게이트 영상입니다.)

종료 코드: 0 문제 없음, 1 영상이 아님(info)·목표가 너무 작음(plan)·약속을 어김(check), 2 사용 오류·읽을 수 없는 파일.
`--json`은 [CLI.md](../../CLI.md)의 JSON Lines(`input`, `ok`, `findings` 뒤에 보고서).

## WebAssembly

`op_inspect`(파일 → 정보 JSON + 영상 패킷 표: 32바이트 행, 오프셋·pts·크기·길이·플래그·표본 번호),
`op_plan`(정보 + 목표 → 설정), `op_mux`(새 프레임 표: 24바이트 행 + 인코더 설정 → 부분 목록 + 머리 바이트).
파일은 가져오기 `vidshrink.src_size() -> f64`, `vidshrink.src_read(offset: f64, ptr, len) -> u32`로 읽습니다.
작업자(Web Worker)에서는 `FileReaderSync`가 바로 답하고, 작업자를 쓸 수 없는 곳에서는 못 읽은 범위를 기억했다가
비동기로 읽고 다시 부르는 길(`engine.js`)로 같은 결과를 냅니다(게이트가 두 길 모두 확인).

## 게이트

`make verify.vidshrink`(4 vCPU 약 30초, 캐시가 있으면 4초): 위생, `cargo test`(커밋된 2초 클립 7개: B-프레임 H.264+AAC,
회전 90, QuickTime 가변 프레임, 소리 없음, HEVC, 조각 MP4, 중간에서 시작하는 편집 목록; 항등 배치가 표시 시각·회전·소리
바이트를 지키고 두 번째 배치가 같은 파일, B-프레임 순서와 시작 지연, 계획 산수, 잘린·짧게 읽히는·변조된 파일 5,600개에 패닉 없음,
CLI), wasm32 빌드, dist 확인, Node 시험(커밋된 페이지와 새 빌드의 엔진: info·plan이 네이티브 CLI와 같고 항등 배치가
네이티브와 바이트 단위로 같으며 `vidshrink check` 통과), ffmpeg가 있으면 항등 배치 6개의 ffprobe 오라클.

`make verify-full.vidshrink`(약 90초): + Playwright e2e 10건(위 표), 결과마다 `research/vidshrink/oracle.py`의 ffprobe·ffmpeg 판정.

## 다루지 않는 것

- WebM·AVI·MKV 입력(mp4kit이 MP4·MOV만 읽음), H.264 외 출력.
- 해상도 위에서 프레임률 줄이기(60fps는 60fps 그대로), 두 번 돌리는 정밀 비트레이트 맞추기.
- HDR(10비트) 영상의 색 정보: 브라우저가 풀 수 있으면 8비트 H.264로 다시 압축됩니다.
- 화면 비율이 정사각형이 아닌 화소(`pasp`): 저장된 크기 그대로 줄입니다.
