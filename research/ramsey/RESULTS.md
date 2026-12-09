# R(5,5) 결과 (2026-12-09, 4 vCPU 샌드박스)

**한 줄 요약.** 43 ≤ R(5,5) ≤ 46은 그대로다. 대신 아래 세 가지를 기계 검증 가능한 형태로 남겼다.
방법과 보조정리 증명은 [README.md](README.md), 도구는 [crates/ramsey](../../crates/ramsey/README.md).

## 1. 재현 (모두 `make verify`가 다시 확인)

| 항목 | 결과 | 기록 |
|---|---|---|
| McKay 데이터 328개 + 여집합 | 656개 모두 (5,5,42)-그래프, 서로 비동형, 간선 423..430, 차수 19..22 | `make verify` (known) |
| 자기동형군 크기 | 212개 1, 116개 2 (McKay–Radziszowski 1997과 일치) | 같음 |
| 43정점 확장 | 656개 모두 없음. 그래프마다 RUP 반박(합계 29,896줄)을 DRAT 검사기로 확인, 0.5초 | [logs/extend656.log](logs/extend656.log) |
| 도구 검증: 전수 생성 | (3,4), (3,5), (3,6), (4,4)-그래프 개수가 McKay 표와 모든 차수에서 같음. R(3,4)=9, R(3,5)=14, R(3,6)=18, R(4,4)=18 재계산 | [logs/enumerate_*.log](logs) |

## 2. k정점 교체 폐포

| k | 부분그래프 | 한 정점 확장 수(평균/최대) | k개 재확장(표지) | 새 (5,5,42) | (5,5,43) | 시간 |
|---|---|---|---|---|---|---|
| 1 | 13,776 (41정점) | 1.34 / 6 | 18,500 | 0 | 0 | 1.8초 |
| 2 | 282,408 (40정점) | 3.65 / 24 | 501,227 | 0 | 0 | 38초 (4스레드) |
| 3 | 3,765,440 (39정점) | 7.92 / 186 | 8,706,868 | 0 | 0 | 647초 (2스레드) |

교차 검증: 무작위 부분그래프 700개(k=1: 300, k=2: 300, k=3: 100)에서 정의대로 쓴 독립 SAT 인코딩
(`crosscheck_swap.py`, CaDiCaL로 모든 해를 셈)과 한 정점 확장 수, 재확장 수, 43정점 확장 수(0)가 모두 같았다
([logs/crosscheck_swap.log](logs/crosscheck_swap.log)).

**정리 (계산).** 어떤 (5,5,43)-그래프도 알려진 656개 (5,5,42)-그래프 중 하나의 39정점 유도 부분그래프를 포함하지 않는다.
같은 계산의 부산물로, 알려진 집합은 3정점 교체에 닫혀 있다.

## 3. 소수 차수 자기동형을 가진 (5,5,43)-그래프

표의 각 줄은 "길이 p 순환 k개 + 고정점 f개"로 이루어진 자기동형을 가진 (5,5,43)-그래프가 없다는 주장의 근거다.
`plain`은 추가 가정 없는 DRAT 증명, `sb`/`sb2`는 대칭 깨기 정규형 논증 + DRAT, `deg`는 R(4,5)=25에서 나온 차수 18..24
제약 + DRAT, `F1/F2/F3`은 README의 보조정리(F1은 R(3,5)=14만 사용). 시간은 증명을 낸 CaDiCaL 실행 하나의 시간,
보조정리는 해당 순환 유형을 모두 덮는다. `crates/ramsey/certs/sym/MANIFEST`에 있는 인증서는 `make verify`(quick)와
`make verify-full`(full)이 다시 검사하고, 큰 증명은 `sym_campaign.py`로 다시 만든다(시드는 results.jsonl에 기록).

