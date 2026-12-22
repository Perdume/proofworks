# labelprint: 주소 라벨·봉투 인쇄

가정통신문, 송년회 초대장, 거래처 연하장처럼 여러 곳에 우편을 보낼 때, 엑셀 주소록을 넣으면 시중 A4 라벨지나 봉투에
받는 분의 우편번호·주소·소속·이름을 **칸에 맞춰** 찍어 준다. 인쇄하기 전에 옛 6자리 우편번호, 엑셀이 지운 앞자리 0,
주소와 시·도가 맞지 않는 우편번호, 이름이 바뀌거나 옮겨 간 지역, 같은 분 두 번을 행 번호와 함께 알려 준다.
주소록은 컴퓨터 밖으로 나가지 않는다.

- 화면: [`apps/labelprint/dist/labelprint.html`](../../apps/labelprint/dist/labelprint.html)
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/labelprint/dist/labelprint.html)). 내려받아 더블클릭하면 인터넷 없이 동작한다.
- 주소록 읽기: [`xlsxread`](../xlsxread)·[`zipkit`](../zipkit)(.xlsx), [`xlslegacy`](../xlslegacy)(.xls: Excel 97-2003, 2003 XML,
  HTML 표), [`csvguard`](../csvguard)·[`hanenc`](../hanenc)(CSV·글, UTF-8·CP949·UTF-16), 화면과 주고받는 JSON [`jsonguard`](../jsonguard).
- 외부 의존 0, `#![deny(unsafe_code)]`(WASM 내보내기 모듈만 예외), wasm32 빌드.

## 흐름

1. **주소록 넣기**: 엑셀(.xlsx, .xls), CSV, 글 파일을 놓거나, 엑셀에서 복사한 칸이나 한 줄에 주소 하나씩 붙여 넣는다.
   `(04524) 서울특별시 …`, `우)04524 …`처럼 주소 안에 쓴 우편번호는 따로 떼어 낸다. 붙여 넣은 칸 안의 줄바꿈은 그 칸의 것으로 읽는다.
2. **주소록 확인**: 열 이름(우편번호, 주소·도로명주소·배송지, 상세주소·동/호수, 받는 분·이름·성명·보호자, 소속·회사·기관, 직함·직위)과
   값으로 열을 찾고, 틀렸으면 고른다. 열 이름은 마지막 말로 읽어서 전화번호·이메일 주소·메모, 보내는 사람, 동의·여부·코드·구분·관계 같은 열은
   찍지 않는다. 열 이름 위의 제목줄(`3학년 2반 학부모 주소록`)은 건너뛰고, 그 자리에 `보내는 분`·`받는 분`이라고 쓴 줄이 있으면 받는 분 쪽
   열을 쓴다. 주소 바로 옆의 이름 없는 열에 든 `101동 202호`는 상세주소로 읽는다. 아래 알림을 행 번호와 함께 보여 준다.
3. **용지와 모양**: 라벨지(아래 표), 봉투, 또는 자로 잰 라벨지. 시작 칸(쓰다 남은 라벨지), 한 분에 몇 장, 이름 뒤 `귀하`·`님`·`께`·`앞`,
   우편번호 자리(위·아래·없음), 우편번호 순서(우체국 접수용), 같은 분 한 번만, 글자 크기 상한, 인쇄 위치 맞추기(±10 mm),
   칸 테두리 점선(시험 인쇄), 봉투의 보내는 사람.
4. **미리보기와 인쇄**: 실제 mm 크기의 쪽을 화면에 맞춰 보여 준다(라벨지 칸은 점선, 넘치는 칸은 분홍). 단독 파일은 바로 인쇄하고
   (인쇄 창에서 배율 100%, 여백 없음, 머리글·바닥글 끄기), 아티팩트 뷰어는 인쇄를 막으므로 **인쇄용 파일 받기**로 받은 HTML을 열어 인쇄한다.

글자 크기 상한은 칸 안쪽(여백 가로 6%·세로 8%, 1.2-5 mm)에 네 줄이 들어가는 크기(6-12pt; 봉투 받는 분은 14·20pt, 직접 정할 수도 있음)다.
먼저 줄을 나누지 않고 들어가는 가장 큰 크기(상한의 70%, 적어도 8pt까지)를 찾고, 안 되면 띄어쓰기에서 줄을 나눠 5.5pt까지 줄인다.
그래도 넘치면 `overflow`로 알린다. 받는 분 줄은 굵게 1.15배. 글자 폭은 실제 글꼴보다 넉넉하게 잡는다(한글 1em, 숫자 0.62em, 굵은 글자 5% 더).

