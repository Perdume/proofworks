# CANDIDATES-50 — Phase 0 50차 발굴 (POSIX shlex) + 구현

2026-12-09. 생존 1개: shlex(①). 새 크레이트 `crates/shlex`. `make verify.shlex` 통과. 근거는 `research/round50/`.

**자율 선정** 타깃. 보안·파싱 "guard" 계열에 맞는 **POSIX 셸 단어 분리 + 셸-안전 인용** — `split`/`quote`/`join`. 오라클은 **Python `shlex`**(표준 라이브러리). "난제"는 shlex.read_token의 4상태 머신(Space/Word/Quote/Escape)·단일/이중 인용의 서로 다른 이스케이프 규칙·빈 인용의 토큰 생성·`ValueError`(미종료 인용·매달린 이스케이프)를 바이트 단위로 재현하는 것. 셸을 띄우지 않고 명령줄을 파싱/조립하는 건 주입(injection) 회피의 안전 원시연산.

---

## ① shlex — 무의존 POSIX 단어 분리 + 셸-안전 인용 (Python shlex 패리티)

### 1. 한 줄 정의 및 난제-도구 결합 구조
명령줄 문자열 → 인자 리스트(`split`)와 인자 → 셸-안전 문자열(`quote`·`join`)을 제공하는 무의존 크레이트. Python shlex와 바이트 단위 일치. "난제"는 (a) read_token 4상태 머신을 shlex 설정(posix·whitespace_split·commenters 없음)에 맞춰 포팅, (b) 단일 인용=전부 리터럴(백슬래시 포함 → `'a\'b'`는 미종료), 이중 인용=`"`·`\`만 이스케이프(그 외 백슬래시 리터럴, `"a\nb"`→`a\nb`), 비인용=다음 문자 리터럴 이스케이프(`a\ b`→`a b`), (c) 빈 인용도 토큰 생성(`a "" b`→`["a","","b"]`, quoted 플래그), (d) 오류 2종(NoClosingQuote·NoEscapedChar)을 shlex와 일치. `quote`는 안전 집합(ASCII `\w`+`@%+=:,./-`)이면 그대로, 아니면 작은따옴표로 감싸고 `'`→`'"'"'`. 도구 가치: 명령줄 파싱/조립을 주입 위험 없이 공급망 표면 0·no_std·wasm으로.

### 2. 레드팀 통과 근거 (기존 SOTA의 빈틈)
- **de-facto 레퍼런스 = Python shlex**: split 1906/1906(1115 ok·791 raise) + quote 767/767 0 불일치. 라이브·결정적 오라클.
- **guard 계열 적합**: csvguard·dockerguard·qsguard·urlguard와 같은 보안·파싱 테마. 셸 미기동 명령줄 처리 = 주입 회피 안전 원시연산.
- **미묘한 동형**: Rust crates.io `shlex`는 Python과 미묘히 다름(단일 인용 이스케이프·빈 토큰·오류). 본 크레이트는 Python shlex와 바이트 단위 일치.
- **왕복 보장**: `split(join(parts))==parts` — quote/join과 split의 정합. 20만 랜덤 인자 리스트 왕복 검증.

### 3. Micro-PoC 실측 결과 (research/round50/shlex/)
- 소스 분석: shlex.read_token 전 분기 핀(우리 설정서 도달 가능한 분기만). whitespace={space,tab,CR,LF}·escapedquotes={"} 확인(폼피드·vtab 비공백).
- gen.py → `crates/shlex/tests/corpus.rs`: SPLIT 1906(구조 엣지 + 랜덤 2000 중복제거; `Option<&[&str]>`로 None=raise) + QUOTE 767. 임의 유니코드/제어문자는 Rust 리터럴 이스케이프.
- `make verify.shlex`: **split 1906 + quote 767 0 불일치** + 강건성(split∘join 왕복 20만·랜덤 50만 무패닉). 전체 게이트 ~1초.
- 이터레이션: read_token 충실 포팅으로 첫 빌드 전건 일치. 단일/이중 인용 이스케이프 차이와 빈-토큰 emit이 핵심.

### 4. 6일 자율 루프용 자동 판정 게이트 (`make verify` 통과 기준)
1. hygiene: no_std(+alloc), `forbid(unsafe_code)`, 외부 의존 0, wasm32. ✓
2. oracle: shlex.split 1906 + shlex.quote 767 차분 완전 일치, 0 불일치. ✓
3. robustness: split∘join 왕복 20만 + 랜덤 50만 무패닉. ✓
4. documented: 인용·이스케이프·빈 토큰·comments-off·오류·quote/join 왕복. ✓
5. verify-full: gen.py(+python3) 재실행(oracle-drift).

### 5. 토큰을 집중 소모할 핵심 반복 루프 설계
차분 케이스별 → 4상태 전이·이스케이프 규칙·quoted emit·오류 경로 수정 → split 1906 + quote 767 재검. 단일 vs 이중 인용 이스케이프, 비인용 백슬래시, 빈 인용 토큰, 매달린 이스케이프/미종료 인용 오류가 토큰 집중 지점. 종료: split/quote 차분 + split∘join 왕복 유지.

---

## 발굴 광맥 메모 (50차)
- "Python stdlib(shlex) 상태머신 바이트 단위 포팅 + 왕복 불변식" 패턴. 보안·파싱 guard 계열 확장. 4상태 토크나이저 커널은 다른 셸/따옴표 문법에 전이.
- 인접 광맥: Go time.ParseDuration/Duration.String("1h30m"·"300ms"; 클라우드 설정서 흔함), Go strconv.Quote/Unquote(Go 문자열 리터럴 이스케이프), Go path.Clean/filepath.Clean(경로 정규화), base32hex/base16(RFC 4648 미포함).
