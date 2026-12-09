# The README picture "안전한 신분증 사본 3단계": a real copy the page saved (the e2e test's JPEG download of the
# synthetic card, SAFECOPY_SHOTS=dir node apps/safecopy/tests/e2e.js writes dir/copy.jpg) with the three steps
# marked on it.
#
#   python3 -I research/safecopy/figure.py <copy.jpg> <out.jpg>
import sys
from PIL import Image, ImageDraw, ImageFont

FONT = "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc"


def main():
    src, out = sys.argv[1], sys.argv[2]
    copy = Image.open(src).convert("RGB")
    cw = 820
    ch = round(copy.height * cw / copy.width)
    copy = copy.resize((cw, ch), Image.LANCZOS)
    W, H = cw + 470, ch + 60
    fig = Image.new("RGB", (W, H), (246, 247, 249))
    fig.paste(copy, (30, 30))
    d = ImageDraw.Draw(fig)
    big = ImageFont.truetype(FONT, 30)
    mid = ImageFont.truetype(FONT, 22)
    small = ImageFont.truetype(FONT, 19)
    blue, ink, muted = (36, 86, 214), (27, 31, 36), (91, 101, 115)
    x = cw + 60
    d.text((x, 40), "안전한 신분증 사본 3단계", font=big, fill=ink)
    steps = [
        ("1", "불투명하게 가리기", ["뒷자리·주소를 검정이나 흰색으로", "모자이크·흐림·반투명은 되살아나요"]),
        ("2", "용도 워터마크", ["받는 곳·용도·날짜를 비스듬히 반복", "다른 곳에 쓰이면 증거가 돼요"]),
        ("3", "암호 PDF, 암호는 따로", ["메타데이터 없이 다시 저장하고", "암호는 전화·문자로 알려 주세요"]),
    ]
    y = 110
    for n, title, lines in steps:
        d.ellipse((x, y, x + 40, y + 40), fill=blue)
        d.text((x + 20, y + 20), n, font=mid, fill="white", anchor="mm")
        d.text((x + 54, y + 4), title, font=mid, fill=ink)
        for k, line in enumerate(lines):
            d.text((x + 54, y + 40 + 26 * k), line, font=small, fill=muted)
        y += 140
    d.text((x, H - 58), "받기 직전에 결과 파일을 다시 검사해요", font=small, fill=blue)
    # numbered marks on the copy: the first cover, the watermark, and the lock
    s = cw / 1280
    for n, (px, py) in (("1", (336 + 400, 240)), ("2", (760, 600)), ("3", (1180, 700))):
        cx, cy = 30 + px * s, 30 + py * s
        d.ellipse((cx - 20, cy - 20, cx + 20, cy + 20), fill=blue, outline="white", width=3)
        d.text((cx, cy), n, font=mid, fill="white", anchor="mm")
    fig.save(out, "JPEG", quality=85, optimize=True)
    print(f"figure: {out} {W}x{H}")


if __name__ == "__main__":
    main()