## 용지

| id | 칸 | 칸 크기 (mm) | 위 / 왼쪽 여백 (mm) | 가로 / 세로 간격 (mm) |
|---|---|---|---|---|
| `a4-8` | 2×4 | 99.1 × 67.7 | 13.1 / 4.65 | 101.6 / 67.7 |
| `a4-10` | 2×5 | 99.1 × 57 | 6 / 4.65 | 101.6 / 57 |
| `a4-14` (기본) | 2×7 | 99.1 × 38.1 | 15.15 / 4.65 | 101.6 / 38.1 |
| `a4-16` | 2×8 | 99.1 × 33.9 | 12.9 / 4.65 | 101.6 / 33.9 |
| `a4-18` | 3×6 | 63.5 × 46.6 | 8.7 / 7.25 | 66 / 46.6 |
| `a4-21` | 3×7 | 63.5 × 38.1 | 15.15 / 7.25 | 66 / 38.1 |
| `a4-24` | 3×8 | 63.5 × 33.9 | 12.9 / 7.25 | 66 / 33.9 |
| `a4-65` | 5×13 | 38.1 × 21.2 | 10.7 / 4.75 | 40.6 / 21.2 |
| `env-small` | 규격 봉투 소 | 220 × 105 | 보내는 사람 왼쪽 위, 받는 분 오른쪽 아래 | |
| `env-large` | 대봉투 | 330 × 245 | 같음 | |
| `custom` | 1-10 × 1-30 | 15 × 8 이상 | A4 안 | 칸 크기 이상 |

라벨지 수치는 시중 A4 규격(출처: [research/labelprint](../../research/labelprint/README.md))이다. 제품마다 조금씩 다를 수 있어
처음에는 칸 테두리 점선을 켜고 보통 종이에 찍어 라벨지와 겹쳐 본 뒤, 밀리면 인쇄 위치 맞추기나 `custom`(자로 잰 값)을 쓴다.

## 알림

| 규칙 (`labelprint/…`) | 정도 | 뜻 |
|---|---|---|
| `no-address` | high | 주소 열을 찾지 못했다(주소가 든 열을 고른다) |
| `no-labels` | high | 인쇄할 주소가 하나도 없다 |
| `too-many-rows` | high | 한 번에 읽는 20,000줄을 넘어 뒤의 줄이 빠졌다 |
| `overflow` | high | 가장 작은 글자로도 칸에 다 들어가지 않아 일부가 잘린다 |
| `missing-address` | medium | 주소가 비어 라벨을 만들지 않은 줄 |
| `hidden-rows` | medium | 엑셀에서 숨기거나 필터로 거른 줄도 인쇄한다(몇 행인지 알림) |
| `address-parts` | medium | 주소의 일부가 다른 열(`시도`, `건물번호`, `동`, `호`)에 있고 찍는 주소에는 없다 |
| `old-postcode` | medium | 옛 6자리 우편번호(2015년 8월부터 5자리) |
| `bad-postcode` | medium | 우편번호 모양이 아니거나 없는 번호(앞 두 자리가 시·도에 없음) |
| `region-mismatch` | medium | 우편번호 앞 두 자리의 시·도와 주소의 시·도가 다르다 |
| `area-moved` | medium | 군위군은 2023년 7월부터 대구광역시(우편번호 431로 시작) |
| `new-postcode-area` | medium | 2026년 7월 영종구·검단구가 되며 새 우편번호를 받은 인천 영종·검단 |
| `duplicate` | low | 같은 이름·같은 소속·같은 주소가 두 번 이상(띄어쓰기는 보지 않고, `12-3`과 `123`은 다르다) |
| `lost-zero` | low | 엑셀이 앞의 0을 지운 4자리 우편번호(0을 붙여 인쇄) |
| `missing-postcode` | low | 우편번호가 없다(열이 아예 없으면 한 번만) |
| `missing-name` | low | 받는 분도 소속도 없다(주소만 인쇄) |
| `renamed-area` | low | 2026년 7월 이름이 바뀐 지역(전남광주통합특별시, 인천 제물포·영종·서해·검단구) |
| `small-text` | low | 칸에 맞추느라 글자가 7pt보다 작다 |

