# fairdraw: 공정한 추첨기

경품 추첨, 아파트 주차·동호수 배정, 발표 순서, 조 편성에서 늘 나오는 "조작 아니냐"는 의심을 **계산으로** 없애는 도구.
추첨 전에 **약속 번호**를 공지하고, 추첨 날 아무도 미리 모르는 **공개 값**(로또 당첨번호 등)과 주최자의 비밀을 섞어 뽑고,
결과와 함께 **검증 기록**을 공개한다. 누구나 같은 HTML 파일 하나로 같은 결과가 나오는지, 약속 번호가 공지와 같은지 확인한다.
명단은 컴퓨터 밖으로 나가지 않는다.

- 화면: [`apps/fairdraw/dist/fairdraw.html`](../../apps/fairdraw/dist/fairdraw.html)
  ([바로 받기](https://github.com/Perdume/proofworks/raw/main/apps/fairdraw/dist/fairdraw.html)). 내려받아 더블클릭하면 인터넷 없이 동작한다.
- 엔진: [`drawproof`](../drawproof) (형식과 알고리즘은 [SPEC.md](../drawproof/SPEC.md)), 명단 읽기 [`xlsxread`](../xlsxread)·[`zipkit`](../zipkit)·[`hanenc`](../hanenc)·[`csvguard`](../csvguard), 화면과 주고받는 JSON [`jsonguard`](../jsonguard).
- 외부 의존 0, `#![deny(unsafe_code)]`(WASM 내보내기 모듈만 예외), wasm32 빌드.

## 흐름

1. **추첨 준비** (주최자): 추첨 이름·안내, 명단(엑셀·CSV·붙여넣기·한 줄에 한 명), 방법(당첨자 k명 / 등수별 / 전체 순서 / 조 나누기 /
   자리·호수 배정, 대기 순번 포함), 공개 값(추첨일 로또 당첨번호 / 직접 정하기 / 쓰지 않기)을 정하고 **약속 카드 만들기**.
   - 약속 카드: 약속 번호(약속 내용의 SHA-256 앞 16자리)와 명단 지문을 크게, 인쇄·복사용 공지문(약속 내용 전체 포함), 명단 파일.
   - 비밀(128비트 난수)은 이 브라우저에만 저장되고, **보관 파일**(약속 내용·명단·비밀)로 받아 둔다. 결과 공개 전에는 아무에게도 보내지 않는다.
   - 표에서 쓸 칸을 고른다(머리글 `이름`·`성명`이 기본, `동`·`호` 칸은 `101동 1203호`로). 명단은 공개되므로 전화번호는 기본으로 뒤 4자리만 남긴다.
2. **추첨하기** (주최자, 추첨 날): 보관 파일(또는 이 브라우저에 저장된 것)과 나온 공개 값(`03, 11, 19, 27, 35, 42 + 보너스 07`처럼 적어도 됨)으로 추첨.
   결과와 **결과 공지문**(끝에 검증 기록)을 복사하거나 받는다.
3. **결과 확인** (누구나): 검증 기록이나 결과 공지문 전체를 붙여 넣고, 추첨 전에 공지된 약속 번호를 넣는다. 형식, 약속 내용, 명단, 비밀,
   공개 값, 씨앗, 결과, 공지된 약속 번호 8가지를 다시 계산해 하나라도 다르면 어디가 다른지 쉬운 말로 알려 준다.
   사람이 할 일(기록의 공개 값이 실제 로또 번호와 같은지)도 함께 보여 준다.
4. **왜 믿을 수 있나요**: 약속 → 공개 → 재현 그림 한 장과 세 문단.

## 명령줄

```sh
fairdraw roster 신청자.xlsx --columns 2,3 > 명단.txt      # 이름+연락처(뒤 4자리)
fairdraw announce plan.json --keep 보관.txt > 공지.txt      # 약속 공지문, 보관 파일(비밀)
fairdraw draw 보관.txt --value '3 11 19 27 35 42 7' > 기록.txt
fairdraw verify 기록.txt --published 'b97d 2b00 1efd c899' # 종료 0 통과, 1 맞지 않음
fairdraw run verify 기록.txt --opts '{"published":"b97d2b001efdc899"}'   # 화면과 같은 JSON
```

`plan.json`은 화면이 엔진에 보내는 것과 같다:
`{"title", "notes": [], "kind": {"name": "pick", "count": 3}, "beacon_format": "numbers", "beacon", "roster", "slots", "secret"}`
(`secret`을 빼면 CLI가 `/dev/urandom`에서 128비트 비밀을 만든다).

## 작업 (`run`, WASM `op_<이름>`)

| 작업 | 입력 | 옵션 | 결과 |
|---|---|---|---|
| `read` | 명단 파일 또는 붙여넣은 글 | `name`, `sheet`, `header`, `columns`, `phone` | 칸 목록과 고른 칸, 한 줄에 한 명, 안내, 명단 요약 |
| `list` | 명단 글 | | 인원, 지문, 같은 이름 |
| `beacon` | 공개 값 그대로 | `format` | 정규형(`3 11 19 27 35 42 7`) |
| `announce` | 계획 JSON | | 약속 내용, 약속 번호, 공지문, 보관 파일 |
| `load` | 보관 파일 | | 약속 내용 (약속 번호·명단 지문·비밀이 맞는지 확인) |
| `draw` | `{keep, beacon_value}` | | 결과, 결과 공지문; 바이트: 검증 기록 |
| `verify` | 검증 기록 또는 끝에 기록이 붙은 공지문 | `published` | 확인 8가지(한국어), 주의, 다시 계산한 결과 |

보관 파일 형식은 [`src/draft.rs`](src/draft.rs) 머리 주석에 있다(검증 기록에서 공개 부분을 빼고 약속 번호와 비밀을 넣은 것).

## 게이트

`make verify.fairdraw`: SPEC.md 예시 6개를 사람이 적는 그대로(BOM, CR LF, `보너스 07`) 넣어 바이트 단위로 같은 기록, 변조 65건이 각각
맞는 확인에서 거부, 새로 만든 일관된 기록은 공지된 약속 번호에서만 걸림, 무작위 편집 2만 건 중 통과한 것은 모두 같은 추첨,
명단 파일(openpyxl·ooxml 엑셀, CP949 CSV, UTF-16, 붙여넣기), 보관 파일 변조 거부, dist 페이지의 WASM을 Node로 돌려 같은 답.
`make verify-full.fairdraw`: + Python 참조 구현이 CLI 기록을 검증, 무작위 편집 20만 건, Playwright e2e(준비 → 추첨 → 다른 브라우저에서 검증, 네트워크 0건).
