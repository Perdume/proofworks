# srscert

외부 의존성 0개의 **문자열 재작성 시스템(SRS) 종료성 증명서 검사기**. `no_std`, `forbid(unsafe_code)`,
wasm32 빌드. SAT 풀이기가 찾은 행렬 해석 증명을 정수 산술로 다시 계산해, 풀이기·인코더를 믿지 않고도
증명을 받아들일 수 있게 한다. 콜라츠 의미 모듈이 증명서의 `claim` 줄을 Yolcu–Aaronson–Heule(YAH)의
혼합 2·3진 시스템과 대조해 "이 증명서가 콜라츠 함수에 대해 무엇을 증명하는가"를 문장으로 낸다.

- **검사기** `srscert::check`: 자연수 행렬 해석(Endrullis–Waldmann–Zantema 2008)과 arctic(max-plus)
  해석(Koprowski–Waldmann 2009)의 단계별 상대 종료. 정규 문자열 `S w E`(시작·끝 표지) 위에서의 종료를
  확인한다. 모든 곱셈·덧셈은 `checked_*`이며 넘침은 거부(감싸기 없음). 방향 `R`은 문자열을 뒤집어
  시작·끝 역할을 바꾼다.
- **콜라츠 의미** `srscert::collatz`: 규칙이 정확히 YAH 시스템 `T`, `S`, 잔여류 분할 시스템
  (`C`, `Ceven`, `Todd` mod `2^k`)인지, 모든 규칙이 산술적으로 맞는지(아핀 값 비교) 확인하고 정리를 출력한다.
- **그래프 증명기** `srscert::graph`: 증명서 없이 "맵 G의 모든 비수렴 궤적은 `n mod 2^k ∈ A`를 무한히
  자주 지난다"를 판정한다. 잔여류 전이 그래프의 강연결성분마다 고립 사이클(2진 고정점 `β/(γ−α)`)이나
  정수 퍼텐셜(Bellman–Ford, `log2 3`의 위쪽 수렴분수 `P/Q`, `3^Q < 2^P`를 큰 정수로 확인)을 찾고,
  `N1` 아래 수는 직접 1까지 돌린다. 팽창 사이클을 품은 분기형 성분이 있으면 "판정 불가"를 낸다.

## CLI

```text
srscert check FILE...              증명서 검사, 증명된 정리를 한 줄씩 출력
srscert graph MAP K CLASSES        MAP = C | T | S, 예: srscert graph C 4 6
srscert system T | S | avoid K KIND CLASSES   명제가 가리키는 규칙 출력
```

## 증명서 형식

```text
srscert 1
# 주석은 줄 전체만. claim: T-minus L>R | S-minus L>R | avoid K KIND c1,c2
claim avoid 3 Todd 1,5
startsym B
endsym E
rule fttE 1ftE
rule fE E
...
step natural 2 L
remove fE>E
sym 0 mat 4 1 / 0 3 ; 0 0
sym B row 1 0
sym E vec 0 1
sym f mat 2 1 / 0 1 ; 0 0
...
endstep
step arctic 3 L
...
qed
```

`step natural|arctic 차원 L|R` 다음 `remove`가 이 단계에서 엄격 감소해 지워지는 규칙이다.
시작 표지는 행벡터(`row`), 끝 표지는 상수 열벡터(`vec`), 내부 기호는 `행렬 ; 상수 벡터`(arctic은 `-`가 −∞)이고
방향이 `R`이면 시작·끝의 역할이 바뀐다.

## 게이트

`make verify` (crate 폴더에서, 또는 루트에서 `make verify.srscert`):

1. hygiene: `#![no_std]`, `#![forbid(unsafe_code)]`, `src/`에 `unsafe` 없음
2. `wasm32-unknown-unknown` no_std 빌드
3. `cargo test --release`: 저장된 증명서 전부 통과, 생성한 시스템이 논문에 인쇄된 규칙과 같음,
   망가뜨린 증명서 9종(단계 삭제, 틀린 claim, 규칙 추가, 비엄격 제거, 비단조 계수, natural의 −∞,
   넘침, 틀린 산술, 종료하지 않는 `3n−1` 시스템) 거부, `graph-claims.txt`의 증명 45건·미판정 53건 일치
4. `srscert check research/collatz/srs/certs/*.cert`

`make verify-full`은 독립 Python 검사기(`research/collatz/srs/pycheck.py`, 코드 공유 없음)로 같은
증명서를 다시 보고, `graph.py`로 mod 16 단일 잔여류 분류(증명 가능한 것은 정확히 6, 12)를 재도출한다.

## 결과

콜라츠 추측은 풀지 못했다. 이 크레이트가 검사하는 것은 YAH 표 1의 11개 부분 시스템 재현, mod 4·mod 8
잔여류 명제, 그리고 새로 증명한 mod 16·mod 32 명제다. 표와 음성 결과는
[research/collatz/RESULTS.md](../../research/collatz/RESULTS.md), 시도와 레드팀은
[research/collatz/ATTEMPTS.md](../../research/collatz/ATTEMPTS.md).

## Lean 4 교차 검증

그래프 증명기가 증명하는 콜라츠 맵(C) 정리 43건은 전부 Lean에서 콜라츠 함수의 정의로부터 다시 증명했다
(core Lean만, 공리 `propext, Classical.choice, Quot.sound`). `6`·`12 (mod 16)`은 손으로 쓴
[lean/Srscert/Mod16.lean](../../lean/Srscert/Mod16.lean), 나머지는 `research/collatz/srs/lean_gen.py`가
`graph-claims.txt`에서 생성한 [lean/Srscert/Avoid.lean](../../lean/Srscert/Avoid.lean). S 맵 정리 2건은
[lean/Srscert/SMap.lean](../../lean/Srscert/SMap.lean). 루트에서 `make lean`.

## 한계

- 검사하는 것은 정규 문자열 위의 종료다. 모든 문자열로의 확장은 YAH Lemma 3.16(타입 도입)에 기댄다.
- 해석 계수는 `u128` 안에서만 받는다(넘으면 거부). 실제 증명서의 계수는 한 자릿수다.
- 그래프 증명기의 `N1` 상한은 5·10^7이다(넘으면 판정 불가로 처리).
