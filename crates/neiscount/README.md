# neiscount

학교생활기록부(생기부) 문장을 나이스(교육정보시스템) 방식으로 바이트를 세고, 학교생활기록부
기재요령이 적지 못하게 한 표현을 찾는 엔진입니다. 외부 의존성 0개, `#![no_std]`(`alloc`만 씀),
`#![forbid(unsafe_code)]`, `wasm32-unknown-unknown` 빌드. 생기부 점검기(`crates/saenggibu`)가 이
엔진을 씁니다.

```rust
use neiscount::{ByteRules, Level, RuleSet, check, count, trim_to};
let text = "토익 900점을 받았으며 서울대 진학을 희망함.";
assert_eq!(count(text, &ByteRules::OFFICIAL).bytes, 60);

let rules = RuleSet::builtin(2026, Level::High).unwrap();      // 2026학년도 고등학교 기재요령
assert_eq!(rules.limit("subject_note").unwrap().bytes(), Some(1500)); // 과목별 세특 500자
let found: Vec<&str> = check(text, &rules).iter().map(|f| f.category).collect();
assert_eq!(found, ["lang-test", "university"]);
// 각 Finding: span(바이트 범위), rule_id, category, label, message, source("2026 기재요령 p.18 3.가")

let t = trim_to("첫 문장임. 둘째 문장은 조금 더 김.", 20, &ByteRules::OFFICIAL);
assert_eq!(t.cut, 14); // "첫 문장임." 뒤에서 자름 (문장 끝 > 단어 끝 > 글자)
```

## 바이트 규칙

기재요령마다 「영역별 입력 가능 최대 글자수」 표 아래에 같은 각주가 있습니다.

> 교육정보시스템에서 입력 글자의 단위는 Byte이며, 한글 1자는 3Byte, 영문·숫자 1자는 1Byte,
> 엔터(Enter)는 1Byte임.

확인한 판과 쪽(인쇄된 쪽 번호): 2024 고등학교 p.199, 2025 고등학교 p.258·중학교 p.202·초등학교 p.172,
2026 고등학교 p.208·중학교 p.162·초등학교 p.150. 내려받은 PDF의 SHA-256과 URL은
`research/neiscount/guides.py`에 고정되어 있고, `make verify-full`이 PDF를 다시 받아 각주와 한도를
그 쪽에서 찾습니다. 그래서 한도 바이트는 글자수 × 3입니다(세특 500자 = 1500바이트).

| 문자 | 바이트 | 근거 |
|---|---|---|
| 한글 음절(가–힣) | 3 | 기재요령 각주 |
| 영문, 숫자 | 1 | 기재요령 각주 |
| 엔터(줄바꿈) | 1 (설정으로 2) | 기재요령 각주. `\r\n`은 한 번으로 셈 |
| 공백, ASCII 문장부호, 탭 | 1 | 각주에 없음, UTF-8 길이 |
| `·`(U+00B7), `é` 같은 라틴 문자 | 2 | 각주에 없음, UTF-8 길이 |
| `ㆍ` `※` 전각 문자(`Ａ` `（`), 한자, 자모 `ㄱ` | 3 | 각주에 없음, UTF-8 길이 |
| 이모지 `😀` | 4 | 각주에 없음, UTF-8 길이 (`👨‍👩‍👧`는 이모지 3개 + 결합 문자 2개 = 18) |
| 풀어 쓴 한글(맥에서 붙여 넣은 `한` = 자모 3개) | 9 | 각주에 없음, 자모마다 3 |

각주가 정한 것은 한글·영문·숫자·엔터뿐입니다. 나머지는 UTF-8 길이로 세는데, 한글 3·영문 1이 UTF-8
길이와 같아서 가장 자연스러운 가정이지만 기재요령이 확인해 준 사실은 아닙니다. 그래서 `Count`는
`unspecified`(각주에 없는 문자의 개수)를 함께 돌려주어 앱이 "이 문자는 나이스에서 다르게 셀 수 있음"을
알릴 수 있게 했습니다. 온라인 글자수 계산기 중에는 줄바꿈을 2바이트(CR+LF)로 세는 것이 있습니다.
기본값은 각주대로 1이고, 그런 계산기와 숫자를 맞출 때만 `ByteRules::NEWLINE_2`(CLI `--newline 2`)를
씁니다. 문자 종류별 기대값은 `tests/bytes.rs`에 두 설정 모두 고정되어 있습니다.

## 영역

`RuleSet::limit(영역)`과 CLI `--area`가 받는 영역 이름입니다. 학교급·학년도마다 있는 영역이 다르니
`neiscount limits --level 중 --year 2025`로 확인합니다.

