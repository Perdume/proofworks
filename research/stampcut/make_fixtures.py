#!/usr/bin/env python3
"""Synthetic seals and signatures for the stampcut gate, with their true ink masks.

Each picture is drawn at 4x and averaged down (anti-aliased edges), then gets
what scans and phone photos add: uneven ink, paper colour and grain, a lighting
slope, a soft shadow, printed black text under the seal, and noise. The true
mask (ink coverage before any of that) is written next to it as a grey PNG, so
an engine's mask can be scored by IoU.

    python3 research/stampcut/make_fixtures.py [OUT_DIR]   (needs numpy; Pillow for the JPEG)

Default OUT_DIR: apps/stampcut/tests/fixtures. The PNGs are committed; this
script documents how they were made (numpy's Generator streams may change
between numpy versions, so a re-run can differ by noise).
"""
import os, struct, sys, zlib

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..'))
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, 'apps', 'stampcut', 'tests', 'fixtures')
SS = 4  # supersampling


def png(path, arr, dpi=None):
    """arr: HxWx3 or HxW uint8."""
    h, w = arr.shape[:2]
    ct = 2 if arr.ndim == 3 else 0
    raw = b''.join(b'\0' + arr[y].tobytes() for y in range(h))

    def chunk(t, d):
        return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)

    out = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, ct, 0, 0, 0))
    if dpi:
        ppm = round(dpi / 0.0254)
        out += chunk(b'pHYs', struct.pack('>IIB', ppm, ppm, 1))
    out += chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b'')
    open(path, 'wb').write(out)


class Canvas:
    def __init__(self, w, h):
        self.w, self.h = w, h
        ys, xs = np.mgrid[0:h * SS, 0:w * SS].astype(np.float32)
        self.x = (xs + 0.5) / SS
        self.y = (ys + 0.5) / SS
        self.ink = np.zeros((h * SS, w * SS), bool)

    def ring(self, cx, cy, r0, r1):
        d = np.hypot(self.x - cx, self.y - cy)
        self.ink |= (d >= r0) & (d <= r1)

    def rect_ring(self, x0, y0, x1, y1, t):
        inside = (self.x >= x0) & (self.x <= x1) & (self.y >= y0) & (self.y <= y1)
        inner = (self.x >= x0 + t) & (self.x <= x1 - t) & (self.y >= y0 + t) & (self.y <= y1 - t)
        self.ink |= inside & ~inner

    def seg(self, ax, ay, bx, by, t):
        px, py = self.x - ax, self.y - ay
        dx, dy = bx - ax, by - ay
        L = dx * dx + dy * dy
        u = np.clip((px * dx + py * dy) / L, 0, 1) if L > 0 else 0
        d = np.hypot(px - u * dx, py - u * dy)
        self.ink |= d <= t / 2

    def poly(self, pts, t):
        for (a, b) in zip(pts, pts[1:]):
            self.seg(a[0], a[1], b[0], b[1], t)

    def coverage(self):
        c = self.ink.reshape(self.h, SS, self.w, SS).mean(axis=(1, 3))
        return c.astype(np.float32)


def glyph(cv, x, y, s, kind, t):
    """Blocky stand-ins for seal characters inside an s x s cell."""
    q = s / 4
    if kind == 0:  # 홍-like: bar, circle, bar
        cv.seg(x + q, y + q * 0.5, x + 3 * q, y + q * 0.5, t)
        cv.ring(x + 2 * q, y + 1.6 * q, q * 0.6 - t / 2, q * 0.6 + t / 2)
        cv.seg(x + 0.4 * q, y + 2.8 * q, x + 3.6 * q, y + 2.8 * q, t)
        cv.seg(x + 2 * q, y + 2.8 * q, x + 2 * q, y + 3.6 * q, t)
    elif kind == 1:  # 길-like
        cv.poly([(x + 0.5 * q, y + 0.5 * q), (x + 2.2 * q, y + 0.5 * q), (x + 2.2 * q, y + 1.8 * q)], t)
        cv.seg(x + 3.2 * q, y + 0.3 * q, x + 3.2 * q, y + 2.2 * q, t)
        cv.poly([(x + 0.6 * q, y + 2.6 * q), (x + 3.2 * q, y + 2.6 * q), (x + 3.2 * q, y + 3.1 * q),
                 (x + 0.6 * q, y + 3.1 * q), (x + 0.6 * q, y + 3.7 * q), (x + 3.3 * q, y + 3.7 * q)], t)
    elif kind == 2:  # 동-like
        cv.poly([(x + 3 * q, y + 0.4 * q), (x + 0.8 * q, y + 0.4 * q), (x + 0.8 * q, y + 1.5 * q), (x + 3.1 * q, y + 1.5 * q)], t)
        cv.seg(x + 0.4 * q, y + 2.1 * q, x + 3.6 * q, y + 2.1 * q, t)
        cv.ring(x + 2 * q, y + 3.0 * q, q * 0.55 - t / 2, q * 0.55 + t / 2)
    else:  # 인-like
        cv.ring(x + 1.3 * q, y + 1.4 * q, q * 0.7 - t / 2, q * 0.7 + t / 2)
        cv.seg(x + 3.0 * q, y + 0.3 * q, x + 3.0 * q, y + 2.6 * q, t)
        cv.poly([(x + 0.8 * q, y + 2.8 * q), (x + 0.8 * q, y + 3.7 * q), (x + 3.4 * q, y + 3.7 * q)], t)


