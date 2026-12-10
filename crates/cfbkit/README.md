# cfbkit

MS 복합 문서(Compound File Binary, CFB, "OLE2") 그릇을 읽고 쓰는 엔진. 옛 엑셀 `.xls`(BIFF8),
옛 워드 `.doc`, 파워포인트 `.ppt`, 암호 걸린 오피스 파일(암호가 걸린 `.xlsx`·`.docx`는
`EncryptionInfo`·`EncryptedPackage` 두 스트림을 담은 CFB다), 한글 `.hwp`(HWP 5.0)가 모두 이 그릇을 쓴다.

그릇만 다룬다: 스트림 경로 → 바이트 맵으로 읽고, 맵을 받아 다시 쓴다. 안의 내용은
lockkit(R6-02, 암호), xlslegacy(R6-03, 옛 엑셀), hwp5read(한글) 같은 형식 엔진이 맡는다.

외부 의존 0개, `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, wasm32 빌드. 어떤 입력에도 패닉하지
않고, 파일이 가진 것보다 많은 메모리를 잡지 않는다(선언된 크기를 사슬이 담을 수 있는지 먼저 확인).
명세 \[MS-CFB\] "Compound File Binary File Format"(Microsoft Open Specifications)만 보고 짰다.

## 쓰는 법

```rust
// 읽기: 파일 바이트를 빌려 열고, 읽을 때만 스트림을 복사한다.
let cfb = cfbkit::Cfb::open(&bytes)?;
for (path, len) in cfb.streams() {
    println!("{len:>8} {path}");               // "Workbook", "\u{5}SummaryInformation", ...
}
let workbook = cfb.read("Workbook")?;          // 경로는 저장소 이름을 '/'로: "\u{6}DataSpaces/DataSpaceMap"
let all: Vec<(String, Vec<u8>)> = cfbkit::read_all(&bytes)?;

// 쓰기: (경로, 바이트) 목록. 경로에 나온 저장소는 알아서 만든다.
let file: Vec<u8> = cfbkit::write(&[
    ("EncryptionInfo", info.as_slice()),
    ("EncryptedPackage", package.as_slice()),
])?;

// 빈 저장소, 클래스 ID(CLSID)·시각이 필요하면 Builder.
let mut b = cfbkit::Builder::new();
b.stream("Workbook", &biff).storage("Empty").meta("", cfbkit::Meta { clsid, ..Default::default() });
let file = b.finish()?;