| 영역 | 뜻 | 2026 고 |
|---|---|---|
| `subject_note` | 교과학습발달상황 과목별 세부능력 및 특기사항 | 500자 |
| `individual_note` | 개인별 세부능력 및 특기사항 | 500자 |
| `behavior` | 행동특성 및 종합의견 | 300자 |
| `autonomous` `club` `career` | 창의적 체험활동 자율·자치, 동아리, 진로 특기사항 | 각 500자 |
| `volunteer` | 봉사활동실적 활동내용 (실적별) | 50자 |
| `reading_common` `reading_subject` | 독서활동상황 공통, 과목별 | 500자, 250자 |
| `award_name` `award_participants` | 수상경력 수상명, 참가대상(참가인원) | 100자, 25자 |
| `license` | 자격증 및 인증 취득상황 명칭 또는 종류 | 100자 |
| `personal_note` `attendance_note` | 인적·학적사항 특기사항, 출결상황 특기사항 | 각 500자 |
| `daily_life` | 일상생활 활동상황 특기사항 | 1000자 |
| `student_name` `address` | 학생 성명, 주소 | 20자, 300자 |
| `major_1` `major_2` `remarks` | 전공·과정 (고등학교) | 60자, 60자, 250자 |
| `free_career` `free_topic` `free_arts` `free_club` | 자유학기활동상황 (중학교) | 각 1000자 |
| `activities` `subject_achievement` | 창의적 체험활동(통합), 교과 성취수준 및 특기사항 (2026 초등학교, 제한 없음) | |
| `activities_1_4` `activities_5_6` | 창의적 체험활동 (2025 초등학교) | 2000자, 1000자 |
| `award_issuer` `volunteer_place` | 수여기관, 봉사 장소 (한도 표에는 없고 허용 범위만 정함) | |

`check_area(text, &rules, Some(영역))`은 그 영역에서 기재요령이 허용하는 것을 건너뜁니다. 교내대회와
수상명은 `award_name`·`award_participants`·`award_issuer`에서, 자격증은 고등학교 `license`에서, 대학
병원 같은 봉사 장소는 `volunteer_place`에서 허용됩니다. 중학교·초등학교에는 자격증 항목이 없어
자격증은 어디서나 찾습니다. `RuleSet::areas()`가 영역 목록입니다.

## 찾는 것 (범주)

기재요령 「학교생활기록부 기재 시 유의사항」의 "기재할 수 없는 사항"(2026 고 p.18–19, 항목 3.가–파와
4)을 범주로 나눴습니다. 예문 표는 `tests/data/examples.tsv`(규칙을 맞추며 쓴 예문)와
`tests/data/holdout.tsv`(규칙을 다 맞춘 뒤에 쓴, 규칙 조정에 쓰지 않은 예문)입니다. 음성 예문에서는
어떤 범주든 하나라도 찾으면 오탐으로 셉니다. 수치는 `tests/data/rates*.tsv`에 고정되어 있어 규칙이
바뀌면 테스트가 실패합니다.

