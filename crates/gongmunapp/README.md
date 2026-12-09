# gongmunapp

**공문서 점검기** 제품 크레이트. 공문 본문을 붙여 넣으면 [gongmun](../gongmun) 엔진이 「행정업무운영 편람」의
표기 규칙(날짜·요일·시각·기간·금액·항목 기호·붙임·`끝.`·쌍점·쉼표·괄호·맞춤법·띄어쓰기·다듬은 말·극존칭)을
점검하고, 화면은 문제마다 밑줄과 이유·근거 쪽수를 보여 주며 하나씩·종류별·전부 고친 뒤 처음 글과 비교하고
복사하게 한다. 금액 한글 변환기와 날짜·시각 변환기가 옆에 있다.

- 화면: [apps/gongmun](../../apps/gongmun) ([단독 HTML 내려받기](https://github.com/Perdume/proofworks/raw/main/apps/gongmun/dist/gongmun.html)),
  인터넷 없이 동작하고 글은 그 컴퓨터 밖으로 나가지 않는다.
- 외부 의존 0 (워크스페이스의 `gongmun`만), `#![deny(unsafe_code)]`, `unsafe`는 WASM 내보내기(`src/wasm.rs`)에만.

## 명령줄

```text
$ gongmunapp check 공문.txt
공문.txt: 9건 (바로 고칠 수 있는 것 9건)
  4번째 줄 · 날짜 표기 · ‘2026.12.2.’ → ‘2026. 12. 2.’
      날짜는 ‘2026. 12. 9.’처럼 숫자로 쓰고 … [규정 제7조제5항; 2025 편람 49쪽 2), 44쪽 9); 경기도교육청 안내 5쪽]
  6번째 줄 · 요일 · ‘목’ → ‘수’
      2027년 1월 13일은 수요일입니다(적힌 요일: 목). [달력 계산; …]
  …
$ gongmunapp fix 공문.txt -o 고친공문.txt        # 고칠 수 있는 것을 모두 고침 (--rules date,time 으로 일부만)
$ gongmunapp amount 113560 일억일만 '1억 2,500만' 21,345천원
금113,560원(금일십일만삼천오백육십원)
금100,010,000원(금일억일만원)
금125,000,000원(금일억이천오백만원)
금21,345,000원(금이천일백삼십사만오천원)
$ gongmunapp datetime --weekday 2026-12-09 오후 3시
2026. 12. 9.(수) 15:00
$ gongmunapp diff 공문.txt 고친공문.txt          # [-지운 곳-]{+넣은 곳+}
$ gongmunapp op check --opts '{"petition":true}' 공문.txt   # 화면이 쓰는 연산 그대로
```

설정: `--colon-both`(쌍점 양쪽 띄움 허용, 경기도교육청 안내 12쪽), `--petition`(민원 문서: 존칭 허용),
`--fragment`(본문 일부: `끝.` 누락을 알리지 않음). `check`는 `error` 수준 문제가 있으면 1로 끝난다.
줄바꿈(CRLF 포함)·탭·전각 공백·BOM은 규칙이 고치는 곳 말고는 그대로 둔다.

## 연산 (CLI와 WASM이 같은 것을 부른다)

입력은 글 바이트와 JSON 옵션, 출력은 JSON 메타데이터와 바이트(WASM 경계에서는 `[u32 LE 길이][JSON][바이트]`).

| 연산 | 입력 | 옵션 | 메타데이터 | 바이트 |
|---|---|---|---|---|
| `check` | 공문 | `colon_both`, `petition`, `require_end` | `findings`(바이트·UTF-16 범위, 규칙, 수준, 제목, 글, 이유, 고칠 말, 근거), `groups`, `count`, `fixable` | — |
| `fix` | 공문 | `rules`(없으면 전부) + 위 설정 | `changed`, `left`, `left_fixable` | 고친 글 |
| `apply` | 공문 | `pick`: `[[start, end, rule], …]` + 위 설정 | `applied`, `missing` | 그 문제만 고친 글 |
| `amount` | `113560`, `113,560원`, `일십일만삼천오백육십`, `1억 2,500만`, `21,345천원` | — | `value`, `digits`, `hangul`, `text`, `from` | — |
| `datetime` | 날짜·시각 몇 개 | `weekday` | `findings`, `changed`, `weekdays` | 바꾼 글 |
| `diff` | 처음 글 | `after` | `segments`(`[부호, 글]`), `changes` | — |
| `rules` | — | — | `rules`, `edition`, `guide` | — |

오류도 메타데이터다: `{"error": 코드, "message": 쉬운 한국어}`. `findings`의 JSON은 엔진의 `gongmun::findings_json`과
글자 하나까지 같지만(무작위 3,000건 대조) 한 번에 훑어 만들어서, 문제가 많은 긴 글에서도 시간이 글 길이에 비례한다.

## 게이트

`make verify.gongmunapp`(4 vCPU에서 처음 빌드 포함 약 30초):

- 픽스처 공문 10건(`apps/gongmun/tests/fixtures`, 편람·경기도교육청 안내 예시로 만든 회의 안내, 예산, 항목,
  붙임, 민원 회신, 순화어, 띄어쓰기, 기간·시각, 한글 프로그램에서 복사한 글(CRLF·탭·전각 공백), 쌍점 설정):
  찾은 문제와 고친 글이 기록값(`golden.json`)과 같고, 문서마다 손으로 적은 문제 목록·고친 줄과도 같다.
  고친 글을 다시 점검하면 고칠 수 있는 문제 0건(사람이 판단할 것으로 적어 둔 3건만 남음), 두 번 고쳐도 같고,
  들여쓰기·줄바꿈·CRLF가 그대로이며, 하나씩 고치기를 끝까지 하면 전부 고치기와 같은 글이 된다.
  민원 문서 모드와 쌍점 양쪽 띄움은 자기 규칙만 없앤다.
- 금액: 숫자·한글·섞은 꼴, 엔진 한글 읽기 2만 개를 되읽기, 공통 기대값(`crates/gongmun/tests/data/amount_gongmun.tsv`) 양방향.
- 전후 비교: 무작위 3,000쌍에서 두 글이 그대로 다시 만들어짐.
- `apps/gongmun/build.py --check`: 커밋된 두 HTML이 소스대로이고 1.5 MB 이하, 같은 rustc면 WASM이 바이트까지 같음.
- Node: 커밋된 HTML 속 WASM과 새로 빌드한 WASM 모두로 위 10건이 기록값과 같음(네이티브 == WASM), 오류는 메타데이터, 처리량 하한.

`make verify-full.gongmunapp`: Playwright로 두 HTML을 디스크에서 열어 붙여넣기 → 밑줄 → 하나 고치기 → 되돌리기 →
종류별 고치기 → 전부 고치기 → 비교 → 복사 → 내려받기(바이트 비교) → 처음 글로, 설정 셋, 한글 프로그램 글,
금액·날짜 탭, 네트워크 요청 0건, 콘솔 오류 0건.
