# 6회차 프로브: 잠긴 파일과 옛 엑셀

모두 이 환경에 이미 설치된 것만 쓴다(LibreOffice + `import uno`, openpyxl, pypdf, cryptography, poppler). 실행은 빈 작업 폴더에서:

```sh
W=$(mktemp -d); P=$PWD; cd "$W"
python3 $P/mkfx.py                                        # plain.xlsx, bank.xlsx
python3 $P/lo_encrypt.py enc plain.xlsx locked.xlsx 900101 # LibreOffice가 암호를 건다
python3 $P/p16_officecrypt.py                              # P16: 명세 구현으로 풀기
python3 $P/p16b_agile_write.py                             # P16b: 명세 구현으로 Agile 걸기 → LibreOffice가 열기
sh $P/fetch_fx.sh fx && python3 $P/p17_aeszip.py fx        # P17: WinZip AES 풀기
python3 $P/p18_pdfcrypt.py 아무.pdf                         # P18: PDF 암호 오라클
python3 $P/lo_convert.py bank.xlsx bank_biff8.xls "MS Excel 97" && python3 $P/p19_xlslegacy.py bank.xlsx bank_biff8.xls  # P19
```

- `p16_officecrypt.py`: MS-CFB 최소 판독기 + MS-OFFCRYPTO Standard·Agile 풀기.
- `p16b_agile_write.py`: Agile(AES-256, SHA-512 10만 회, HMAC) 걸기 + 최소 CFB 쓰기.
- `p17_aeszip.py`: WinZip AE-1/AE-2 풀기(PBKDF2-HMAC-SHA1, AES-CTR, HMAC-SHA1).
- `p18_pdfcrypt.py`: pypdf로 RC4-128·AES-128·AES-256 걸기 → poppler로 열기.
- `p19_xlslegacy.py`: 옛 .xls 세 종류 판별 + BIFF8 최소 판독기(SST CONTINUE 처리).
