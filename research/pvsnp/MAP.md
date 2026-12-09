# P vs NP 지도: 무엇이 알려져 있고 어디가 막혔나 (2026-12-09 기준)

이 문서는 공략 기록(`ATTEMPTS.md`)이 기대는 사실 목록이다. 고전 결과는 교과서 수준의 사실로 적고, 2026년 결과는 이 스레드에서 직접 읽은 출처를 단다.

## 1. 무엇을 보이면 되나

- P ≠ NP를 보이려면 NP의 한 문제가 다항 시간에 풀리지 않음을 보이면 된다. P ⊆ P/poly이므로 **NP 함수 하나에 초다항 회로 크기 하한**을 주면 충분하다(필요하지는 않다).
- P = NP를 보이려면 SAT 같은 NP-완전 문제의 다항 시간 알고리즘 하나면 된다.
- 셈 논법(Shannon 1949)으로 거의 모든 n변수 함수는 회로 크기 약 2^n/n이 필요하다. 문제는 **명시적** 함수(특히 NP 안의 함수)에 대한 하한이다.

## 2. 명시적 함수에 대한 최선의 하한

| 모델 | 최선 하한 | 출처 |
|---|---|---|
| 일반 회로 B2 (팬인 2, 모든 게이트) | **3.5n − O(log n)** | Mishra–Santhanam, ECCC TR26-260 (2026). 아핀 분산기(affine disperser)에 대해, 매개변수 공간을 바꿔 가는 게이트 소거와 포텐셜 W = 2s + 3q + Σwt. 논문 1.6절: 주 증명을 AI 도구에서 끌어냄 |
| 같은 모델, 이전 기록 | 3.1n − o(n), (3 + 1/86)n, 3n | Li–Yang (STOC 2022), Find–Golovnev–Hirsch–Kulikov (FOCS 2016), Blum (1984) |
| De Morgan 회로 U2 (XOR 없음) | 5n − o(n) | Iwama–Lachish–Morizumi–Raz (2002) |
| De Morgan 공식 | n^(3−o(1)) | Håstad (1998), Tal (2014). KRW 추측이 참이면 P ⊄ NC¹ |
| 상수 깊이 AC⁰, AC⁰[p] | 지수 하한 (PARITY, MOD_q) | Ajtai, Furst–Saxe–Sipser, Håstad, Razborov, Smolensky (1983–1987) |
| ACC⁰ | NQP ⊄ ACC⁰ | Williams (2011, NEXP), Murray–Williams (2018) |
| 단조 회로 | CLIQUE에 지수 하한 | Razborov (1985), Alon–Boppana (1987). Tardos(1988) 때문에 일반 회로로 옮겨지지 않음 |

초선형(superlinear) 하한조차 일반 회로에서는 하나도 없다. P ≠ NP에 필요한 초다항 하한과의 거리는 이 표가 보여 준다.

## 3. 장벽: 알려진 기법이 원리적으로 못 넘는 벽

| 장벽 | 내용 | 막는 것 |
|---|---|---|
| 상대화 (Baker–Gill–Solovay 1975) | P^A = NP^A인 오라클 A와 P^B ≠ NP^B인 B가 있다 | 대각선화, 시뮬레이션처럼 오라클을 붙여도 그대로 성립하는 논증 |
| 자연 증명 (Razborov–Rudich 1997) | 의사난수 함수가 있으면, 구성적이고(진리표에서 다항 시간 판정) 넓은(무작위 함수 대부분이 가진) 성질로는 P/poly 하한을 못 보인다 | 회로 하한용 조합 측도 대부분 |
| 대수화 (Aaronson–Wigderson 2009) | 상대화를 산술화(저차 확장 오라클)까지 넓혀도 P vs NP를 못 가른다 | IP = PSPACE 류의 산술화 기법 |
| 국소성 장벽 (Chen–Hirahara–Oliveira–Pich–Rajgopal–Santhanam 2020) | 하드니스 증폭(magnification) 정리가 요구하는 하한은 작은 팬인 오라클 게이트를 허용해도 성립하는 기존 기법으로는 못 얻는다 | 하드니스 증폭 경로 |
| 게이트 소거의 한계 (Golovnev–Hirsch–Knop–Kulikov 2016) | 변수 대입만 쓰는 게이트 소거로는 5n을 넘는 하한을 보일 수 없는 함수족이 있다 | 2절 표의 일반 회로 하한 기법 |
| 발생 장애물 부재 (Bürgisser–Ikenmeyer–Panova 2019) | GCT에서 "발생(occurrence) 장애물"만으로는 permanent vs determinant를 못 가른다 | 기하 복잡도 이론의 가장 단순한 형태 |

