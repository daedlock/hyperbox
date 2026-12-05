#!/usr/bin/env python3
"""The DMG window's background (background.png, background@2x.png): the brand's ink surface, the
wordmark at the top left in the brand's Space Grotesk Bold, a thin arrow between the app icon and
the Applications folder, and one line that says what to do. The icon positions are in build.sh
(create-dmg places the icons; the background only draws around them).

Run after a brand change: python3 packaging/macos/dmg/background.py
Space Grotesk is under the SIL Open Font License 1.1 (SpaceGrotesk-Bold.ttf, OFL.txt)."""
import pathlib

from PIL import Image, ImageDraw, ImageFont

HERE = pathlib.Path(__file__).resolve().parent
FONTS = HERE.parents[2] / 'crates' / 'ui' / 'fonts'
# The window (create-dmg --window-size) and the icon centres (--icon, --app-drop-link), in points.
WINDOW = (660, 420)
ICON = 128
APP_AT = (180, 200)
APPLICATIONS_AT = (480, 200)
# Brand colours: the ink surface (the tile's gradient), the wordmark, the quiet text, the accent.
INK = ('#19191d', '#0f0f12')
WORDMARK = '#e3e3e8'
QUIET = '#8a8a94'
ACCENT = '#5a49f0'


def draw(scale):
    w, h = WINDOW[0] * scale, WINDOW[1] * scale
    image = Image.new('RGB', (w, h), INK[1])
    top, bottom = Image.new('RGB', (w, h), INK[0]), Image.new('RGB', (w, h), INK[1])
    mask = Image.linear_gradient('L').resize((w, h))
    image = Image.composite(bottom, top, mask)
    # A soft accent glow behind the app icon, so the icon reads as the subject.
    glow = Image.new('RGBA', (w, h), (0, 0, 0, 0))
    g = ImageDraw.Draw(glow)
    cx, cy = APP_AT[0] * scale, APP_AT[1] * scale
    for i, r in enumerate(range(170 * scale, 0, -6 * scale)):
        alpha = int(14 * (1 - r / (170 * scale)))
        g.ellipse((cx - r, cy - r, cx + r, cy + r), fill=(90, 73, 240, alpha))
    image = Image.alpha_composite(image.convert('RGBA'), glow)
    d = ImageDraw.Draw(image)
    s = scale
    # The wordmark: lowercase, as the logo is written.
    wordmark = ImageFont.truetype(str(HERE / 'SpaceGrotesk-Bold.ttf'), 20 * s)
    d.text((28 * s, 22 * s), 'hyperbox', font=wordmark, fill=WORDMARK)
    # The arrow between the icon centres, clear of both icons.
    y = APP_AT[1] * s
    x0 = (APP_AT[0] + ICON // 2 + 36) * s
    x1 = (APPLICATIONS_AT[0] - ICON // 2 - 36) * s
    d.line((x0, y, x1, y), fill=QUIET, width=max(1, int(1.5 * s)))
    head = 7 * s
    d.line((x1 - head, y - head, x1, y, x1 - head, y + head), fill=QUIET, width=max(1, int(1.5 * s)), joint='curve')
    # What to do, under the icons.
    body = ImageFont.truetype(str(FONTS / 'Geist-Regular.ttf'), 14 * s)
    text = 'Drag Hyperbox to Applications'
    width = d.textlength(text, font=body)
    d.text(((w - width) / 2, (APP_AT[1] + ICON // 2 + 52) * s), text, font=body, fill=QUIET)
    return image.convert('RGB')


def main():
    draw(1).save(HERE / 'background.png')
    draw(2).save(HERE / 'background@2x.png')
    print('ok')


if __name__ == '__main__':
    main()