우편번호와 주소는 시·도(앞 두 자리)까지만 맞춰 본다. 주소가 실제로 있는지, 번지에 맞는 우편번호인지는 도로명주소 자료 없이는 알 수 없다.

## 명령줄

```sh
labelprint check 주소록.xlsx                     # 알림, 행 번호와 함께 (medium 이상이면 종료 1)
labelprint check --json --fail-on never *.xlsx  # 파일마다 JSON 한 줄
labelprint print --template a4-24 --start 5 --honorific 님 -o 라벨.html 주소록.xlsx
labelprint print --template env-small --sender '서울특별시 중구 세종대로 110|○○초등학교 행정실' -o 봉투.html 학부모.csv
labelprint print --grid 2,4,95,60,20,8,99,65 --map name=2,title=0 -o 라벨.html 주소록.xls   # 자로 잰 라벨지, 열 직접
labelprint layout --json --template a4-65 주소록.xlsx   # 모든 칸과 줄의 위치(mm)
labelprint templates
```

`print`가 쓰는 HTML은 화면의 **인쇄용 파일 받기**와 바이트까지 같다(같은 제목은 `--title`).

## 작업 (`run`, WASM `op_<이름>`)

| 작업 | 입력 | 결과 |
|---|---|---|
| `version` | | `{"labelprint": "0.1.0"}` |
| `templates` | | 용지 목록, 기본 용지, 알림 목록 |
| `read` | 주소록 | 형식·인코딩·시트, 열 이름이 있는 줄(`header_row`, 없으면 0), 열(제목과 예시 값), 찾은 열 배치(`map`), 주소 수, 뺀 줄, 처음 8곳, 알림, 정도별 수 |
| `layout` | 주소록 | 용지, 쪽 수, 라벨 수, 알림(+ `overflow`, `small-text`), `boxes`이면 모든 칸과 줄; 바이트: 쪽 마크업(스타일 포함) |
| `document` | 주소록 | 같음 + `filename`; 바이트: 열어서 인쇄하는 HTML 파일 |

옵션: `name`, `sheet`(0부터), `header`, `map`(`{"name": 3, "title": -1}`처럼 준 것만, 0부터, -1은 없음, 빠진 것은 찾음),
`template`(`custom`이면 `custom: {cols, rows, cell_w, cell_h, top, left, pitch_x, pitch_y}`), `start`(0부터), `copies`, `honorific`,
`postcode`(`top`·`bottom`·`none`), `sort`(`list`·`postcode`), `skip_duplicates`, `offset_x`, `offset_y`, `max_pt`, `guides`, `sender`, `title`, `boxes`.
목록에서 온 글자는 모두 이스케이프되고, 쪽 마크업은 엔진이 만든 `div`와 `style`뿐이다.

## 게이트

`make verify.labelprint`: 주소록 여섯 형식(openpyxl .xlsx, LibreOffice .xls, CP949 CSV, UTF-16 붙여넣기, HTML .xls, 2003 XML)을 같은 답으로 읽기,
우편번호 앞 두 자리 100가지와 시·도 대조, 2023·2026 지역 변경, 알림마다 그 행, 여덟 라벨지가 A4 안에 있고 칸이 수치대로 놓임,
무작위 주소록을 10가지 용지에 놓아 모든 줄이 칸 안(넘치면 `overflow`로 알림), 변형 입력 1,500개, 5,000곳 5초 안,
dist 페이지의 WASM을 Node로 돌려 `golden.json`과 같은 답.
`make verify-full.labelprint`: + 픽스처를 다시 만들어 같은 답, Playwright e2e(두 판, 내려받은 인쇄용 파일이 CLI와 바이트까지 같음, 네트워크 0건)와
Chromium이 화면과 인쇄용 파일을 PDF로 인쇄한 뒤 pdfplumber로 모든 줄이 엔진이 정한 자리에서 1 mm 안, 칸 안에 있는지 확인
([`research/labelprint/pdfcheck.py`](../../research/labelprint/pdfcheck.py)).