// 읽고 다시 쓰기: 스트림, 빈 저장소, 루트·저장소의 CLSID·상태 비트·시각을 그대로.
let clean = cfbkit::rewrite(&bytes)?;
```

브리프의 계약(`cfb::write(&[(path, bytes)]) -> Vec<u8>`)과 하나 다르다: 이름이 31자를 넘거나 같은 경로가
두 번 오는 등 쓸 수 없는 입력이 있어서 `write`는 `Result<Vec<u8>, Error>`를 돌려준다.

`Cfb`가 주는 것: `entries()`(루트, 그다음 저장소마다 자식을 디렉터리 순서로, 저장소 내용은 저장소 바로 뒤),
`path(i)`, `find(path)`(정확히 같은 이름 먼저, 없으면 명세대로 대소문자 무시), `read_entry(i)`,
`version()`(3 또는 4), `sector_size()`(512 또는 4096). `Entry`마다 `name`, `kind`(Root/Storage/Stream),
`size`, `clsid`, `state_bits`, `created`·`modified`(FILETIME), `in_mini_stream`, `damage`.

## 읽기 규칙

- 버전 3(512바이트 섹터)과 버전 4(4096바이트 섹터). 머리글의 버전 값보다 섹터 크기 값을 믿는다
  (머리글은 버전 3인데 섹터가 4096인 파일이 실제로 있다: Apache POI `BlockSize4096.zvi`).
- 109개를 넘는 FAT 섹터는 DIFAT 사슬로, 4096바이트 미만 스트림은 미니 FAT·미니 스트림으로.
- 디렉터리 트리는 재귀 없이 돈다. 저장소 안 저장소는 경로 이름 128개까지.
  레드-블랙 규칙과 정렬은 읽을 때 따지지 않는다(LibreOffice는 모든 항목을 빨강으로 쓴다).
- 손상은 오류로(`Error`): 순환 사슬 `Loop`, 범위 밖 섹터 `OutOfRange`, 두 사슬이 같은 섹터를 씀 `Overlap`,
  선언한 크기를 사슬이 못 담음(거짓 크기) `Short`, 디렉터리 트리 순환·이상한 이름·같은 이름 `BadDirectory`.
  머리글·FAT·디렉터리가 상하면 `Cfb::open`이 실패하고, 스트림 하나가 상하면 그 스트림만
  `Entry::damage`로 표시되어 나머지는 읽힌다(겹친 두 스트림은 둘 다 표시).
- 너그럽게 받는 것: 파일 끝 마지막 섹터가 잘린 파일(스트림 바이트가 다 있으면), 버전 3 크기 필드의
  상위 32비트에 남은 쓰레기(명세 권고대로 무시), 쓰지 않는 항목이 트리에 걸린 경우(건너뜀).

## 쓰기 규칙

- 버전 3, 512바이트 섹터. 배치: FAT → DIFAT → 디렉터리 → 미니 FAT → 미니 스트림 → 큰 스트림(디렉터리 순서).
- 4096바이트 미만 스트림은 미니 스트림(64바이트 섹터), 빈 스트림은 사슬 없음(ENDOFCHAIN).
- 저장소마다 자식을 명세의 비교(UTF-16 길이 먼저, 같으면 대문자로 바꾼 코드 단위)로 정렬해 균형 잡힌
  트리로 만들고, 마지막 층만 빨강·나머지 검정으로 칠해 레드-블랙 규칙을 지킨다.
- 파일이 약 6.8 MiB(데이터 섹터 13,842개)를 넘으면 DIFAT 섹터를 둔다.
- 결정적: 같은 스트림·저장소·메타데이터면 넣은 순서와 상관없이 같은 바이트. 시각을 넣지 않는다.
- 거부: 빈 이름, 31 UTF-16 단위 초과, `\ : !`·NUL, 경로 이름 128개 초과, 같은 경로 두 번,
  대소문자만 다른 이름, 스트림이자 저장소인 경로, 스트림에 붙인 메타데이터, 2 GiB 넘는 스트림.

## 명령줄

```sh
cfbkit 문서.xls                     # 스트림 크기와 경로 (list가 기본 명령)
cfbkit list --json 문서.xls 암호.xlsx # 파일마다 JSON 한 줄: input, ok, findings, version, sector_size, streams, storages
cfbkit cat 문서.xls '\x05SummaryInformation' > si.bin
cfbkit extract 문서.xls 폴더/         # 스트림은 파일로, 저장소는 폴더로 (이름의 제어 문자는 %05처럼)
cfbkit pack 폴더/ 새문서.xls          # extract의 반대
cfbkit rewrite 문서.xls 깨끗한.xls    # 읽고 다시 쓰기
```

종료 코드(CLI.md): 0 성공, 1 복합 문서가 아니거나 손상(손상된 스트림이 있으면 `list`도 1,
`--json`이면 `cfbkit/damaged-stream` finding), 2 사용법·입출력 오류.

## 검증

`make verify`(약 15초, 네트워크·LibreOffice 없이):

- LibreOffice 24.2가 만든 `.xls`·`.doc`(스트림이 전부 4096바이트 미만)·암호 `.xlsx`와 독립 Python 작성기
  (`research/cfbkit/pycfb.py`, 버전 3·4, 중첩·빈 저장소)가 만든 파일 5개에서, LibreOffice 자신의 판독기
  (`OLESimpleStorage`)가 기록한 경로·크기·SHA-256(`tests/data/expected.tsv`)과 같게 읽는다.
  읽고 쓰고 다시 읽으면 맵·루트 CLSID가 같고, 다시 쓴 것을 또 쓰면 같은 바이트.
- 작성기: 작은 스트림만·큰 스트림만·4095/4096 경계·8단 중첩·형제 1,000개·DIFAT 경계·16 MB. 저장소마다
  트리를 독립 파서로 확인(정렬, 레드-블랙). 입력 순서 무관, 세 출력의 SHA-256 고정.
- 손상: 스트림·미니 스트림·미니 FAT·DIFAT·디렉터리의 순환·범위 밖·겹침·거짓 크기, 트리 순환, 이름 오류.
- 퍼징: 변형 파일 20,000개와 무작위 머리글 5,000개에 패닉 없음, 스트림 30,000개·30,000 길이 형제 사슬 선형 시간.

`make verify-full`(이 환경에 있는 LibreOffice·openpyxl·cryptography, 네트워크): `research/cfbkit/gate.py`의 105개 검사와
퍼징 50만 건. cfbkit이 쓴 파일을 LibreOffice가 연다: 다시 쓴 `.xls`(CSV 값 비교)·`.doc`(본문)·`.ppt`(슬라이드 글자)·
LibreOffice 암호 `.xlsx`, 처음부터 묶은(pack) 작은 스트림만(`.doc`)·큰 스트림만(`Workbook`만 남긴 `.xls`)·섞임·
저장소 중첩(Word가 만든 암호 `.docx`, 암호로 열기)·7 MB 이상 DIFAT(10.7 MB `.xls` CSV 비교, P16b 방식 Agile 암호
8 MB `.xlsx` 암호로 열기, 틀린 암호는 거부). 공개 시험 파일 6개(Apache POI·olefile·msoffcrypto-tool, SHA-256 고정)를
LibreOffice와 같게 읽고, LibreOffice가 못 읽는 `BlockSize4096.zvi`는 같은 내용의 `BlockSize512.zvi`와 같게 읽는다.
