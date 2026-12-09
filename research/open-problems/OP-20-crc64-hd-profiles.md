# OP-20. 널리 쓰는 CRC-64 다항식의 해밍 거리(HD) 표 빈칸 채우기 + `checksum` HD 프로필

- 크레이트: `checksum` (기존, CRC-64/XZ 보유) · 브랜치: `claude/checksum-crc64-hd` · 공통 규칙: [`_common.md`](_common.md)
- 연구 폴더: `research/checksum-hd/`

## 1. 문제와 근거

CRC를 고를 때 기준은 "데이터 길이 n비트까지 HD가 얼마인가"(= w비트 이하 오류를 몇 비트 길이까지 전부 잡는가)다.
Koopman의 CRC Polynomial Zoo가 이 표의 표준 출처인데, **64비트 쪽은 "UNDER CONSTRUCTION"(마지막 갱신 2019-11)** 이고
CRC-64-ECMA(xz, Go `crc64.ECMA`가 쓰는 ECMA-182), Jones(Redis가 쓰는 다항식) 행에 `?HD=n?` 빈칸과 `>=` 하한만 있는 칸이 많다
(https://users.ece.cmu.edu/~koopman/crc/crc64.html). NVMe 명세의 CRC-64/NVME(Rocksoft 다항식 0xAD93D23594C93659)는 표에
아예 없다. 저장 시스템(xz, Redis RDB, NVMe 종단 보호, Go 표준 라이브러리)이 이 다항식들을 실제로 쓰므로 빈칸이 실용적 의미가 있다.

검증 구조: 상한(이 길이에서 HD가 w 이하로 떨어진다)은 **무게 w 코드워드 하나**를 지수 목록으로 내면 다항식 나눗셈 한 번으로
수 밀리초에 확인된다. 하한(이 길이까지는 무게 w 코드워드가 없다)은 전수 탐색이 필요하므로, 독립 구현 두 개가 같은 답을 내고
작은 길이에서 무차별 대입과 일치하는지로 검증한다.

## 2. 할 일

1. **기준표.** Koopman 64비트 표(및 notes 페이지의 표기 규칙)를 `research/checksum-hd/koopman64.tsv`로 옮기고 빈칸·하한 칸을
   표시한다. 대상 다항식: ECMA-182, Jones, ISO(0x1B), NVMe(Rocksoft), Go ISO/ECMA, 그리고 Koopman 표의 추천 다항식.
2. **계산.**
   - w = 2: GF(2)[x]에서 g를 인수분해하고 x의 위수를 구한다(2^k - 1의 소인수분해 필요, 작은 표로 충분).
   - w = 3: x^a + x^b + 1 ≡ 0 (mod g)의 최소 해. 길이 N까지 x^i 해시 표 또는 아기걸음-거인걸음.
   - w = 4..8: 중간에서 만나기(정렬된 x^a + x^b 표 두 개의 충돌). 메모리 한도 안에서 어디까지 가능한지 먼저 잰다.
   - 결과마다 상한 증인(지수 목록)을 `witnesses/<poly>_w<w>.txt`로 남긴다.
3. **독립 검증.** Rust 구현과 Python(또는 Go) 구현을 따로 두고, 작은 길이(예: n <= 2,000, w <= 4)는 전수 무차별 대입과 대조.
4. **도구.** `checksum`에 CRC-64/NVME, CRC-64/Jones(Redis), CRC-64/GO-ISO 추가(RevEng 카탈로그 검사값 일치), README에
   다항식별 HD 표(이번 계산 결과 포함, 출처 표기), 그리고 임의 CRC 다항식의 HD를 작은 길이까지 재는 `checksum hd` CLI.

## 3. 검증 게이트 (`make verify.checksum`, 무거운 것은 `verify-full`)

- 새 CRC 변형: RevEng 검사값("123456789") 일치 + 기존 구현과 무작위 입력 차분.
- 증인 파일 전부: 지수 목록의 다항식이 g로 나누어떨어지고 무게·길이가 표와 일치(수 초).
- 하한: 작은 범위 전수 대조는 `verify`, 전체 재계산은 `verify-full`.

## 4. 완료 기준

- Koopman 64비트 표의 빈칸 중 계산 가능한 것을 채운 표 + 증인 + CRC 변형 3종 + `checksum hd`.
- 중단 규칙: 계산 전체 8시간. 못 채운 칸은 "어디까지 확인했는지"를 하한으로 기록.
