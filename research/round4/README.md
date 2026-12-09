# Phase 0 4차 발굴 프로브 (candidates/CANDIDATES-4.md의 실측 근거)

모든 프로브는 2026-12-09 같은 컨테이너(4 vCPU Xeon 2.3GHz, rustc 1.97, Go 1.27, Node 22, Python 3.13)에서 돌렸고, 원문 출력은 각 폴더의 `LOG.txt`에 있다. 외부 의존성 0 규칙에 따라 오라클은 저장소에 넣지 않고 `oracles/`에 소스 스냅샷만 둔다(`.go.txt`, `.rs`).

| 폴더 | 후보 | 판정 | 핵심 수치 |
|---|---|---|---|
| `hcl/` | Terraform(hashicorp/hcl v2) 호환 무의존 HCL 렉서/파서 + 스캐너 안전성 린터 | 생존 ① | **Checkov 3.4.14 실제 우회 확인**: 유효한 HCL 한 줄(`1e3` 또는 빈 heredoc)을 넣으면 보안 위반 12건이 조용히 사라지고 CI 종료코드가 1→0으로 뒤집힌다. bc-python-hcl2가 유효 HCL을 거부. hcl-rs 0.20.2도 빈 heredoc 종결 버그 1건. |
| `k8squantity/` | apimachinery와 비트 단위로 일치하는 무의존 Rust+WASM Quantity 엔진 | 생존 ② | 현실 입력 1336개에서 JS 클라이언트가 유효 수량 320개 거부 + 밀리값 7개 부동소수 오차. 랜덤 2081개에서 Python·JS·Rust 세 클라이언트 전부 apimachinery와 양방향 불일치(27/612/155 유효-거부). |
| `yaml/` | 세 주요 엔진 간 YAML 해석 차이를 잡아내는 모호성 린터 | 예비 | 33개 프로브 중 23개가 3-way 불일치. 중복 키(pyyaml·v2 last-wins vs v3 에러), Norway 불리언(on/off/yes/no), 8진수, 날짜 타임스탬프, 머지 키. 유명 문제라 "미해결" 축이 약해 예비로 둔다. |

## 재현

오라클은 `/tmp/r2`에 설치하고 각 폴더 스크립트의 절대 경로(`/tmp/r2/...`, `/tmp/probe_r4/...`)를 그대로 쓴다.

```sh
mkdir -p /tmp/r2/{go,rs,py/lib}
# HCL 오라클
(cd /tmp/r2/go && go get github.com/hashicorp/hcl/v2 && cp <repo>/research/round4/oracles/go/hc.go.txt hc/main.go)
pip install --target /tmp/r2/py/lib python-hcl2==8.2.0
python3 -m venv /tmp/venv_bc && /tmp/venv_bc/bin/pip install checkov==3.4.14  # bc-python-hcl2 0.4.5 포함
# Quantity 오라클
(cd /tmp/r2/go && go get k8s.io/apimachinery@v0.37.3 && cp <repo>/research/round4/oracles/go/kq.go.txt kq/main.go)
# YAML 오라클
(cd /tmp/r2/go && go get gopkg.in/yaml.v2 gopkg.in/yaml.v3 && cp <repo>/research/round4/oracles/go/yd.go.txt yd/main.go)
```

### Checkov 엔드투엔드 우회 (hcl/)

`base/main.tf`에 공개 S3 버킷 + 0.0.0.0/0 SSH를 두고, `exp/main.tf`는 거기에 `locals { retry_ms = 1e3 }` 한 줄만 추가한다. `checkov -d base`는 12건 실패에 종료코드 1, `checkov -d exp`는 0건에 종료코드 0이다. 두 입력 모두 Terraform은 정상 파싱한다.
