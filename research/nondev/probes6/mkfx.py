# 6회차 프로브용 합성 입력을 현재 폴더에 만든다: plain.xlsx(급여 모양 200명), bank.xlsx(거래내역 모양 2,500줄). 실제 자료는 쓰지 않는다.
import random, openpyxl
wb = openpyxl.Workbook(); ws = wb.active; ws.title = "급여"; ws.append(["이름", "생년월일", "지급액"])
for i in range(200): ws.append([f"직원{i}", f"9{i%10}0101", 3000000 + i])
wb.save("plain.xlsx")
wb = openpyxl.Workbook(); ws = wb.active; ws.title = "거래내역"; ws.append(["거래일시", "적요", "입금자", "입금액", "잔액"]); r = random.Random(3)
names = ["홍길동", "김철수(회비)", "이영희3월", "박민수 ", "ＫＩＭ", "최지우_회비", "정하늘", "강다니엘", "윤서연", "장보고"]
for i in range(2500): ws.append([f"2026-03-{1+i%28:02d} 09:{i%60:02d}", "타행이체", r.choice(names) + str(i), 10000 * (1 + i % 9), 1000000 + i * 37])
wb.save("bank.xlsx"); print("plain.xlsx, bank.xlsx")
