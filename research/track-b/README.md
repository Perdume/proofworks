# Track B — 형식 문법 파서 + 결함 헌팅 (Phase 0 리서치)

목적: 널리 쓰이는 파일/설정 포맷의 **파서 간 해석 불일치(desync)를 체계적으로 측정**하고,
그로부터 "모호하면 거부하는" 정규(canonical) 검증기·무의존 안전 파서 후보를 발굴한다.
방어적 목적의 차분 테스트이며, 생성 입력은 전부 무해한 더미 데이터다.

- `REPORT.md` — 후보 3개 상세(정의·SOTA 빈틈·실측·판정 게이트·레드팀 평가) + 종합 비교표
- `tar-desync/` — TAR 헤더 체인 차분 퍼저 (`probe_tar.py`, 오라클 Go/Node/Rust, 로그 `LOG.txt`)
- `zip-canon/` — ZIP CD↔LFH↔EOCD 차분 퍼저 (`probe_zip.py`, 오라클 Go/Node/Rust, 로그 `LOG.txt`)
- `dotenv-portable/` — .env 이식성 차분 퍼저 (`probe_env.py`, 오라클 Go/Node/Rust, 로그 `LOG.txt`)

## 재현
각 프로브는 고정 시드/결정론적 케이스라 수치가 재현된다.
오라클 바이너리는 각 `oracles/{go,rust}` 에서 빌드, node-tar/yauzl/dotenv는 npm 설치 후 `NODE_PATH` 지정.
```
python3 tar-desync/probe_tar.py 3000     # desync 33.3% / 5 parsers
python3 zip-canon/probe_zip.py 2000      # desync 87.5% / 6 views
python3 dotenv-portable/probe_env.py 2000 # desync 55.0% / 6 parsers
```
