# Phase 0 5차 발굴 프로브 (candidates/CANDIDATES-5.md의 실측 근거)

2026-12-09, 같은 컨테이너(rustc 1.97, Go 1.27, Node 22, Python 3.13). 외부 의존성 0 규칙에 따라 오라클 소스는 `*.go.txt`로만 둔다. 원문 수치는 각 폴더 `LOG.txt`.

| 폴더 | 후보 | 판정 | 핵심 수치 |
|---|---|---|---|
| `docker/` | buildkit 호환 무의존 Dockerfile 파서 + 스캐너 안전성 린터 | 생존 ① | **Checkov 3.4.14 Dockerfile 실제 우회 재현**: heredoc 본문에 숨긴 가짜 `USER 1000`이 기본 `<<EOF`에선 막히지만 커스텀 구분자 `<<END`·`<<-EOF`에선 CKV_DOCKER_3(루트 유저)을 통과시킴. 65개 중 heredoc 14개를 py/node 파서가 본문 줄을 별도 명령어로 오파싱. |
| `gitconfig/` | git 바이너리와 의미가 일치하는 무의존 git-config 파서·라이터 | 생존 ② | git 오라클 대비 go-git 값 불일치 9건(줄 연속·공백에 개행 삽입), JS `ini`는 53개 중 31개 값 불일치 + git이 거부하는 깨진 설정 7개를 수용. |

## 재현

```sh
# Dockerfile 오라클
(cd /tmp/r2/go && go get github.com/moby/buildkit/frontend/dockerfile/parser@latest && cp <repo>/research/round5/docker/df.go.txt df/main.go)
pip install --target /tmp/r2/py/lib dockerfile-parse   # checkov도 이 라이브러리를 씀
(cd /tmp/r2/node && npm i docker-file-parser)
# git-config 오라클 = git 자체
(cd /tmp/r2/go && go get github.com/go-git/go-git/v5 && cp <repo>/research/round5/gitconfig/gc.go.txt gc/main.go)
```

### Checkov Dockerfile heredoc 우회 (docker/bypass/)

세 Dockerfile 모두 루트로 돌아가므로 CKV_DOCKER_3(유저 생성)이 **실패해야 정상**이다. `checkov -f <file> --framework dockerfile`:

- `safe-default-EOF.Dockerfile` (`RUN <<EOF`): Checkov의 하드코딩 전처리기 `convert_multiline_commands`가 heredoc을 합쳐서 CKV_DOCKER_3 **실패**(정상).
- `bypass-custom-delim.Dockerfile` (`RUN <<END`): 전처리기가 못 잡아 heredoc 본문의 `USER 1000`을 진짜 명령어로 오인 → CKV_DOCKER_3 **통과**(우회).
- `bypass-dash-heredoc.Dockerfile` (`RUN <<-EOF`): 동일하게 우회. 실패 건수 2→1.

buildkit은 `USER`를 RUN heredoc 안의 셸 텍스트로 보므로 컨테이너는 여전히 루트다. 하드코딩 문자열 치환이 왜 진짜 파서를 대체할 수 없는지 보여준다.