| 범주 | 기재요령 (2026) | 무엇을 찾나 | 조정 예문 재현·오탐 | 홀드아웃 재현·오탐 |
|---|---|---|---|---|
| `lang-test` 공인어학시험 | 3.가 | TOEIC·TOEFL·TEPS·HSK·JLPT·DELE 등, 한자능력검정, 어학 성적 | 22/22, 0/20 | 5/5, 1/5 |
| `contest-outside` 교외대회 | 3.나 | 교외·전국·국제·시도 대회, 올림피아드, 과학 전람회, "전국"·"외부" 가까이의 대회·공모전 | 22/22, 0/22 | 4/5, 0/5 |
| `outside-award` 교외상 | 3.다 | 표창장, 감사장, 공로상, 장관·교육감·시장·총장상 | 22/22, 0/22 | 4/5, 0/5 |
| `cert-test` 인증시험 | 3.라 | 한국사능력검정, KBS 한국어, TOPIK, TESAT, 인증 시험 | 22/22, 0/22 | 4/5, 0/5 |
| `mock-exam` 모의고사 (고) | 3.마 | 모의고사, 전국연합학력평가 성적·등급 | 22/22, 0/22 | 5/5, 1/5 |
| `paper` 논문·학회 | 3.바 | 논문 투고·게재, 학회 발표, 학술지 | 22/22, 0/22 | 5/5, 0/5 |
| `book` 도서 출간 | 3.사 | 책 출간·출판, 저서, 공저 | 22/22, 0/22 | 4/5, 1/5 |
| `ip` 지식재산권 | 3.아 | 특허·실용신안·상표·디자인 출원·등록 | 22/22, 0/22 | 5/5, 0/5 |
| `overseas` 해외 활동 | 3.자 | 어학연수, 해외 봉사·탐방, 외국 지명 + 활동 | 22/22, 0/22 | 5/5, 0/5 |
| `parent` 부모 지위 | 3.차 | 부모·친척 + 직업·직위 (같은 문장) | 22/22, 0/22 | 4/5, 0/5 |
| `scholarship` 장학 | 3.카 | 장학생, 장학금 | 22/22, 0/22 | 5/5, 0/5 |
| `university` 대학명 | 3.타 | 대학 이름 341개와 줄임말 372개, 별칭, 외국 대학 | 22/22, 0/22 | 5/5, 0/5 |
| `org` 기관·상호·강사명 | 3.타 | ○○연구소·기업 이름·상표, 학원, 강사 이름(성 + 교수·작가 + 강연) | 22/22, 0/23 | 5/5, 0/5 |
| `school-name` 재학 학교 (고) | 4 | 고유 이름이 붙은 ○○고등학교·○○여고·○○외고, 학교가 등록한 이름·축제명 | 22/22, 0/22 | 4/5, 0/5 |
| `contest-school` 교내대회 | 3.나 | 교내 대회와 수상 언급 (수상경력 영역 밖) | 22/22, 0/22 | 5/5, 0/5 |
| `license` 자격증 | 3.파 | 자격증, 기능사, 컴퓨터활용능력, ITQ 등 (고등학교는 자격증 영역 밖) | 22/22, 0/22 | 5/5, 0/5 |
| **합계** | | | **352/352, 0/351** | **74/80 (92.5%), 3/80 (3.8%)** |

조정 예문의 100%는 규칙을 그 예문에 맞춘 값입니다. 처음 보는 문장에 대한 정직한 추정은 홀드아웃의
92.5% 재현, 3.8% 오탐입니다. 홀드아웃에서 놓친 것은 "창업 경진대회"(주최 대학 없이), "교육감
표창을 받을 정도로", "교내 영어 인증제 시험", "사진집을 출판함", "삼촌이 검사로 근무", 학교를
등록하지 않았을 때의 "가람고 축제인 가람제"이고, 잘못 찾은 것은 "TOEFL이라는 시험 제도의 역사",
"모의 해킹 대회", "책을 읽고 출판 연도를 비교"입니다. 일부러 이 문장들에 맞춰 고치지 않았습니다.
엔진은 "의심 표현"을 표시하는 도구이고 판단은 교사가 합니다.

오탐을 줄이는 장치: `서울대공원`·`서울대입구`·`세종대왕`(대학명 아님), `토플러`(토플 아님), `DELETE`
(DELE 아님, 영문 낱말 경계), "대학 교수"·"외부 강사"(이름 없는 일반 표현), 수상경력 영역의 교내대회.

학교 이름(고등학교 기재요령 항목 4): 재학 학교는 이름이 학교마다 달라 사전으로 찾을 수 없습니다. 고유 이름이 붙은
`○○고등학교` 모양은 찾고, 학교의 이름·별칭·축제명은 `RuleSet::add_terms("school-own", &[...])`
(CLI `--school 가람고,가람제`)로 등록합니다.

## 규칙 파일

규칙은 학년도마다 한 파일입니다: `rules/2024.toml`(고등학교), `rules/2025.toml`·`rules/2026.toml`
(초·중·고). 엔진이 직접 읽는 TOML의 부분집합이고(외부 파서 없음), 받아들이는 문서는 모두 올바른
TOML이며 Python `tomllib`과 같은 값으로 읽힙니다(`tests/toml.rs`). 여러 줄 문자열, 실수, 인라인
테이블, 점으로 이은 키는 받지 않습니다. 모르는 키, 빠진 키, 두 번 쓴 id는 오류입니다.

```toml
year = 2026
title = "2026학년도 학교생활기록부 기재요령"
levels = ["elementary", "middle", "high"]

[bytes]            # 한도 표 각주. hangul = 3, ascii = 1 만 지원, enter 는 1 또는 2
hangul = 3
ascii = 1
enter = 1

[[limit]]
levels = ["high"]  # 생략하면 파일의 levels 전부
area = "subject_note"
group = "교과학습발달상황"
name = "과목별 세부능력 및 특기사항"
chars = 500        # 생략하면 "제한 없음"
per = "과목별"      # 선택
note = "…"         # 선택
page = "p.208"

[[rule]]
id = "lang-test"
category = "lang-test"   # 여러 규칙이 한 범주를 나눠 가질 수 있음
label = "공인어학시험"
item = "3.가"            # source = "2026 기재요령 p.18 3.가"
page = "p.18"
message = "공인어학시험 참여 사실과 성적·수상 실적은 … 적을 수 없어요."
terms = ["TOEIC", "토익", "토익 스피킹", "한자 능력 검정"]
unless = ["토플러"]
overrides = ["cert-test"]
```

