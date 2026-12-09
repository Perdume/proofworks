# P32: 사진을 "가렸는데 정말 가려졌나". 신분증 같은 그림의 주민번호 뒷자리를 흔한 방법으로 가린 뒤
# (1) 공격자처럼 되살려 보고(글꼴·자리를 아는 템플릿 대조) (2) 검사기가 알아채는지, 제대로 가린 사진에 헛경보가 없는지 잰다
# (3) 실제 도구(ImageMagick, Pillow 흔한 코드)가 EXIF 썸네일을 그대로 두는지 확인한다
import sys, os, io, struct, time, json, random, subprocess
import numpy as np
from PIL import Image, ImageDraw, ImageFont, ImageFilter
FONT = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 40)
W, H, TX, TY = 856, 540, 300, 230  # 85.6×54mm를 10px/mm로
def card(front, back, seed):
    r = np.random.default_rng(seed); yy, xx = np.mgrid[0:H, 0:W]
    bg = 228 + 14 * np.sin(xx / 97.0) * np.cos(yy / 71.0) + r.normal(0, 2.5, (H, W))  # 무늬 있는 종이 + 잡음
    im = Image.fromarray(np.clip(np.stack([bg, bg - 6, bg - 14], -1), 0, 255).astype(np.uint8)); d = ImageDraw.Draw(im)
    d.rectangle((40, 60, 250, 330), fill=(150, 150, 160)); d.text((TX, 90), "HONG GILDONG", font=FONT, fill=(30, 30, 30))
    d.text((TX, TY), front + "-" + back, font=FONT, fill=(25, 25, 25)); d.text((TX, 330), "SEOUL JONGNO-GU 12", font=ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 30), fill=(40, 40, 40))
    return im
def box(front):  # 뒷자리 일곱 칸을 덮는 상자(여유 4px)
    x0 = TX + FONT.getlength(front + "-"); l, t, rr, b = FONT.getbbox("0123456789")
    return (int(x0) - 4, TY + t - 4, int(x0 + FONT.getlength("0000000")) + 5, TY + b + 4)
def mosaic(a, n):
    out = a.copy()
    for y in range(0, a.shape[0], n):
        for x in range(0, a.shape[1], n): out[y:y + n, x:x + n] = a[y:y + n, x:x + n].mean((0, 1))
    return out
def blur(a, r): return np.asarray(Image.fromarray(a.astype(np.uint8)).filter(ImageFilter.GaussianBlur(r))).astype(float)
METHODS = {"불투명 검정": ("opaque", 0), "반투명 80%": ("alpha", .80), "반투명 90%": ("alpha", .90), "반투명 95%": ("alpha", .95), "반투명 98%": ("alpha", .98),
           "모자이크 8px": ("mosaic", 8), "모자이크 12px": ("mosaic", 12), "모자이크 16px": ("mosaic", 16), "흐림 3px": ("blur", 3), "흐림 6px": ("blur", 6),
           "불투명 + 옛 썸네일 160": ("thumb", 160), "불투명 + 옛 썸네일 320": ("thumb", 320)}
def apply(im, bx, kind, p):
    a = np.asarray(im).astype(float).copy(); x0, y0, x1, y1 = bx; reg = a[y0:y1, x0:x1]
    if kind in ("opaque", "thumb"): reg[:] = 0
    elif kind == "alpha": reg[:] = reg * (1 - p)
    elif kind == "mosaic": reg[:] = mosaic(reg, p)
    elif kind == "blur": reg[:] = blur(reg, p)
    return Image.fromarray(np.clip(a, 0, 255).astype(np.uint8))
def jpeg(im, q=85):
    b = io.BytesIO(); im.save(b, "JPEG", quality=q); return Image.open(io.BytesIO(b.getvalue())).convert("RGB")
def luma(a): return np.asarray(a, dtype=float) @ [.299, .587, .114] if np.asarray(a).ndim == 3 else np.asarray(a, dtype=float)
def ncc(a, b):
    h, w = min(a.shape[0], b.shape[0]), min(a.shape[1], b.shape[1]); a = a[:h, :w]; b = b[:h, :w]
    a = a - a.mean(); b = b - b.mean(); d = np.sqrt((a * a).sum() * (b * b).sum()); return (a * b).sum() / d if d else 0