<!-- TABLE -->
| p | k | fixed | status |
|---|---|---|---|
| 43 | 1 | 0 | UNSAT (plain), 0.19 s, 2365 lemmas |
| 41 | 1 | 2 | UNSAT (plain), 0.11 s, 2999 lemmas |
| 37 | 1 | 6 | UNSAT (plain), 0.12 s, 832 lemmas |
| 31 | 1 | 12 | UNSAT (plain), 0.13 s, 851 lemmas |
| 29 | 1 | 14 | UNSAT (plain), 0.18 s, 1264 lemmas |
| 23 | 1 | 20 | UNSAT (plain), 0.25 s, 715 lemmas |
| 19 | 2 | 5 | UNSAT (plain), 0.29 s, 470 lemmas |
| 19 | 1 | 24 | UNSAT (plain), 0.64 s, 2351 lemmas |
| 17 | 2 | 9 | UNSAT (plain), 0.32 s, 827 lemmas |
| 17 | 1 | 26 | UNSAT (plain), 0.9 s, 864 lemmas |
| 13 | 3 | 4 | UNSAT (plain), 6.62 s, 110596 lemmas |
| 13 | 2 | 17 | UNSAT (plain), 2.15 s, 45974 lemmas |
| 13 | 1 | 30 | UNSAT (deg+sb), 2.49 s, 8186 lemmas; also lemma F1 |
| 11 | 3 | 10 | UNSAT (plain), 2.24 s, 28019 lemmas |
| 11 | 2 | 21 | UNSAT (plain), 2.49 s, 54549 lemmas |
| 11 | 1 | 32 | UNSAT (deg+sb), 3.09 s, 8352 lemmas; also lemma F1 |
| 7 | 6 | 1 | open (not tried) |
| 7 | 5 | 8 | UNSAT (sb), 5.42 s, 131032 lemmas |
| 7 | 4 | 15 | UNSAT (sb), 1.86 s, 13594 lemmas |
| 7 | 3 | 22 | UNSAT (plain), 66.64 s, 1760121 lemmas |
| 7 | 2 | 29 | UNSAT (deg+sb), 2.87 s, 769 lemmas; also lemma F1 |
| 7 | 1 | 36 | UNSAT (deg+sb), 6.56 s, 8065 lemmas; also lemma F1 |
| 5 | 8 | 3 | UNSAT (deg+sb3, cube-and-conquer: 215 cubes, 27 by propagation), 14999 CPU-s, 82406638 lemmas |
| 5 | 7 | 8 | UNSAT (deg+sb2), 140.17 s, 1439186 lemmas |
| 5 | 6 | 13 | UNSAT (deg+sb2), 18.69 s, 564449 lemmas |
| 5 | 5 | 18 | UNSAT (deg+sb2), 9.88 s, 367975 lemmas |
| 5 | 4 | 23 | UNSAT (deg+sb2), 7.33 s, 286510 lemmas |
| 5 | 3 | 28 | UNSAT (deg+sb), 5.19 s, 131502 lemmas; also lemma F1 |
| 5 | 2 | 33 | UNSAT (deg+sb), 4.7 s, 49036 lemmas; also lemma F1 |
| 5 | 1 | 38 | lemma F1 |
| 3 | 14 | 1 | open (not tried) |
| 3 | 13 | 4 | open (not tried) |
| 3 | 12 | 7 | open (tried: deg+sb2 TIMEOUT 600s) |
| 3 | 11 | 10 | UNSAT (deg+sb2, cube-and-conquer: 169 cubes, 113 by propagation), 4886 CPU-s, 33079713 lemmas |
| 3 | 10 | 13 | UNSAT (deg+sb2, cube-and-conquer: 57 cubes, 42 by propagation), 782 CPU-s, 7606745 lemmas |
| 3 | 9 | 16 | UNSAT (deg+sb2), 28.03 s, 825805 lemmas |
| 3 | 8 | 19 | UNSAT (deg+sb2), 19.66 s, 939584 lemmas |
| 3 | 7 | 22 | UNSAT (deg+sb2), 3.56 s, 7546 lemmas |
| 3 | 6 | 25 | UNSAT (deg+sb2), 4.9 s, 17434 lemmas |
| 3 | 5 | 28 | UNSAT (deg+sb2), 3.44 s, 1791 lemmas |
| 3 | 4 | 31 | UNSAT (deg+sb2), 3.96 s, 4718 lemmas; also lemma F3 |
| 3 | 3 | 34 | UNSAT (deg+sb2), 4.94 s, 612 lemmas; also lemma F3 |
| 3 | 2 | 37 | UNSAT (deg+sb2), 6.83 s, 675 lemmas; also lemma F3 |
| 3 | 1 | 40 | UNSAT (deg+sb2), 8.44 s, 320 lemmas; also lemma F3 |
| 2 | 21 | 1 | open (not tried) |
| 2 | 20 | 3 | open (not tried) |
| 2 | 19 | 5 | open (not tried) |
| 2 | 18 | 7 | open (not tried) |
| 2 | 17 | 9 | open (not tried) |
| 2 | 16 | 11 | open (not tried) |
| 2 | 15 | 13 | open (not tried) |
| 2 | 14 | 15 | open (not tried) |
| 2 | 13 | 17 | open (not tried) |
| 2 | 12 | 19 | open (tried: deg+sb2 TIMEOUT 300s) |
| 2 | 11 | 21 | open (tried: deg+sb2 TIMEOUT 300s) |
| 2 | 10 | 23 | open (tried: deg+sb2 TIMEOUT 300s) |
| 2 | 9 | 25 | open (tried: deg+sb2 TIMEOUT 300s) |
| 2 | 8 | 27 | open (tried: deg+sb2 TIMEOUT 300s) |
| 2 | 7 | 29 | open (not tried) |
| 2 | 6 | 31 | open (not tried) |
| 2 | 5 | 33 | open (not tried) |
| 2 | 4 | 35 | open (not tried) |
| 2 | 3 | 37 | open (not tried) |
| 2 | 2 | 39 | lemma F2 |
| 2 | 1 | 41 | lemma F2 |

