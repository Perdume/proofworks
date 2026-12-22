# 릴리스 절차

배포 경로는 둘이다. 미리 빌드한 바이너리(GitHub Releases)와 crates.io 크레이트.
바이너리는 지금 바로 낼 수 있고, crates.io는 이름 결정([GAPS.md](GAPS.md) G4·G9) 전까지 잠겨 있다.

## 바이너리 릴리스 (GitHub Releases)

```sh
git checkout main && git pull
git tag v0.1.0          # 워크스페이스 전체 릴리스 번호. 크레이트별 version과는 별개다
git push origin v0.1.0
```

태그를 푸시하면 [.github/workflows/release.yml](.github/workflows/release.yml)이 돈다.

1. `make publish-check`: 아래 crates.io 준비 검사.
2. 5개 타깃에서 바이너리 전부(2026-12-22 기준 156개) `cargo build --release`(심벌 제거):
   `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`(둘 다 정적 링크),
   `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-pc-windows-msvc`.
3. 스모크: 바이너리마다 `--help`를 빈 표준입력으로 한 번 실행해, 로더 오류·크래시·멈춤이 없는지 본다
   (종료 코드 자체는 보지 않는다. `--help` 정리는 G5). `x86_64-apple-darwin`은 Apple silicon 러너에서
   교차 빌드하므로 실행하지 않는다.
4. 타깃마다 압축 파일 하나: 바이너리 전부 + `README.txt`(도구 목록) + `LICENSE-MIT` + `LICENSE-APACHE`.
   Windows는 `.zip`, 나머지는 `.tar.gz`. 합본 `SHA256SUMS`.
5. 릴리스 **초안**을 만든다. 본문은 `python3 scripts/release.py notes <태그>`가 만드는 도구 표다.
   Releases 페이지에서 초안을 확인하고 Publish를 눌러야 공개된다. 잘못 만든 초안은 지우고 태그를
   지운 뒤(`git push origin :refs/tags/v0.1.0`) 다시 하면 된다.

PR에서 매니페스트(`Cargo.toml`), 라이선스, 이 워크플로, `scripts/release.py`를 건드리면 같은 빌드와
검사가 릴리스 없이 돌고, 압축 파일은 7일간 워크플로 아티팩트로 남는다.

로컬에서 한 타깃만 재현:

```sh
CARGO_PROFILE_RELEASE_STRIP=true cargo build --release --workspace --bins --target x86_64-unknown-linux-musl
python3 scripts/release.py smoke  x86_64-unknown-linux-musl
python3 scripts/release.py bundle x86_64-unknown-linux-musl v0.0.0-local dist
```

## crates.io 준비 검사 (`make publish-check`)

`scripts/release.py check`가 두 단계를 돈다. 크레이트 160개(2026-12-22)에 GitHub 러너로 몇 분이 걸리고,
`target/publish-check`에 9 GB쯤 쓴다.

1. 매니페스트 린트(크레이트 전부): `description`·`license`·`repository`·`homepage`·`rust-version`,
   README, `LICENSE-MIT`/`LICENSE-APACHE`(루트 파일로 가는 심볼릭 링크), keywords 1~5개(crates.io
   규칙: ASCII, 문자로 시작, 20자 이하), categories 1~5개(crates.io 슬러그 목록에 있는 값),
   경로 의존성의 `version`.
2. 실제 `cargo publish --dry-run --workspace`: 크레이트마다 `.crate` 파일을 만들고 그 압축본만으로
   다시 빌드한다. 압축본이 10 MiB(crates.io 한도)를 넘으면 실패.

모든 크레이트에는 `publish = false`가 남아 있다. 이 줄은 이름이 정해지기 전에 실수로
`cargo publish`가 나가지 않게 하는 잠금이고, `cargo publish --dry-run`도 잠긴 크레이트는 거부한다.
그래서 검사는 추적 중인 파일을 `target/publish-check/ws`에 복사하고 거기서만 잠금을 뺀 채
dry run을 돌린다. dry run이 끝나면 저장소에서 잠긴 크레이트는 사본에서도 다시 잠근다.

게시도 저장소가 아니라 이 사본에서 한다. proofkit은 다른 크레이트의 명령줄 소스를 자기 안에 함께
컴파일하는데(`crates/proofkit/src/tools.rs`의 `#[path]`), 패키지에는 자기 폴더 안의 파일만 들어가므로
저장소에서 바로 만든 proofkit 패키지는 빌드되지 않는다. 검사는 사본에서 그 소스와 그것이 읽는 파일을
`crates/proofkit/src/tools/`로 복사하고 경로를 고친 다음 dry run을 돌리고, 끝에 사본의 위치를 출력한다.
검사가 통과하면, 저장소에서 잠금을 빼고 검사를 다시 돌리는 것 말고는 게시 전에 할 일이 없다.

새 크레이트를 추가할 때는 기존 `Cargo.toml`을 본떠 `homepage`, keywords, categories를 채우고
라이선스 링크를 만든다.

```sh
ln -s ../../LICENSE-MIT ../../LICENSE-APACHE crates/<새 크레이트>/
```

엔진의 `version`을 올릴 때는 `crates/proofkit/Cargo.toml`에서 그 엔진의 `version = "=..."` 고정도 같이 올린다.
proofkit은 묶는 엔진을 정확한 버전으로 고정한다. 문서 예시와 판정 대조가 엔진 출력과 바이트 단위로 묶여 있고,
dry run이 crates.io에 이미 있는 같은 이름의 크레이트(예: `shlex` 0.1.1)를 고르는 것을 막기 위해서다.

`python3 scripts/release.py names`는 각 이름이 crates.io에서 이미 쓰이는지 표로 보여 준다
(2026-12-10 기준 149개 중 30개 점유, 목록은 [GAPS.md](GAPS.md) G4).

## crates.io 게시 (결정 후)

게시는 사실상 되돌릴 수 없다. yank는 새 의존만 막고, 삭제는 조건이 까다로우며, 한 번 쓴 버전 번호는 다시 쓸 수 없다. 결정이 나면:

1. 게시할 크레이트의 이름을 정하고(점유된 이름은 바꿔야 한다), 해당 `Cargo.toml`에서
   `publish = false`를 지운다.
2. `make publish-check`를 다시 통과시킨다. 검사한 사본이 `target/publish-check/ws`에 남는다.
3. 그 사본에서 의존 순서대로 게시한다. 저장소에서 잠금을 빼지 않은 크레이트는 사본에서도 거부된다.
   - 엔진 먼저. `k8squantity` 다음 `k8squantity-ffi`, `hangulkit` 다음 `hangulkit-ffi`이고, 나머지 엔진은 서로 의존하지 않는다.
   - 다음은 엔진을 묶는 번들 44개(`Cargo.toml`에 `bundle = true`). 자기가 묶는 크레이트가 모두 게시된 뒤에 낸다.
     번들끼리 의존하는 것은 `textmeasure`(→ `globdiff`)와 `devfacts`(→ `composespec`·`globdiff`·`lockdiff`·`mcpserve`·`textmeasure`)다.
   - `proofkit`(직접 의존 68개)이 마지막이다.

   `cd target/publish-check/ws && cargo publish -p <crate>` (crates.io API 토큰 필요).
   사본에서 만든 패키지에는 커밋 정보(`.cargo_vcs_info.json`)가 들어가지 않으므로, 게시한 커밋에 태그를 남긴다.
