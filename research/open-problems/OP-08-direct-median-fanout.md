# OP-08. 직접 중앙값 커널을 비교-교환 네트워크 비용 밑으로 (median9 < 30, median25 < 146)

- 크레이트: `medianet` · 브랜치: `claude/medianet-direct-fanout` · 공통 규칙: [`_common.md`](_common.md)
- 출처: `research/medianet/RESULTS.md` 1절("All those costs are for compare-exchange networks"), 3절 커널 표

## 1. 문제

Dobbelaere 중앙값 네트워크 표의 cost 열(죽은 절반을 지운 live min/max 수)은 n=9: 30, n=25: 146, n=49: 410이다.
모두 **비교-교환(CE) 네트워크**에서 나온 값이다. 같은 값을 여러 번 읽을 수 있는(팬아웃 자유) min/max 프로그램은 더
넓은 클래스라 더 작을 수 있지만, 이 클래스로 이 값들을 이긴 공개 결과는 찾지 못했다(2026-12-09, Sekanina 2004의
진화 회로는 하한·표를 내지 않음). medianet은 이미 선택 커널에서 같은 기법(SAT 창 재합성 + 관측 가능성
don't-care)으로 tableau 98 -> 86, 294 -> 250을 얻었다. 직접 커널에는 아직 쓰지 않았다.

왜 쓸모 있나:

- **median9 (3x3 직접, 30 op)**: GPU 셰이더의 3x3 메디안, 비분리 경로, 퀵셀렉트 피벗 등에서 그대로 쓰는 커널이다.
  29 op 프로그램은 0-1 전수 2^9로 즉시 검증되고 누구나 옮겨 쓸 수 있다.
- **median25 (5x5 직접, 146 op)**: OpenCV `medianBlur`의 5x5 경로가 쓰는 바로 그 네트워크다(OpenCV 소스 주석 "85
  compare-exchanges, 146 min/max once unused halves are dropped"). 더 작은 프로그램은 OpenCV에 그대로 들어갈 수 있는
  개선이다(업스트림 제출은 사용자 승인 뒤).
- 결과는 동시에 MAJ_9·MAJ_25 단조 회로 크기의 새 상한이다.

## 2. 할 일

1. **median9.** `kernels/median9.mm`(30)에서 출발해 `research/medianet/search/resynth.py`를 창 10~20, 여러 시드,
   담금질 수용으로 돌린다. 병행해서 정확 합성 `research/medianet/exact/maj_cnf.py 9 29`(가중치 슬라이스 4·5, 252행)를
   kissat으로 푼다. SAT이면 바로 기록, UNSAT 증명이 나오면 그것도 결과(29개 불가). 이 스레드 이전 탐색 결과는
   이 파일 맨 아래 "프로브" 절에 있다.
2. **median25.** `kernels/median25.mm`(146)에 같은 재합성을 돌린다. 0-1 허용 입력은 무게 12·13(1,040만 행)이라 창의
   관측 가능성 계산이 비싸다. 비트 병렬(64행 단위 u64)로 바꾸고 C++/Rust로 옮긴다(`search/selhunt.cpp` 참고).
   다른 출발점: 열 정렬 + sel5x5(18x5 + 86 = 176, 공유 없음)보다 작은 조합, 또는 tableau 구성의 직접판.
3. **median49 (선택).** 410에서 같은 방법.
4. 커널이 줄면 `crates/medianet`의 `Method::Direct` 경로(현재 Auto는 분리형을 씀)에 반영하고 교차 벤치로 직접 경로
   처리량 변화를 적는다.

## 3. 검증 게이트

- `make -C crates/medianet verify`: 새 `.mm` 커널은 `medianet verify`가 0-1 전수(median25는 가중치 슬라이스)로 다시 증명.
- 정확 합성 UNSAT을 주장하면 `research/medianet/exact/certs/MAJ9_g29.cert`(drat-trim VERIFIED) + Makefile 타깃.
  `--distinct` 규칙 때문에 g=29 UNSAT 하나는 하한 30의 증명이 아니라 "정확히 29개 회로 없음"이다. 하한을 주장하려면
  `prove_lower_bound.sh 9 30`처럼 h = 29..1 전부를 반박해야 한다(현실적으로 어렵다).

## 4. 완료 기준

- median9 < 30 또는 median25 < 146 발견(기록) + RESULTS.md 3절 표와 README 반영. 또는
- 탐색 로그(시드, 창 수, 시간), g=29 정확 합성 결과(SAT/UNSAT/시간 초과), 다음 시도할 인스턴스.
- 중단 규칙: 6시간.

## 5. 겹치지 않게

MAJ_7은 OP-01, 선택 커널(sel*)은 OP-02. 공용 도구(`resynth.py`, `mmlib.py`) 개선은 main에 먼저 병합해 서로 쓴다.

## 프로브 (이 브리프를 쓴 스레드에서 실행, 2026-12-09)

- `resynth.py median9.mm OUT 600 SEED 12`, 시드 1·2 각 10분: 창 502개·593개를 시도해 개선 0(30에서 그대로).
  최대 창 12로는 이 출발점의 국소 최적이다. 창을 키우거나 출발점을 바꿔야 한다.
- `maj_cnf.py 9 29`(변수 127,020, 절 1,008,511, 252행)를 kissat 4.0.4로 20분: 답 없음(시간 초과).
  큐브 분할 없이 한 번에 푸는 것은 이 크기에서 어렵다. 첫 몇 게이트를 열거해 큐브로 나누는 것부터.
