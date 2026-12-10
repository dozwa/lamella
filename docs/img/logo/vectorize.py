#!/usr/bin/env python3
"""Pixelgrafik -> SVG: Farben reduzieren, je Farbe mit potrace nachzeichnen, Ebenen stapeln.

Aufruf: vectorize.py <bild> <ausgabe.svg> [--k N] [--colors #rrggbb,...] [--keep-bg]
Ohne --colors wird die Palette per k-means bestimmt. Bei Bildern ohne Transparenz
gilt die häufigste Randfarbe als Hintergrund; sie wird nur mit --keep-bg gezeichnet.
"""
import argparse, os, re, subprocess, tempfile
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

TARGET = 2400  # lange Kante beim Nachzeichnen


def kmeans(px, k, iters=25, seed=1):
    rng = np.random.default_rng(seed)
    # k-means++-Start
    c = [px[rng.integers(len(px))]]
    for _ in range(k - 1):
        d = np.min(((px[:, None, :] - np.array(c)[None]) ** 2).sum(-1), 1)
        c.append(px[rng.choice(len(px), p=d / d.sum())])
    c = np.array(c, float)
    for _ in range(iters):
        lab = np.argmin(((px[:, None, :] - c[None]) ** 2).sum(-1), 1)
        for i in range(k):
            if (lab == i).any():
                c[i] = px[lab == i].mean(0)
    return c


def hexc(c):
    return "#%02X%02X%02X" % tuple(int(round(v)) for v in c)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("src"); ap.add_argument("out")
    ap.add_argument("--k", type=int, default=8)
    ap.add_argument("--colors")
    ap.add_argument("--keep-bg", action="store_true")
    ap.add_argument("--drop-inner", action="store_true", help="auch eingeschlossene Hintergrundflächen entfernen, außer kühl-weißen (Augen)")
    a = ap.parse_args()

    im = Image.open(a.src).convert("RGBA")
    w0, h0 = im.size
    f = max(1.0, TARGET / max(w0, h0))
    if f > 1:
        im = im.resize((round(w0 * f), round(h0 * f)), Image.LANCZOS)
    w, h = im.size
    alpha = np.array(im.getchannel("A")) > 127
    rgb = im.convert("RGB").filter(ImageFilter.MedianFilter(5))
    arr = np.array(rgb, float)

    opaque = arr[alpha]
    if a.colors:
        pal = np.array([[int(x[i:i + 2], 16) for i in (1, 3, 5)] for x in a.colors.split(",")], float)
    else:
        sample = opaque[np.random.default_rng(0).choice(len(opaque), min(40000, len(opaque)), replace=False)]
        pal = kmeans(sample, a.k)
        # Fast gleiche Farben (Kantenglättung, Papierstruktur) zusammenlegen
        keep = []
        for c in pal:
            if all(np.sqrt(((c - k) ** 2).sum()) > 14 for k in keep):
                keep.append(c)
        pal = np.array(keep)

    lab = np.empty((h, w), np.uint8)
    palf = pal.astype(np.float32)
    for y in range(0, h, 200):
        blk = arr[y:y + 200].astype(np.float32)
        lab[y:y + 200] = np.argmin(((blk[:, :, None, :] - palf[None, None]) ** 2).sum(-1), 2)
    # Kleine Flecken glätten: Mehrheitsfilter auf den Farbnummern
    lab = np.array(Image.fromarray(lab).filter(ImageFilter.ModeFilter(7)))
    lab[~alpha] = 255

    has_alpha = not alpha.all()
    bg = None
    if not has_alpha:
        border = np.concatenate([lab[0], lab[-1], lab[:, 0], lab[:, -1]])
        bg = int(np.bincount(border).argmax())
        # Nur der mit dem Rand verbundene Hintergrund fällt weg, Innenflächen bleiben
        li = Image.fromarray(lab).copy()  # ohne copy füllt floodfill nichts (Puffer nur lesbar)
        for x, y in [(x, 0) for x in range(0, w, 40)] + [(x, h - 1) for x in range(0, w, 40)] + \
                    [(0, y) for y in range(0, h, 40)] + [(w - 1, y) for y in range(0, h, 40)]:
            if li.getpixel((x, y)) == bg:
                ImageDraw.floodfill(li, (x, y), 255, thresh=0)
        if a.drop_inner:
            cur = np.array(li)
            for y, x in zip(*np.nonzero(cur == bg)):
                if cur[y, x] != bg:
                    continue
                ImageDraw.floodfill(li, (int(x), int(y)), 254, thresh=0)
                cur = np.array(li); region = cur == 254
                m = arr[region].mean(0)
                fill = 253 if m[2] - m[0] > -1.5 else 255  # Papier ist warm, Augenweiß kühl
                cur[region] = fill; li = Image.fromarray(cur).copy()
            cur[cur == 253] = bg; li = Image.fromarray(cur).copy()
        lab = np.array(li)

    counts = np.bincount(lab[lab != 255].ravel(), minlength=len(pal))
    order = [i for i in np.argsort(-counts) if counts[i] > 0]
    turd = max(4, int(w * h * 1.5e-5))

    paths = []
    with tempfile.TemporaryDirectory() as tmp:
        for n, ci in enumerate(order):
            mask = np.isin(lab, order[n:])  # gestapelt: keine Lücken zwischen Farben
            pbm = os.path.join(tmp, "m.pbm"); svg = os.path.join(tmp, "m.svg")
            Image.fromarray(~mask).convert("1").save(pbm)
            subprocess.run(["potrace", pbm, "-s", "-t", str(turd), "-a", "1.1", "-O", "0.5",
                            "-u", "4", "--flat", "-o", svg], check=True)
            s = open(svg).read()
            g = re.search(r'<g transform="([^"]+)"', s).group(1)
            ds = re.findall(r'\sd="([^"]+)"', s)
            if ds:
                paths.append((hexc(pal[ci]), g, " ".join(ds)))

    sc = 1 / f
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w0} {h0}" width="{w0}" height="{h0}">']
    if bg is not None and a.keep_bg:
        out.append(f'<rect width="{w0}" height="{h0}" fill="{hexc(pal[bg])}"/>')
    out.append(f'<g transform="scale({sc:.6f})">')
    for col, g, d in paths:
        out.append(f'<path fill="{col}" transform="{g}" d="{d}"/>')
    out.append("</g></svg>")
    open(a.out, "w").write("\n".join(out))
    print(f"{os.path.basename(a.out)}: {len(paths)} Farben {[p[0] for p in paths]}"
          + (f", Hintergrund {hexc(pal[bg])}" if bg is not None else "")
          + f", {os.path.getsize(a.out)//1024} KB")


main()