`[[rule]]` 키:

| 키 | 뜻 |
|---|---|
| `terms` | 찾을 표현. `terms_from = ["universities.full"]`로 사전(`rules/universities.toml`)을 더함 |
| `near`, `window`, `near_after` | `near` 표현이 같은 문장 안에, 공백 빼고 `window`글자 안에 있어야 찾음. `window = 0`(기본)은 문장 어디든. `near_after = true`면 뒤에서만 |
| `unless` | 더 긴 이 표현의 일부이면 찾지 않음 (`서울대공원` 안의 `서울대`) |
| `after_not` | 바로 뒤에 이 말이 붙으면 찾지 않음 (`서울대` + `공원`) |
| `name_before`, `generic_before` | 앞에 고유 이름이 있어야 찾음: `attached`(붙은 한글, `한빛고등학교`), `word`(붙었거나 2–5음절 낱말), `person`(`word`이고 성씨로 시작, `김철수 교수`). 이름이 `generic_before`의 일반어로만 이뤄지면(`외부 강사`, `대학 교수`) 찾지 않음. 찾은 범위에 이름이 포함됨 |
| `allow_in` | 이 영역에서는 적용하지 않음 |
| `levels` | 이 학교급에만 적용 (`mock-exam`은 `["high"]`) |
| `overrides` | 겹치는 다른 규칙·범주의 찾은 것을 이 규칙의 것으로 대체 |

표현 문법: 표현 안의 공백은 "공백이 있어도 없어도 됨"(`토익 스피킹` = `토익스피킹`), 공백이 없는 곳에
공백이 끼면 맞지 않음. `^`로 시작하면 앞이, `$`로 끝나면 뒤가 글자·숫자가 아니어야 함. 영문자로
시작하거나 끝나는 표현은 영문 낱말 경계를 저절로 요구함(`DELE`는 `DELETE`에 맞지 않음). 영문과 전각
영문은 대소문자 구분 없이, 가운뎃점·줄표의 변형, 너비 0 문자, 풀어 쓴 한글은 같은 것으로 맞춤.
표현은 64글자 이하.

## 해마다 규칙 고치기

