# b64strict 연구 자료: 실제 디코더 오라클, 기록기, 벤치마크

`crates/b64strict`의 디코더 모델 정답은 전부 여기 스크립트가 실제 런타임을 돌려 만든다. 모든 수치는 2026-12-09 같은 컨테이너(4 vCPU Xeon 2.3GHz, CPython 3.13.18, Go 1.24.7, Node 22.23.5, OpenJDK 21.0.13, Ruby 3.3.6, PHP 8.3.6, Perl 5.38.2 / MIME::Base64 3.16_01, rustc 1.97)에서 얻었다. 13차 발굴 프로브는 `../round13/base64/`에 그대로 있다.

## 오라클 (`oracles/`, 네트워크 불필요)

코퍼스 파일(한 줄에 문자열 하나, 16진수)을 읽어 디코더마다 `OUTDIR/<모델>.txt`에 한 줄씩 결과를 쓴다: 디코딩된 바이트의 16진수, 또는 예외·에러면 `E`.

| 파일 | 런타임 | 호출 |
|---|---|---|
| `python_oracle.py` | CPython | `base64.b64decode(s)`, `b64decode(s, validate=True)`, `urlsafe_b64decode(s)` |
| `go/main.go` | Go | `Std/RawStd/URL/RawURLEncoding` 각각 기본과 `.Strict()`의 `DecodeString` (8개) |
| `node_oracle.js` | Node.js | `Buffer.from(s,'base64')`, `Buffer.from(s,'base64url')`, `atob(s)` (Latin-1 문자열) |
| `JavaOracle.java` | OpenJDK | `Base64.getDecoder/getUrlDecoder/getMimeDecoder().decode(byte[])` |
| `ruby_oracle.rb` | Ruby | `Base64.decode64`, `strict_decode64`, `urlsafe_decode64` (BINARY 문자열) |
| `php_oracle.php` | PHP | `base64_decode($s)`, `base64_decode($s, true)` |
| `perl_oracle.pl` | Perl | `MIME::Base64::decode_base64`, `decode_base64url` |

`whatwg` 모델(브라우저 `atob`의 WHATWG forgiving-base64 알고리즘)은 Node `atob`의 결과와 비교한다. 코퍼스 전체에서 둘이 같다.

## 기록기 (`record.py`)

```
cargo run --release -p b64strict --example corpus -- /tmp/c.hex   # 614,181개 코퍼스
python3 record.py run /tmp/c.hex /tmp/oracle                      # 실제 런타임 7종, 약 10초
python3 record.py digest /tmp/oracle ../../crates/b64strict/tests/data/oracle-record.tsv
cargo run --release -p b64strict --example models -- /tmp/model   # 모델 결과
python3 record.py diff /tmp/oracle /tmp/model                     # 모델별 불일치와 첫 사례
```

기록 파일은 모델마다 4,096줄 블록당 FNV-1a 64 다이제스트 하나다(150블록 × 25모델). `make verify`는 모델로 다이제스트를 다시 계산하고, `make verify-full`은 실제 런타임으로 다시 계산해 같은 파일인지 본다.

## 모델을 맞춘 과정 (토큰 집중 루프의 실제 기록)

1. 각 라이브러리의 디코딩 루프를 소스에서 그대로 옮겼다: CPython `Modules/binascii.c`, Go `encoding/base64/base64.go`, Node `nbytes`(레거시)와 `src/string_bytes.cc`(simdutf 앞단), `lib/buffer.js`(버퍼 크기), JDK `java/util/Base64.java`, Ruby `pack.c`, PHP `ext/standard/base64.c`, Perl `Base64.xs`.
2. 첫 대조에서 25개 중 23개가 613,833개 전부 일치했다. 어긋난 둘은 CPython 기본 모드였다: 옮긴 소스가 3.13.1이었는데, 설치된 3.13.18은 CVE-2026-3446 수정(gh-145264)으로 첫 패딩에서 멈추지 않고 `=`을 건너뛰며 계속 디코딩한다. 3.13.18 소스로 다시 옮기자 0 불일치.
3. FINDINGS.md에 인용한 문자열과 LENIENCY.md의 모든 프로브를 코퍼스 끝에 붙여 다시 기록했다(614,181개, 0 불일치). 문서의 모든 수치가 실제 런타임 기록에 묶인다.

## 철자 수 (`spellings.txt`)

`examples/spellings.rs`의 출력. 길이 4 이하, `A–Z a–z 0–9 + / - _ =` 위의 모든 문자열(20,456,441개)을 디코더마다 돌려 `f`, `fo`, `foo`로 읽히는 것을 센다. `make verify-full`이 다시 세어 이 파일과 비교한다.

## 벤치마크 (`bench/`)

외부 의존성(`base64` 0.22.1)이 있어 워크스페이스 밖의 별도 프로젝트다. 같은 1 MiB 입력으로 처리량을 비교하고, 두 코덱이 같은 비정규 입력을 거부하는지 확인한다.

```
cargo run --release --manifest-path research/b64strict/bench/Cargo.toml
```

| | b64strict | base64 0.22.1 |
|---|---|---|
| encode | 3,893 MiB/s | 3,895 MiB/s |
| decode | 2,749 MiB/s | 2,531 MiB/s |
| encode (상수시간) | 1,312 MiB/s | |
| decode (상수시간) | 919 MiB/s | |
