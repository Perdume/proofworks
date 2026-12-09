# OP-01. 7개 값의 중앙값에 필요한 최소 min/max 수 (MAJ_7 단조 회로 크기)

- 크레이트: `medianet` · 브랜치: `claude/medianet-maj7-exact` · 공통 규칙: [`_common.md`](_common.md)
- 출처: `research/medianet/RESULTS.md` 2절 "MAJ_7 is not settled here"

## 1. 문제

min/max 직선 프로그램이 모든 실수 입력에서 중앙값을 내는 것은 같은 프로그램을 AND/OR 회로로 읽었을 때
0-1 입력에서 다수결 MAJ_n을 계산하는 것과 동치다(0-1 원리). 그래서 "7개 값의 중앙값에 min/max가 최소 몇 번
필요한가" = "MAJ_7의 팬인 2, 팬아웃 자유 단조 회로의 최소 크기"다.

| n | 상한 | 하한 | 상태 |
|---:|---:|---:|---|
| 3 | 4 | 4 | 정확 (DRAT, `research/medianet/exact/certs/MAJ3_lb4.cert`) |
| 5 | 10 | 10 | 정확 (DRAT, `MAJ5_lb10.cert`, 10-op 프로그램 `crates/medianet/kernels/median5_exact.mm`) |
| 7 | 20 | 미확정 | Dobbelaere 13-CE 네트워크의 live 비용 20 |

문헌(2026-12-09 확인): Dobbelaere 중앙값 네트워크 표의 cost 열은 비교-교환(CE) 네트워크만 다룬다.
팬아웃이 자유로운 min/max 프로그램은 더 넓은 클래스다. MAJ-3 게이트 기저의 정확값(Testa 외, IEEE TC 2018)과
전체 이진 기저의 SAT 회로 최소화(Kulikov 외 2018, 2022)는 있지만, AND/OR 기저의 MAJ_7 정확값은 찾지 못했다
(`research/phase0-redteam/AUDIT.md` 79행, `RESULTS.md` 1절).

## 2. 지금까지의 시도

- 인코딩: `research/medianet/exact/maj_cnf.py` (가중치 슬라이스 3·4의 70행만 제약, 첫 게이트 AND(x0,x1) 고정,
  인접 독립 게이트 colex 순서, 입력 첫 사용 순서, `--distinct`). g=20 인스턴스 163,548절.
- kissat 4.0.4 + DRAT: "정확히 19개", "정확히 18개" 각 1시간 25분, 하한 사슬의 첫 단계 "정확히 17개" 45분,
  모두 답 없음(증명 파일 2.2/2.0/1.5 GB).
- 하한 증명기 `prove_lower_bound.sh N G OUT`은 h = G-1..1을 각각 반박한다(`--distinct` 때문에 g-1 UNSAT 하나로는
  하한이 안 됨).

## 3. 할 일

세 갈래를 병행하고, 어느 쪽이든 먼저 닫히는 결과를 기록한다.

1. **상한 공략 (19개 찾기).** 성공하면 모든 CE 네트워크보다 작은 7-중앙값 프로그램이라는 새 기록이다.
   - 20-op 프로그램에서 `research/medianet/search/resynth.py`(관측 가능성 don't-care 포함 창 재합성)를
     큰 창(10~20 op)과 여러 시드로 돌린다.
   - g=19 SAT 인스턴스에 국소 탐색 계열 솔버(예: kissat `--sat` 설정, yalsat, CCAnr)와 큐브 분할을 쓴다.
   - 찾으면 `kernels/median7_exact.mm`로 넣는다. 검증은 `medianet verify`(2^7 전수, 즉시).
2. **하한 공략 (게이트 제거 + 작은 문턱 함수 정확값).**
   - x6=0을 넣으면 MAJ_7은 THR_4^6, x6=1이면 THR_3^6이 된다. 입력 하나를 상수로 고정하면 그 입력을 읽는
     게이트가 최소 하나(대개 둘) 사라진다. 그래서 size(MAJ_7) >= size(THR_k^6) + (제거되는 게이트 수)이다.
   - 먼저 n <= 6의 모든 THR_k^n 단조 회로 정확값을 같은 인코딩(문턱 k 일반화)과 DRAT로 구해 표로 남긴다.
     이 표 자체가 공개된 적 없는 결과일 가능성이 높다(확인 후 기록).
   - 입력의 팬아웃 하한(최소 회로에서 각 입력은 2번 이상 읽힌다 등)을 증명해 SAT 인스턴스에 절로 넣는다.
     각 보조정리는 별도 SAT/전수 검사로 확인하고 `exact/LEMMAS.md`에 적는다.
3. **정확값 공략 (큐브 앤 컨커).**
   - 첫 3~4개 게이트의 비동형 구조를 열거해 큐브로 나누고, 큐브마다 kissat + DRAT를 돌린다(4코어 병렬).
     각 큐브의 증명은 작게 유지되고 따로 검사된다. 큐브들의 합이 전체를 덮는다는 것은 "원래 CNF ∧ ¬(큐브들의
     합)"의 UNSAT 증명 하나로 확인한다.
   - 대칭 깨기 강화: S7 × 자기쌍대성(AND<->OR 교환 + 입력 보수)의 정규형을 첫 게이트 이후로 넓힌다.

## 4. 검증 게이트 (`make -C crates/medianet verify-full`)

- 새 하한 L을 주장하면 `research/medianet/exact/certs/MAJ7_lb<L>.cert`(h = L-1..1 전부 UNSAT, drat-trim VERIFIED,
  CNF·증명 해시)를 커밋하고 Makefile `certs` 목록에 추가한다. 큐브 방식이면 큐브 목록 파일과 덮개 증명을 함께
  두고, 재현 스크립트가 같은 해시를 내야 한다.
- 새 상한(19)은 `.mm` 커널 + `medianet verify` 통과.
- 재현 시간이 1시간을 넘는 증명은 `verify-full`이 아니라 별도 타깃(`make certs-maj7`)으로 두고, `verify-full`은
  커밋된 증명 해시와 작은 큐브 몇 개만 다시 검사한다.

## 5. 완료 기준

다음 중 하나를 RESULTS.md 2절 표에 반영하면 끝이다.

- (a) MAJ_7 정확값 확정: 상한 프로그램 + 하한 인증서.
- (b) 19-op(또는 더 작은) 7-중앙값 프로그램 발견. 하한이 미확정이면 그렇게 적는다.
- (c) 둘 다 실패하면, 입증된 하한 L(< 20)과 THR_k^n(n <= 6) 정확값 표, 시도한 큐브·시간·미해결 인스턴스 목록.

중단 규칙: 6시간 동안 하한도 상한도 움직이지 않고 THR 표도 끝났으면 (c)로 마무리한다.