TS = W / 160  # 검사 예시의 EXIF 썸네일 160×101
def render(front, back, bx, kind, p):  # 공격자: 앞자리(보임)와 후보 뒷자리를 같은 글꼴·자리로 그려 같은 처리를 한다
    pad = 24; x0, y0, x1, y1 = bx; im = Image.new("L", (x1 - x0 + 2 * pad, y1 - y0 + 2 * pad), 228)
    ImageDraw.Draw(im).text((TX - x0 + pad, TY - y0 + pad), front + "-" + back, font=FONT, fill=25); a = np.asarray(im, dtype=float)
    reg = a[pad:-pad, pad:-pad].copy()
    if kind == "mosaic": reg = mosaic(reg, p)
    elif kind == "blur": a = a.copy(); a[pad:-pad, pad:-pad] = blur(a[pad:-pad, pad:-pad], p); reg = a[pad:-pad, pad:-pad]
    elif kind == "thumb":
        ts = W / p; s = Image.fromarray(a.astype(np.uint8)).resize((round(a.shape[1] / ts), round(a.shape[0] / ts)), Image.BICUBIC)
        q = round(pad / ts); return np.asarray(s, dtype=float)[q:-q, q:-q]
    return reg
def attack(obs, front, bx, kind, p):  # 좌표 하강: 한 자리씩 0~9를 바꿔 가며 전체 상자 상관이 가장 큰 숫자를 고른다(3바퀴)
    g = ["0"] * 7
    for _ in range(3):
        for k in range(7):
            best = max("0123456789", key=lambda d: ncc(obs, render(front, "".join(g[:k] + [d] + g[k + 1:]), bx, kind, p)[:obs.shape[0], :obs.shape[1]]))
            g[k] = best
    return "".join(g)
def residual(a, bx):  # 검사기: 상자 안(가장자리 2px 제외)의 밝기 흩어짐. 불투명이면 JPEG 잡음 수준
    x0, y0, x1, y1 = bx; return float(luma(a)[y0 + 2:y1 - 2, x0 + 2:x1 - 2].std())
def exif_with_thumb(thumb_jpeg):  # IFD0(방향) + IFD1(JPEG 썸네일)만 있는 최소 EXIF APP1
    ifd0 = struct.pack(">H", 1) + struct.pack(">HHII", 0x0112, 3, 1, 1 << 16); off1 = 8 + len(ifd0) + 4
    ifd1 = struct.pack(">H", 3) + struct.pack(">HHII", 0x0103, 3, 1, 6 << 16)
    toff = off1 + 2 + 36 + 4; ifd1 += struct.pack(">HHII", 0x0201, 4, 1, toff) + struct.pack(">HHII", 0x0202, 4, 1, len(thumb_jpeg)) + b"\0\0\0\0"
    tiff = b"MM\0*" + struct.pack(">I", 8) + ifd0 + struct.pack(">I", off1) + ifd1 + thumb_jpeg
    return b"Exif\0\0" + tiff
def put_exif(jpg, exif): return jpg[:2] + b"\xff\xe1" + struct.pack(">H", len(exif) + 2) + exif + jpg[2:]
def get_thumb(jpg):  # APP1 EXIF의 IFD1 썸네일 바이트(없으면 None). 엔진에서는 jpegmeta가 같은 일을 한다
    i = 2
    while i + 4 <= len(jpg) and jpg[i] == 0xFF:
        m, n = jpg[i + 1], struct.unpack(">H", jpg[i + 2:i + 4])[0]
        if m == 0xE1 and jpg[i + 4:i + 10] == b"Exif\0\0":
            t = jpg[i + 10:i + 2 + n]; e = ">" if t[:2] == b"MM" else "<"; u16 = lambda o: struct.unpack(e + "H", t[o:o + 2])[0]; u32 = lambda o: struct.unpack(e + "I", t[o:o + 4])[0]
            o = u32(4); o = u32(o + 2 + 12 * u16(o))
            if not o: return None
            tag = {u16(o + 2 + 12 * j): u32(o + 2 + 12 * j + 8) for j in range(u16(o))}
            return t[tag[0x201]:tag[0x201] + tag[0x202]] if 0x201 in tag else None
        if m == 0xDA: break
        i += 2 + n
    return None
def thumb_leak(main, thumb, bx):  # 검사기: 썸네일과 본 사진을 같은 크기로 줄여, 상자 자리만 크게 다르면 "썸네일에 가리기 전 모습"
    t = luma(thumb); m = luma(Image.fromarray(np.asarray(main)).resize(thumb.size, Image.BICUBIC)); d = np.abs(t - m)
    x0, y0, x1, y1 = [round(v / TS) for v in bx]; inside = d[y0:y1, x0:x1].mean(); mask = np.ones_like(d, bool); mask[y0:y1, x0:x1] = False
    return float(inside), float(d[mask].mean())