새 학년도 기재요령이 나오면 학교생활기록부 종합지원포털(https://star.moe.go.kr/web/contents/m21100.do)
자료실에서 초·중·고 PDF를 받고, 가장 최근 파일을 복사해 `rules/<학년도>.toml`을 만든 뒤
`src/rules.rs`의 `BUILTIN`에 한 줄을 더합니다. 「영역별 입력 가능 최대 글자수」 표와 각주를 보고
`[bytes]`와 `[[limit]]`의 글자수·쪽을, 「기재할 수 없는 사항」 쪽을 보고 각 `[[rule]]`의 `item`·`page`와
새로 생기거나 바뀐 금지 항목의 `terms`를 고칩니다. 그다음 `tests/rules.rs`의 `TABLES`에 새 한도 표를
PDF를 보며 한 번 더 입력하고(두 번 입력해 비교), `research/neiscount/guides.py`의 `GUIDES`에 새 PDF의
URL과 SHA-256을 더해 `make verify-full.neiscount`로 각 인용이 그 쪽에 실제로 있는지 확인합니다. 예문이
바뀌어 재현·오탐 수치가 달라졌다면 `NEISCOUNT_VERBOSE=1 cargo test -p neiscount --test corpus`로
놓친 것과 오탐을 보고, 의도한 변화일 때만 `NEISCOUNT_BLESS=1`로 고정값을 갱신합니다. 대학 목록은
`python3 research/neiscount/universities.py fetch` 뒤 `build`로 다시 만듭니다. 마지막으로
`python3 -I research/neiscount/toml_oracle.py rules > crates/neiscount/tests/data/toml-rules.txt`로
`tomllib` 대조 자료를 갱신합니다.

## CLI

```console
$ neiscount count --area behavior 글.txt
61 바이트, 27 글자, 2 줄
한도 900 바이트까지 839 바이트 남았습니다
$ neiscount check 글.txt
1:1	공인어학시험	"토익"	공인어학시험 참여 사실과 성적·수상 실적은 행동특성 및 종합의견을 포함해 어떤 항목에도 적을 수 없어요. (2026 기재요령 p.18 3.가)
1:15	대학명	"서울대"	구체적인 대학명은 어떤 항목에도 적을 수 없어요. '대학', '대학 교수'처럼 특정되지 않게 적어요. (2026 기재요령 p.19 3.타)
$ echo '교내 과학탐구대회에서 최우수상을 받음.' | neiscount check --area award_name
2026 고등학교 기재요령 기준으로 찾은 것이 없습니다
$ echo '가람제에서 사회를 봄.' | neiscount check --school 가람제,가람고
1:1	재학 학교 정보	"가람제"	재학 중인 학교의 이름·별칭·축제명이에요. '본교', '학교 축제'로 바꿔 적어요. (2026 기재요령 p.19 4)
$ echo '수학 동아리에서 함수 그래프를 탐구함. 친구들에게 개념을 설명하며 리더십을 보여 줌.' | neiscount trim --limit 60
수학 동아리에서 함수 그래프를 탐구함.
$ neiscount limits --level 중 --year 2025
$ neiscount rules
```

공통 옵션: `--year`, `--level high|middle|elementary`(고·중·초도 됨), `--rules 파일.toml`, `--json`.
종료 코드: 0 문제 없음, 1 찾음 또는 한도 넘음, 2 사용법·입력 오류(UTF-8이 아닌 입력 포함).

`--json` 출력(`neiscount::json`)은 앱이 그대로 씁니다. 찾은 것마다 바이트 범위(`start`, `end`), 글자
범위(`char_start`, `char_end`), JavaScript 문자열 위치(`utf16_start`, `utf16_end`), `text`, `rule`,
`category`, `label`, `message`, `source`가 있습니다. `limits --json`에는 한도, 범주, 영역 목록이 있습니다.
명령줄의 `count`·`check`·`trim --json`은 다른 도구와 같은 모양([CLI.md](../../CLI.md))으로 한 줄에 `input`(파일,
표준입력이면 `-`), `ok`, `findings`(`neiscount/<규칙>`, 한도 초과는 `neiscount/over-limit`)를 먼저 쓰고, 위 목록
전체는 `details`에 둡니다.

## 게이트

`make verify.neiscount`(저장소 루트, 4 vCPU 약 20–30초):

- 외부 의존성 0, `no_std`, `forbid(unsafe_code)`, `std` 없이 빌드, wasm32 빌드
- 바이트: 문자 종류 24가지를 줄바꿈 1·2바이트 두 설정으로, 무작위 텍스트 2만 개에서 항등식, 자르기
  2만 번(한도 이하, 문장 끝 우선)
- 한도 표: 7개 판의 표를 테스트에 한 번 더 입력해 규칙 파일과 비교
- 범주마다 양성 ≥ 20, 음성 ≥ 20, 재현·오탐 고정, 홀드아웃 고정, 재현 90% 이상·오탐 10% 이하 바닥
- `tomllib` 대조: 규칙 파일 4개와 무작위 TOML 문서 400개
- 무작위 텍스트 3만 개와 망가뜨린 규칙 파일 3천 개에 패닉 없음
- 선형 시간: 입력 8배에 시간 16배 미만(찾기와 JSON, 최악 입력과 보통 입력)
- CLI 출력과 종료 코드

`make verify-full.neiscount`는 여기에 대학명 사전과 `tomllib` 대조 자료를 다시 만들어 비교하고,
기재요령 PDF 7개를 받아(SHA-256 고정) 한도 120개와 규칙 인용 187개가 인용한 쪽에 있는지 확인합니다
(네트워크와 `pdftotext` 필요).

## 출처

- 교육부 「학교생활기록부 기재요령」 2024학년도 고등학교, 2025·2026학년도 초·중·고. 학교생활기록부
  종합지원포털 자료실 https://star.moe.go.kr/web/contents/m21100.do (2024 고등학교판은 브리프가 준 사본
  URL). 각 파일의 URL과 SHA-256: `research/neiscount/guides.py`.
- 대학 이름: 위키백과 「대한민국의 대학 목록」, 「대한민국의 전문대학 목록」의 학교 이름(2026-12-09).
  대학알리미가 이 환경에서 응답하지 않아 같은 범위의 위키백과 목록을 썼습니다. 자세한 것은
  `research/neiscount/universities-names.txt` 머리말.

## 라이선스

MIT 또는 Apache-2.0.
