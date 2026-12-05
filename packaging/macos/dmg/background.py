#!/usr/bin/env python3
"""The DMG window's background (background.png, background@2x.png): the app icon's lilac light across
the window, two frosted wells that hold the app and the Applications folder (the Finder draws both
icons and their labels inside them), a graphite arrow between them, and the wordmark on the wells'
column. No caption: the wells and the arrow say "drag", as the best Mac installers do. The Finder
writes the labels in black on a picture background, so the ground and the wells stay light.

Drawn at 4x and reduced with a box filter: no ringing, so every stroke keeps its brand colour.
The icon positions must match settings.py. Run after a brand change (numpy, Pillow with raqm):

    python3 packaging/macos/dmg/background.py

Space Grotesk is under the SIL Open Font License 1.1 (SpaceGrotesk-Bold.ttf, OFL.txt)."""
import importlib.util
import pathlib

import numpy as np
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

HERE = pathlib.Path(__file__).resolve().parent
ICONS = HERE.parents[2] / 'crates' / 'desktop' / 'data' / 'icons' / 'macos' / 'build.py'
spec = importlib.util.spec_from_file_location('mac_icons', ICONS)
mac_icons = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mac_icons)
oklch = mac_icons.oklch

# The window's content (settings.py: the window is 32 pt taller for its title bar) and the icon
# centres, in points.
WINDOW = (640, 400)
APP_AT, APPLICATIONS_AT = (176, 200), (464, 200)
# A well: width, height, corner radius, and how far its centre sits below the icon centre, so the
# icon and its label are centred in it.
WELL = (184, 196, 20, 18)
INK, GRAPHITE = oklch(0.1452, 0.0021, 285), oklch(0.42, 0.008, 285)
# A frosted well: white 24 % over the lilac, a white edge, a light along its top inside.
WELL_VEIL, WELL_EDGE = (255, 255, 255, 61), (255, 255, 255, 170)
# The icon's lilac, with its brightest light at the top centre (above the arrow), not behind the app's
# well: the app icon's own light corner must stand out from its well.
FIELD = (
    (0.50, -0.05, 0.40, (0.95, 0.035, 290), 0.95),
    (0.00, 0.30, 0.45, (0.82, 0.080, 285), 0.90),
    (1.00, 0.10, 0.32, (0.80, 0.100, 275), 0.80),
    (0.00, 1.00, 0.40, (0.74, 0.120, 285), 0.85),
    (1.00, 1.00, 0.38, (0.78, 0.100, 255), 0.80),
)


def draw(scale):
    K = 4 * scale
    w, h = WINDOW[0] * K, WINDOW[1] * K
    # The lilac light of the app icon, laid across the window.
    image = mac_icons.lilac(WINDOW[0] * scale, WINDOW[1] * scale, spots=FIELD).convert('RGBA').resize((w, h), Image.BICUBIC)
    d = ImageDraw.Draw(image)
    # The wells: a fill, a 1 px edge, and a 1 px light along the top inside.
    ww, wh, wr, dy = WELL
    for cx, cy in (APP_AT, APPLICATIONS_AT):
        box = ((cx - ww / 2) * K, (cy + dy - wh / 2) * K, (cx + ww / 2) * K, (cy + dy + wh / 2) * K)
        veil = Image.new('RGBA', (w, h), (0, 0, 0, 0))
        ImageDraw.Draw(veil).rounded_rectangle(box, wr * K, fill=WELL_VEIL, outline=WELL_EDGE, width=K)
        image = Image.alpha_composite(image, veil)
        light = Image.new('RGBA', (w, h), (0, 0, 0, 0))
        ImageDraw.Draw(light).rounded_rectangle((box[0] + K, box[1] + K, box[2] - K, box[3] - K), (wr - 1) * K,
                                                outline=(255, 255, 255, 180), width=K)
        top = Image.new('L', (w, h), 0)
        ImageDraw.Draw(top).rectangle((0, 0, w, box[1] + wr * K), fill=255)
        light.putalpha(ImageChops.multiply(light.getchannel('A'), top.filter(ImageFilter.GaussianBlur(wr * K / 2))))
        image = Image.alpha_composite(image, light)
        d = ImageDraw.Draw(image)
    # The arrow: a 2 pt graphite shaft (x 286-354) on whole pixels at the icons' centre line, a head
    # of two 10 pt arms at 45 degrees, round ends.
    y, x0, x1, width = APP_AT[1] * K, 286 * K, 354 * K, 2 * K
    arm = 10 * K / 2 ** 0.5
    d.rectangle((x0, y - K, x1, y + K - 1), fill=GRAPHITE + (255,))
    for a, b in (((x1 - arm, y - arm), (x1, y)), ((x1 - arm, y + arm), (x1, y))):
        d.line((a, b), fill=GRAPHITE + (255,), width=width)
        for p in (a, b):
            d.ellipse((p[0] - width / 2, p[1] - width / 2, p[0] + width / 2, p[1] + width / 2), fill=GRAPHITE + (255,))
    # The wordmark (Space Grotesk 700, 18 pt, -4.5 % tracking, kerned by raqm): the h stem's left edge
    # exactly on the wells' left edge (x 84), the baseline on a whole point (y 58).
    font = ImageFont.truetype(str(HERE / 'SpaceGrotesk-Bold.ttf'), 18 * K, layout_engine=ImageFont.Layout.RAQM)
    image = Image.alpha_composite(image, wordmark(font, K, scale))
    return image.reduce(4).convert('RGB')