def main(work, trials):
    os.makedirs(work, exist_ok=True); rng = random.Random(7); res = {k: [0, 0, 0] for k in METHODS}; resid = {k: [] for k in METHODS}; t0 = time.time()
    for i in range(trials):
        front = "%02d%02d%02d" % (rng.randint(60, 99), rng.randint(1, 12), rng.randint(1, 28)); back = str(rng.randint(1, 2)) + "".join(rng.choice("0123456789") for _ in range(6))
        im = card(front, back, i); bx = box(front)
        for name, (kind, p) in METHODS.items():
            out = jpeg(apply(im, bx, kind, p)); x0, y0, x1, y1 = bx
            ts = W / p if kind == "thumb" else 1
            obs = luma(out)[y0:y1, x0:x1] if kind != "thumb" else luma(jpeg(im.resize((p, round(H / ts)), Image.BICUBIC), 90))[round(y0 / ts):round(y1 / ts), round(x0 / ts):round(x1 / ts)]
            g = attack(obs, front, bx, kind, p); ok = sum(a == b for a, b in zip(g, back)); res[name][0] += ok; res[name][1] += 7; res[name][2] += g == back
            resid[name].append(residual(out, bx))
    print(f"되살리기 시험 {trials}장, {time.time() - t0:.1f}s (JPEG 품질 85로 저장한 뒤 공격)")
    for k, (ok, n, full) in res.items(): print(f"  {k:18s} 숫자 {ok}/{n} = {100 * ok / n:5.1f}%  일곱 자리 전부 {full}/{trials}   상자 안 흩어짐 {min(resid[k]):6.2f}~{max(resid[k]):6.2f}")
    # 검사기 문턱: 불투명은 JPEG 품질 50~95에서도 흩어짐이 작다
    im = card("900101", "1234567", 999); bx = box("900101"); op = [residual(jpeg(apply(im, bx, "opaque", 0), q), bx) for q in (50, 60, 75, 85, 95)]
    weak = residual(jpeg(apply(im, bx, "alpha", .98), 85), bx)
    print(f"불투명 검정 흩어짐(품질 50/60/75/85/95): {[round(x, 2) for x in op]}, 반투명 98%: {weak:.2f}")
    # 썸네일: 원본 사진에 160×101 썸네일을 넣고, 흔한 도구로 가린다
    src = io.BytesIO(); im.save(src, "JPEG", quality=92); tb = io.BytesIO(); im.resize((160, 101), Image.BICUBIC).save(tb, "JPEG", quality=90)
    raw = put_exif(src.getvalue(), exif_with_thumb(tb.getvalue())); p_in = os.path.join(work, "id_in.jpg"); open(p_in, "wb").write(raw)
    x0, y0, x1, y1 = bx; outs = {}
    p = os.path.join(work, "im.jpg"); subprocess.run(["convert", p_in, "-fill", "black", "-draw", f"rectangle {x0},{y0} {x1 - 1},{y1 - 1}", p], check=True); outs["ImageMagick -draw"] = p
    for name, kw in (("Pillow save(exif=info['exif'])", "info"), ("Pillow save(exif=getexif())", "getexif"), ("Pillow save()", None)):
        a = Image.open(p_in); ImageDraw.Draw(a).rectangle((x0, y0, x1 - 1, y1 - 1), fill=0); p = os.path.join(work, f"pil_{kw}.jpg")
        a.save(p, "JPEG", quality=92, **({"exif": a.info["exif"]} if kw == "info" else {"exif": a.getexif()} if kw == "getexif" else {})); outs[name] = p
    print("흔한 도구로 가린 뒤 EXIF 썸네일:")
    for name, p in outs.items():
        b = open(p, "rb").read(); t = get_thumb(b); main_im = Image.open(p).convert("RGB")
        if t is None: print(f"  {name:32s} 썸네일 없음"); continue
        ins, outside = thumb_leak(main_im, Image.open(io.BytesIO(t)).convert("RGB"), bx)
        print(f"  {name:32s} 썸네일 남음({len(t)} B, 원본과 {'같음' if t == tb.getvalue() else '다름'}) 상자 자리 차이 {ins:.1f} / 나머지 {outside:.1f} → {'가리기 전 모습' if ins > 4 * outside + 5 else '정상'}")
    # 헛경보 대조: 가린 사진으로 썸네일을 새로 만든 경우
    m = apply(im, bx, "opaque", 0); ins, outside = thumb_leak(m, m.resize((160, 101), Image.BICUBIC), bx); print(f"  (대조) 썸네일을 가린 뒤 새로 만듦: 차이 {ins:.1f} / {outside:.1f} → {'가리기 전 모습' if ins > 4 * outside + 5 else '정상'}")
    # PNG 끝 뒤 남은 바이트(aCropalypse): 가린 PNG를 원본 파일 위에 덮어쓰고 자르지 않은 경우
    a = io.BytesIO(); im.save(a, "PNG"); orig = a.getvalue(); b = io.BytesIO(); m.crop((0, 0, W, 300)).save(b, "PNG"); new = b.getvalue(); f = new + orig[len(new):]
    end = f.find(b"IEND") + 8; print(f"PNG 덮어쓰기: 새 그림 {len(new)} B, 파일 {len(f)} B, IEND 뒤 {len(f) - end} B 남음 → {'뒤에 옛 그림 조각' if len(f) > end else '정상'}")
if __name__ == "__main__": main(sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 40)
