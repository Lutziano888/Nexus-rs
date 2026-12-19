#!/usr/bin/env python3
"""compare.py <chrome.png> <nexus.png> <side-by-side.png>: prints the difference (0 = identical, 100 = opposite) of two
screenshots: blurred, downscaled grey values, plus how much of the page is blank in one picture and not in the other."""
import sys
from PIL import Image, ImageFilter
import numpy as np
a, b, out = sys.argv[1:4]
A = Image.open(a).convert("RGB"); B = Image.open(b).convert("RGB")
W, H = 1280, 800
A = A.crop((0, 0, W, min(H, A.height))); B = B.crop((0, 0, W, min(H, B.height)))
canvas = Image.new("RGB", (W, H), (255, 255, 255))
def prep(im):
    c = Image.new("RGB", (W, H), (255, 255, 255)); c.paste(im, (0, 0)); return c
A, B = prep(A), prep(B)
def small(im): return np.asarray(im.convert("L").filter(ImageFilter.GaussianBlur(3)).resize((160, 100)), dtype=float)
sa, sb = small(A), small(B)
diff = float(np.abs(sa - sb).mean() / 255 * 100)
# blank = (near) white cells; a page that is empty on one side only is the worst kind of wrong
def ink(s): return float((s < 245).mean())
side = Image.new("RGB", (W * 2 + 10, H), (255, 0, 255)); side.paste(A, (0, 0)); side.paste(B, (W + 10, 0)); side.resize((W + 5, H // 2)).save(out)
print(f"{diff:.1f} {ink(sa):.2f} {ink(sb):.2f}")