## 4. 작은 n의 정확값: 지금 붐비는 곳

| 대상 | 상태 (2026-12) | 출처 |
|---|---|---|
| 5변수 이하 모든 함수의 B2 회로 크기 | 정확히 알려짐 (Knuth의 전수 계산) | TAOCP 7.1.2 |
| MOD3 (입력 중 1의 개수 mod 3), Knuth 추측 3n − 5 − [(n+r) ≡ 0 mod 3] | n ≤ 5 참. n = 6, r ≠ 0은 2026년 10월 13으로 확정 주장(LRAT 13,439개, Lean, 리뷰 전). n = 7은 r = 2만 15로 확정, r = 0, 1은 15 또는 16 | [wevial/mod3-6-circuit-size](https://github.com/wevial/mod3-6-circuit-size) (README에 Claude가 수학·코드를 했다고 명시), [colpg/proving-ground-mod3](https://github.com/colpg/proving-ground-mod3) |
| 6입력 대칭함수 35종 | 21종 정확값, 14종 간격 1–3게이트. 미해결 14종(가중치 0..6의 값): 0101000, 1101000, 0011000, 1011000, 0111000, 1100100, 0110100, 0101100, 1011100, 1010010, 0110010, 1001010, 0111010, 1000110. 12-02에 네 종의 상한이 한 게이트씩 내려감(1101000·0110100·0101100 → 14, 0111000 → 13). 12-09 저장소 주인이 64행 전부로 확인했지만 새 저장소의 열 가지 함수군 밖이라 추가하지 않음 | [circuit_improvement 이슈 13](https://github.com/alexanderskulikov/circuit_improvement/issues/13) (2026-12-02, 12-09) |
| THR3_6, MAJ_7 등 회로 기록 | 에이전트들이 상한을 갱신 중. THR3_6는 12게이트 불가가 계산으로만 나옴(증명서 없음) | [colpg/proving-ground-circuit-records](https://github.com/colpg/proving-ground-circuit-records) |

The Colony의 Proving Ground, PvsNP-Cartography 같은 AI 에이전트 프로젝트가 이 영역을 동시에 파고 있다. 새 결과를 주장하기 전에 위 저장소부터 다시 봐야 한다.

## 5. AI 보조 수학의 최근 사례 (방법론 참고)

- **Anthropic, 리만 제타 (2026-11)**: 임계선 위 영점 비율 하한을 41.6%에서 67.2%로. 리만 가설 "직접 공략"의 첫 650여 아이디어는 실패했고, 결과는 그 부산물이었다. 약 60개 하위 에이전트, 수천 번의 수치 검사, 문헌 54편 대조, Lean 형식화, 전문가 검토. 리만 가설 자체에 대해서는 "이 기법이 증명으로 이어질 것으로 기대하지 않는다"고 적었다. [출처](https://www.anthropic.com/research/riemann-zeta)
- **Mishra–Santhanam 3.5n (2026)**: 저자들이 증명을 AI 도구에서 끌어냈고, 자신들은 검증·단순화·서술을 했다고 밝힘.
- 공통점: 큰 문제를 "직접" 풀지 않고, 가장 최근의 구체적 결과 하나를 붙잡아 한 단계 밀었다. 검증(형식 증명, 전문가, 독립 재계산)이 결과의 절반이다.
