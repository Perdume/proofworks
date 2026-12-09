# OP-17. Protocol Buffers 단일 해석 검증기 `protocanon` (파서 차분 + 정규 인코딩 전단사 증명)

- 크레이트: 새 `protocanon` · 브랜치: `claude/protocanon-core` · 공통 규칙: [`_common.md`](_common.md)
- 성격: tarsync(TAR, 다른 스레드가 증명 중)와 같은 "형식 비모호성 + 실제 파서 결함 + 거부형 무의존 도구" 계열의 protobuf판.

## 1. 문제와 근거

- protobuf 와이어 형식은 같은 메시지를 여러 바이트열로 쓸 수 있다(필드 순서, 같은 비반복 필드의 중복과 병합, 패킹/비패킹 반복 필드,
  긴 varint(오버롱), 알 수 없는 필드, 기본값의 명시 여부). 서명·해시·중복 제거가 바이트열 위에서 이뤄지면 이것이 가변성(malleability)이
  되고, 파서마다 다르게 읽으면 검사기와 실행기가 다른 메시지를 본다. Cosmos SDK는 이 때문에 ADR-027(결정론 직렬화 규칙)과 ADR-076
  (트랜잭션 가변성)을 따로 두고 있다([ADR-027](https://docs.cosmos.network/main/build/architecture/adr-027-deterministic-protobuf-serialization)).
- 빈틈: 스키마를 받아 "이 바이트열이 ADR-027식 정규형인가"와 "주요 파서들이 이 바이트열을 같은 메시지로 읽는가"를 함께 판정하는
  무의존 도구가 Rust에 없다(스레드가 crates.io·문헌을 다시 확인하고, 있으면 차이를 적는다). Buf `protovalidate`는 값의 의미 검증이지
  바이트 정규성 검증이 아니다.

## 2. 할 일

1. **차분 하네스.** 같은 스키마(FileDescriptorSet)로 protobuf-go(google.golang.org/protobuf), Python(upb 백엔드), Java, prost(Rust),
   protobuf-es(JS), C++ 중 이 컨테이너에서 받을 수 있는 것을 오라클로 고정(버전·해시는 `scripts/oracle-pins.env` 방식). 각 파서가 바이트열을
   읽어 낸 메시지를 정규 JSON(또는 텍스트 형식)으로 덤프해 비교한다.
2. **결함 헌팅.** 오버롱 varint, 필드 번호 0·19000~19999·최댓값 경계, 와이어 타입 불일치, 비반복 메시지 필드 중복의 병합 규칙, 문자열의
   잘못된 UTF-8(proto3 검사), packed/unpacked 혼합, 그룹(START/END_GROUP), 맵 엔트리 중복 키, oneof 마지막 값 규칙, 알 수 없는 필드 보존,
   길이 오버플로를 체계적으로 생성(퍼저 + 문법 기반)해 파서 간 불일치를 최소 재현으로 줄인다. **보안 영향이 있는 불일치(검사 우회,
   서명 가변성 악용 경로, 충돌·자원 고갈)는 공개 저장소에 넣지 않고 `/mnt/project-files/protocanon-private/`에 둔다.**
3. **정규형 명세와 증명 (난제 축).** ADR-027 규칙을 출발점으로 정규형을 정의하고, 스키마가 주어졌을 때 "정규 바이트열 <-> 메시지 값"이
   전단사임을 보인다: (a) 디코드 후 정규 인코드가 항등인 바이트열 = 정규형, (b) 정규형끼리 같은 메시지면 바이트가 같다. 메시지 깊이·필드 수가
   유계인 공간에서 전수(작은 스키마 묶음)와 무작위 대규모 시험으로 확인하고, 일반 스키마에 대한 논증은 글로 남긴다. 그리고 "정규형 바이트열은
   모든 오라클 파서가 같은 메시지로 읽는다"를 차분으로 확인한다.
4. **도구 (실용 축).** `crates/protocanon`: 의존성 0, `no_std`+`alloc`, wasm32. FileDescriptorSet 읽기(descriptor.proto를 자체 부트스트랩),
   `check(bytes, message_type) -> Canonical | NonCanonical(이유) | Ambiguous(파서 간 갈림이 알려진 구성)`, `canonicalize`. CLI:
   `protocanon check --descriptor set.pb --type pkg.Msg FILE`, CI에서 서명 전 바이트를 거르는 용도.

## 3. 검증 게이트 (`make verify.protocanon`)

- 고정 코퍼스(공개 가능한 불일치 사례 + 정규형 사례)에서 판정이 오라클 기록과 일치(오라클 재생성은 `oracle-drift` 방식).
- 정규화 멱등, 정규형 왕복 항등, 무작위 100만 메시지 왕복, 퍼즈 무패닉.

## 4. 완료 기준

- 크레이트 + 오라클 하네스 + FINDINGS(공개 가능 분만) + 정규형 명세·증명 문서.
- 중단 규칙: 8시간.
