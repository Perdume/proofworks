# CANDIDATES-NONDEV-7 — 7회차: 용량 줄이기와 한글 파일, 도구 3개, 작업 5개

2026-12-09. 6회차(`CANDIDATES-NONDEV-6.md`)에 이어 분야 제한 없이 골랐다. 이번 회차는 사람들이 가장 자주 검색하는 **용량 줄이기**를 다룬다. 스캔 PDF와 휴대폰 동영상이 대상이다.
그리고 doctext(R3-02)가 일부러 비워 둔 **옛 바이너리 한글 .hwp**를 채운다. 공통 규칙은 `CANDIDATES-NONDEV.md` §5, 실측은 `research/nondev/probes7/`.

## 결론

| 순위 | 제품 | 누구의 어떤 문제 | 경쟁이 비워 둔 자리 | 근거·실측 |
|---|---|---|---|---|
| 1 | **PDF 용량 줄이기·스캔 정리** | 복합기 300dpi 컬러 스캔이 쪽당 수 MB라 제출 시스템(대개 10MB)에 안 올라감 | iLovePDF·Smallpdf는 업로드형에 횟수 제한, 알PDF 등은 설치형. 스캔 서류는 신분증·증명서 | P21: 합성 스캔 6쪽 4.22MB를 150dpi 흑백 q70으로 1.14MB(27%), poppler 렌더 정상. 빈 쪽은 어두운 화소 비율로 갈림(실제 스캔 잡티로 문턱 조정 필요) |
| 2 | **동영상 용량 줄이기** | 과제·공모전·보험 제출 용량 제한, 메신저 전송 제한 | 무료 웹 도구(Movavi·CapCut 온라인 등)는 업로드형에 워터마크·크기 제한, 인코더 프로그램은 설치형. 가족 영상은 올리기 꺼림칙 | P22: 이 Chromium의 WebCodecs가 H.264·VP8·VP9·AV1 부호화·복호화를 지원하고, file://에서도 보안 문맥이라 켜짐. 720p 60프레임 353~419ms(소프트웨어). **AAC 부호화와 HEVC는 안 됨** → 소리는 원본 복사, HEVC는 브라우저가 될 때만 |
| 3 | **한글 .hwp → HWPX·워드·텍스트** | 맥·휴대폰에서 받은 .hwp를 고치거나 옮겨 써야 함 | 한컴 뷰어는 설치형에 보기 전용, 웹 변환기는 업로드형. 개발자용 라이브러리(hwplib, hwp2md 등)는 있으나 비개발자용 오프라인 변환기는 없음 | P20: 명세만 보고 짠 추출이 공개 샘플에서 pyhwp HTML과 글자 일치 0.944. 차이는 **한컴 옛한글 PUA**(U+F53A=ᄒᆞᆫ) 4곳과 1곳 |

## 레드팀 메모

- **한글 파일의 "AI에 넣기" 수요는 줄었다.** 제미나이(2025-12)와 챗GPT(2026-04)가 .hwp를 직접 읽는다. 그래서 순위를 3위로 두었다. 남는 수요는 두 가지다. 하나는 그런 서비스에 올릴 수 없는 내부·개인정보 문서이고, 다른 하나는 고쳐 쓸 수 있는 형식(HWPX·DOCX)으로 바꾸는 일이다.
- **배포용 한글 문서는 풀지 않는다.** 복사·인쇄 제한을 건 문서다. 키가 파일 안에 있어도 내용을 꺼내지 않는다. 6회차의 "여는 암호 없이 PDF 권한 제한을 벗기지 않는다"와 같은 선이다.
- **옛한글 PUA 표의 출처.** 표를 쓰려면 라이선스가 분명한 출처(KS X 1026-1 부속서 등)가 필요하다. 못 구하면 PUA 글자를 그대로 두고 경고만 한다.
- **동영상의 한계를 화면에 적는다.** 브라우저가 디코드 못 하는 코덱(이 환경의 HEVC)은 미리 판별해 이유와 아이폰 설정 안내를 보여 준다. AAC 부호화가 없어도 원본 소리를 그대로 복사하면 되므로 화질 손실이 없다.
- **PDF 용량 줄이기는 글자·벡터를 건드리지 않는다.** 그림만 다시 부호화한다. 마스크가 있는 그림과 드문 색공간은 건너뛰고, 건너뛴 수를 보여 준다. 엔진 쪽 요구(그림 목록·꺼내기·바꿔 넣기)는 5회차 R5-02(pdfpages) 브리프에 "그림 API" 절로 더했고, 그 스레드에 알렸다(아직 실행 환경 대기 중이라 시작 전에 반영된다).
- **오라클.** 이 환경에 ffmpeg 6.1.1·ffprobe(libx264, libx265, aac)가 있다. 동영상 게이트는 이것으로 픽스처를 만들고 결과를 검사한다. 크롬 MediaRecorder도 MP4를 쓰지만 조각 MP4(moof/trun)로 쓰므로, 엔진은 그 형식도 읽어야 한다(P23).
- 이름 충돌 없음: `crates/`에 mp4kit·vidshrink·pdfshrink·hwp5read·hwpconv가 없다(2026-12-09 main 기준).