42 of 65 cycle types closed.
<!-- /TABLE -->

## 해석과 한계

- 이 표는 "(5,5,43)-그래프가 있다면 대칭이 거의 없어야 한다"는 쪽의 부분 결과다. 알려진 (5,5,42)-그래프도 116개만
  위수 2 자기동형을 가지고 212개는 자기동형이 없으므로, 열린 경우(특히 p = 2, 3의 고정점이 적은 경우)는 원래 문제와
  가까운 난이도이고, 모든 경우를 닫아도 R(5,5)=43이 되지는 않는다(자기동형이 없는 그래프가 남는다).
- 위수 7·고정점 1개 경우는 2026년 10월 공개 저장소(diaztapiarodrigo/ramsey-r55-z7-refutation)가 큐브 237개로
  먼저 닫았다. 나머지 순환 유형에 대한 체계적 분류는 찾지 못했지만(2026-12-09 검색), 미발표 결과가 있을 수 있다.
- DRAT 검사는 이 저장소의 검사기(전진 RUP/RAT 검사)로 했다. drat-trim으로도 돌리면 더 좋지만 이 환경에서는 외부
  저장소를 받을 수 없어 하지 못했다. 대신 검사기 자체를 단위 테스트(거짓 보조정리, 빠진 빈 절, 삭제 후 재유도)와
  음성 게이트(유효한 증명을 만족 가능한 공식에 대어 거부되는지)로 확인했고, 공식은 Rust와 Python 생성기 두 벌이
  같은 절 집합을 내는지 매 경우 비교했다.
- 같은 공식도 절 순서에 따라 1초 또는 10분 이상 걸렸다(예: p=13, k=2는 시드 1이 30초 제한 초과, 시드 2가 2.15초).
  대칭 깨기 없는 일반 SAT는 R(3,5) ≤ 14(91변수)도 300초 안에 못 풀었다. 43정점 일반 공식(903변수)으로 상한을
  공략하는 것은 의미가 없다.