def render(cov, ink_rgb, w, h, rng, paper=(244, 239, 228), slope=0.15, shadow=None, text=None,
           unevenness=0.25, noise=5.0):
    # uneven ink: low-frequency density field, a few voids
    lo = rng.random((h // 24 + 2, w // 24 + 2)).astype(np.float32)
    dens = np.kron(lo, np.ones((24, 24), np.float32))[:h, :w]
    dens = 1 - unevenness * dens
    a = cov * dens
    img = np.empty((h, w, 3), np.float32)
    pap = np.array(paper, np.float32)
    grain = rng.normal(0, 2.0, (h, w, 1)).astype(np.float32)
    base = pap + grain
    if text is not None:
        # black print under the seal (multiplied in, like real ink over toner)
        base = base * (1 - text[..., None] * 0.88)
    inkc = np.array(ink_rgb, np.float32)
    # subtractive mix: ink filters the paper
    img = base * (1 - a[..., None]) + (base * inkc / 255.0) * a[..., None]
    ys, xs = np.mgrid[0:h, 0:w].astype(np.float32)
    light = 1 - slope * (xs / w * 0.7 + ys / h * 0.3)
    if shadow is not None:
        sx, sw = shadow
        light *= 1 - 0.28 * np.clip((sx - xs) / sw, 0, 1)
    img *= light[..., None]
    img += rng.normal(0, noise, (h, w, 3)).astype(np.float32)
    return np.clip(img + 0.5, 0, 255).astype(np.uint8)


def text_lines(w, h, rng, top, gap, height, left, right):
    cv = Canvas(w, h)
    y = top
    while y + height < h - 10:
        x = left
        while x < right:
            word = int(rng.integers(18, 70))
            cv.ink |= (cv.x >= x) & (cv.x <= min(x + word, right)) & (cv.y >= y) & (cv.y <= y + height)
            x += word + int(rng.integers(8, 14))
        y += gap
    return cv.coverage()


def main():
    os.makedirs(OUT, exist_ok=True)
    rng = np.random.default_rng(20261209)
    made = []

    # 1. round red seal, flatbed scan at 300 DPI (ring outer diameter 260 px = 22.0 mm)
    w, h = 400, 340
    cv = Canvas(w, h)
    cx, cy = 200, 170
    cv.ring(cx, cy, 120, 130)
    for i, (gx, gy) in enumerate([(0, 0), (1, 0), (0, 1), (1, 1)]):
        glyph(cv, cx - 82 + gx * 84, cy - 82 + gy * 84, 80, i, 9)
    cov = cv.coverage()
    img = render(cov, (205, 35, 45), w, h, rng, slope=0.05, noise=3.0)
    made.append(('seal-round-scan', img, cov, 300))

    # 2. square red seal on a printed page, phone photo: lighting slope, shadow, noise
    w, h = 520, 420
    cv = Canvas(w, h)
    cv.rect_ring(150, 100, 370, 320, 12)
    for i, (gx, gy) in enumerate([(0, 0), (1, 0), (0, 1), (1, 1)]):
        glyph(cv, 168 + gx * 100, 118 + gy * 100, 92, (i + 1) % 4, 10)
    cov = cv.coverage()
    text = text_lines(w, h, rng, 30, 34, 11, 30, 490)
    img = render(cov, (190, 40, 55), w, h, rng, slope=0.30, shadow=(140, 120), text=text, noise=6.0)
    made.append(('seal-square-photo', img, cov, None))

    # 3. blue signature, scanned at 200 DPI
    w, h = 560, 220
    cv = Canvas(w, h)
    t = np.linspace(0, 1, 400)
    xs = 40 + 470 * t
    ys = 110 + 45 * np.sin(t * 19) * np.exp(-1.2 * t) + 22 * np.sin(t * 47 + 1)
    cv.poly(list(zip(xs, ys)), 4.0)
    cv.poly([(330, 180), (420, 60), (470, 175), (520, 150)], 3.5)
    cov = cv.coverage()
    img = render(cov, (35, 60, 170), w, h, rng, slope=0.08, unevenness=0.15, noise=4.0)
    made.append(('sign-blue-scan', img, cov, 200))

    # 4. black signature on cream paper, photo with a strong slope
    w, h = 480, 200
    cv = Canvas(w, h)
    t = np.linspace(0, 1, 300)
    cv.poly(list(zip(30 + 420 * t, 100 + 50 * np.sin(t * 13) * (1 - t) + 15 * np.cos(t * 31))), 5.0)
    cv.seg(60, 160, 430, 150, 3.0)
    cov = cv.coverage()
    img = render(cov, (28, 28, 32), w, h, rng, paper=(236, 228, 205), slope=0.35, shadow=(80, 90), noise=5.0)
    made.append(('sign-black-photo', img, cov, None))

    for name, img, cov, dpi in made:
        png(os.path.join(OUT, name + '.png'), img, dpi)
        png(os.path.join(OUT, name + '.truth.png'), (cov * 255 + 0.5).astype(np.uint8))
        print(f'{name}: {img.shape[1]}x{img.shape[0]}, ink {float((cov >= 0.5).mean()) * 100:.1f}%, dpi {dpi}')
    try:
        from PIL import Image
        Image.fromarray(made[1][1]).save(os.path.join(OUT, 'seal-square-photo.jpg'), quality=85)
        print('seal-square-photo.jpg (Pillow, quality 85)')
    except ImportError:
        print('Pillow missing: no JPEG fixture')


main()