def ink_left(glyph):
    """The first column where an L image's ink is at least half covered: the stem's edge."""
    return glyph.point(lambda v: 255 if v >= 128 else 0).getbbox()[0]


def output(layer):
    """The ink an L layer leaves in the output: reduced by 4, every touched pixel."""
    return layer.reduce(4).point(lambda v: 255 if v > 10 else 0)


def wordmark(font, K, scale, word='hyperbox', stem_x=84, baseline=58):
    """The word as one layer at 4x the output. The h stem's edge lands exactly on `stem_x`, and every
    glyph starts at the same sub-pixel phase, so the stems stay crisp at 1x; where two letters would close their gap at that size (p-e, b-o, o-x), the next
    one moves right by whole pixels until one clear column is left between them."""
    w, h = WINDOW[0] * K, WINDOW[1] * K
    box = (0, 0, 200 * K, (baseline + 16) * K)  # the word's area: work there, then place it
    bw, bh = box[2], box[3]
    track = -0.045 * 18 * K
    step = 4  # one output pixel (the image is reduced by 4)

    def glyph_at(ch, x):
        g = Image.new('L', (bw, bh), 0)
        ImageDraw.Draw(g).text((x, baseline * K), ch, font=font, fill=255, anchor='ls')
        return g

    x = stem_x * K - ink_left(glyph_at('h', 0))
    phase = x % step  # every glyph keeps the stem's sub-pixel phase, so all stems stay crisp
    layer = Image.new('L', (bw, bh), 0)
    for i, ch in enumerate(word):
        glyph = glyph_at(ch, x)
        if i:
            # In output pixels: the word so far, one pixel wider, must not touch the new glyph.
            near = output(layer).filter(ImageFilter.MaxFilter(3))
            while ImageChops.multiply(near, output(glyph)).getbbox():
                x += step
                glyph = glyph_at(ch, x)
            # One step back if the word still keeps its clear column (rounding can leave two).
            back = glyph_at(ch, x - step)
            if not ImageChops.multiply(near, output(back)).getbbox():
                x, glyph = x - step, back
        layer = ImageChops.lighter(layer, glyph)
        if i + 1 < len(word):
            pair = word[i:i + 2]
            advance = font.getlength(pair, features=['kern']) - font.getlength(word[i + 1], features=['kern']) + track
            x = round((x + advance - phase) / step) * step + phase
    full = Image.new('L', (w, h), 0)
    full.paste(layer, (0, 0))
    layer = full
    ink = Image.new('RGBA', (w, h), INK + (0,))
    ink.putalpha(layer)
    return ink


def main():
    srgb = mac_icons.SRGB  # tagged, so a wide-gamut display does not read them as device RGB
    draw(1).save(HERE / 'background.png', icc_profile=srgb)
    draw(2).save(HERE / 'background@2x.png', icc_profile=srgb)
    print('ok')


if __name__ == '__main__':
    main()