## 실측 (research/nondev/probes7/)

| 프로브 | 결과 |
|---|---|
| P20 `p20_hwp5.py` | 공개 샘플 `sample-5017.hwp`(HWP 5.0.1.7, 압축, 40 KB): CFB 스트림 12개, 문단 글 레코드 19개(표 칸 안 수준 3까지), 0.9~1.2 ms. pyhwp가 같은 파일로 만든 HTML과 공백 뺀 글자 일치 **0.944**(251자 대 264자), 차이는 PUA 옛한글 4곳(U+F53A ↔ ᄒᆞᆫ)과 "표끝" 1곳 |
| P21 `p21_pdfshrink.py` | A4 300dpi 컬러 q95 스캔 모양 6쪽 4.22 MB → 쪽 그림만 150dpi 흑백 q70으로 1.14 MB(**27%**). 두 파일 모두 `pdfinfo` 6쪽, `pdftoppm` 렌더 정상. 어두운 화소 비율: 글 있는 쪽 22.7~23.2%, 빈 쪽 0.00%. 합성 그림이라 실제 스캔보다 잘 압축된다. 게이트는 실제 같은 잡티 픽스처로 |
| P22 `p22_webcodecs.js` | HeadlessChrome 158: `VideoEncoder`·`AudioEncoder` 있음(localhost와 file:// 모두 `isSecureContext` true). 부호화·복호화 가능: H.264 Baseline·High, VP8, VP9, AV1. 불가: HEVC, AAC 부호화(Opus는 가능). 720p 60프레임 H.264 부호화 353~419 ms, 285 KB |
| P23 `p23_mp4.js` | MediaRecorder `video/mp4;codecs=avc1` 지원(오디오 AAC 조합은 불가). 3초 녹화 → 조각 MP4(`moov/mvex` + `moof/traf/trun` + `mdat` 반복), ffprobe가 h264로 읽음 |

## 작업 5개와 순서

| 작업 | 크레이트 | 종류 | 기다리는 것 |
|---|---|---|---|
| R7-01 | `mp4kit` | 엔진: MP4·MOV 읽기(조각 포함)·쓰기(faststart, AAC 복사) | 없음 |
| R7-02 | `vidshrink` + `apps/vidshrink` | 앱: 동영상 용량 줄이기 | R7-01 |
| R7-03 | `pdfshrink` + `apps/pdfshrink` | 앱: PDF 용량 줄이기·빈 쪽 지우기·흑백 | R5-02(그림 API) |
| R7-04 | `hwp5read` | 엔진: .hwp 본문·표 → doctext와 같은 모형 | 없음 (입력은 R6-01 cfbkit이 연 스트림) |
| R7-05 | `hwpconv` + `apps/hwpconv` | 앱: .hwp → HWPX·DOCX·마크다운·텍스트 | R7-04, R6-01, R3-05, R3-06, zipkit |

앱 작업은 엔진이 병합되기 전엔 API 계약대로 가짜 구현으로 화면과 흐름을 먼저 만든다. 브리프 원문은 프로젝트 파일 `nondev/briefs7/`.

## 출처

- PDF 용량 줄이기 경쟁: https://www.ilovepdf.com/ko/merge_pdf (같은 도구 묶음), https://smallpdf.com/kr/merge-pdf
- 동영상 압축 경쟁: https://www.movavi.com/kr/tools/compress-video/ , https://www.capcut.com/ko-kr/tools/free-video-compressor , https://www.happyscribe.com/ko/tools/video-compressor
- 한글과 AI: 챗GPT HWP 지원(2026-04-17) https://byline.network/2026/04/17-563/ , https://www.digitaltoday.co.kr/en/view/48891/openai-chatgpt-supports-hancom-hwp-hwpx-documents
- 한글 라이브러리(개발자용): https://github.com/neolord0/hwplib , https://github.com/disjukr/hwp.js , https://docs.rs/crate/hwp2md/0.5.0
- HWP 공개 샘플: https://huggingface.co/spaces/Heartsync/HWPower (samples/sample-5017.hwp, sample-5017.html.d/)
- 명세: 한컴 "한글 문서 파일 구조 5.0"(공개), ISO/IEC 14496-12·-15, W3C WebCodecs, ISO 32000-2
