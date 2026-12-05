#!/usr/bin/env python3
"""Every macOS icon file, from the brand box (../brand/hyperbox.svg, used verbatim) and the brand's
colours. Run on a Mac with Xcode 26 or later (Icon Composer's `actool`), rsvg-convert, numpy and
Pillow, after a brand change:

    python3 crates/desktop/data/icons/macos/build.py

It writes, next to itself:
- Hyperbox.icon/ and Hyperbox-dev.icon/: the app icon as Icon Composer documents (macOS 26 and later
  draw them with Liquid Glass and make the dark, clear and tinted looks). Two layers: the brand box
  over the lilac ground (which carries the box's floor shadow). The dev icon adds the brand's DEV pill.
- Assets.car, Assets-dev.car (the icon for macOS 26 and later, CFBundleIconName "Hyperbox") and
  hyperbox.icns, hyperbox-dev.icns (the same icon for older macOS and for vpk), compiled by actool.
- hyperbox-volume.icns: the mounted DMG on the desktop, Apple's drive form with the icon's ground and
  the box on its face.
- menubar-{waits,clear}.png and @2x: the menu bar item's template images (the brand's depth glyph,
  16 pt tall on an 18 pt canvas; paper in the box while mail waits).

The ground is the lilac light: soft brand-colour spots in OKLCH, light enough (L 0.74 to 0.95) that
the indigo box stands out; the owner chose it over the ink tile for macOS (2026-12-05). It is
dithered: no banding. The design was scored by the design council (5 members) and approved by the
owner."""
import json
import pathlib
import shutil
import subprocess
import tempfile

import numpy as np
from PIL import Image, ImageChops, ImageCms, ImageDraw, ImageFilter

HERE = pathlib.Path(__file__).resolve().parent
BRAND = HERE.parent / 'brand'
# The PNG layers say they are sRGB, so actool does not have to guess.
SRGB = ImageCms.ImageCmsProfile(ImageCms.createProfile('sRGB')).tobytes()


# Colour: the brand authors every colour in OKLCH.
def to_srgb(L, C, h):
    """OKLCH arrays to 8-bit sRGB values (floats, 0..255)."""
    a, b = C * np.cos(np.radians(h)), C * np.sin(np.radians(h))
    l_ = L + 0.3963377774 * a + 0.2158037573 * b
    m_ = L - 0.1055613458 * a - 0.0638541728 * b
    s_ = L - 0.0894841775 * a - 1.2914855480 * b
    l, m, s = l_ ** 3, m_ ** 3, s_ ** 3
    rgb = np.stack([4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
                    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
                    -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s], -1).clip(0, 1)
    return np.where(rgb <= 0.0031308, 12.92 * rgb, 1.055 * rgb ** (1 / 2.4) - 0.055) * 255


def oklch(L, C, h):
    return tuple(int(round(v)) for v in to_srgb(np.array(L), np.array(C), np.array(h)))


def smooth(t):
    t = np.clip(t, 0, 1)
    return t * t * (3 - 2 * t)


# The lilac light (owner, 2026-12-05: the Mac icon's ground is light brand colour, not ink): a mesh
# of soft spots in OKLCH, (x, y, radius) in units of the shorter side, light enough that the indigo
# box keeps its contrast.
LILAC_BASE = (0.86, 0.07, 285)
LILAC_SPOTS = (
    (0.05, 0.00, 0.35, (0.95, 0.035, 290), 0.95),  # light from the top left
    (1.00, 0.10, 0.32, (0.80, 0.100, 275), 0.80),
    (0.00, 1.00, 0.40, (0.74, 0.120, 285), 0.85),
    (1.00, 1.00, 0.38, (0.78, 0.100, 255), 0.80),  # a cool corner
)


def lilac(w, h, shadow=None, spots=LILAC_SPOTS, seed=5):
    """The lilac ground at w x h, dithered (no banding). `shadow` (cx, cy, rx, ry px) bakes the box's
    contact shadow into it: Apple asks for crisp edges in foreground layers."""
    y, x = np.mgrid[0:h, 0:w].astype(float)
    unit = min(w, h)
    L, C, H = (np.full((h, w), v) for v in LILAC_BASE)
    for cx, cy, r, (l, c, hue), a in spots:
        wgt = a * np.exp(-((x - cx * w) ** 2 + (y - cy * h) ** 2) / (2 * (r * unit) ** 2))
        L, C, H = L * (1 - wgt) + l * wgt, C * (1 - wgt) + c * wgt, H * (1 - wgt) + hue * wgt
    rgb = to_srgb(L, C, H)
    if shadow:
        e = np.sqrt(((x - shadow[0]) / shadow[2]) ** 2 + ((y - shadow[1]) / shadow[3]) ** 2)
        rgb = rgb * (1 - 0.42 * np.clip(1 - e, 0, 1)[..., None])  # the brand's floor shadow: black 42 % to 0
    rgb = rgb + np.random.default_rng(seed).uniform(-0.8, 0.8, (h, w, 3))
    return Image.fromarray(np.clip(rgb, 0, 255).astype(np.uint8))


# The box: hyperbox.svg's silhouette spans x 14..114 and y 14..125.74 of its 128 grid.
FLOOR_SHADOW = '<ellipse cx="64" cy="122.7" rx="40" ry="6" fill="url(#aindigosh)"/>'


def box_svg(scale, cy, size=1024, extra='', floor_shadow=True):
    """The brand box, verbatim; without its floor shadow when the ground carries it."""
    inner = (BRAND / 'hyperbox.svg').read_text().split('>', 1)[1].rsplit('</svg>', 1)[0]
    if not floor_shadow:
        assert FLOOR_SHADOW in inner
        inner = inner.replace(FLOOR_SHADOW, '')
    tx, ty = size / 2 - 64 * scale, cy - 69.87 * scale
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" width="{size}" height="{size}">'
            f'<g transform="translate({tx:.2f} {ty:.2f}) scale({scale})">{inner}{extra}</g></svg>')


# The dev profile's pill (as ../build.py draws it on the Linux dev icon): amber, the letters as strokes.
DEV_PILL = '''<g>
  <rect x="9" y="75" width="110" height="48" rx="14" fill="#ffb020" stroke="#1b1206" stroke-opacity=".35" stroke-width="2"/>
  <path d="M27 86 V112 H35 Q47 112 47 99 Q47 86 35 86 Z M74 86 H54 V112 H74 M54 99 H70 M81 86 L91 112 L101 86"
        fill="none" stroke="#1b1206" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"/>
 </g>'''
# The face's edge: a mid indigo that separates the light face from a dark and from a light desktop.
EDGE = oklch(0.60, 0.10, 282)
BOX_SCALE, BOX_CY = 6.96, 500  # the box at 68 % of the tile, centred a little above the middle


def icon_document(out, dev):
    """An Icon Composer document: the box group over the ground group; a dev icon adds the pill."""
    if out.exists():
        shutil.rmtree(out)
    assets = out / 'Assets'
    assets.mkdir(parents=True)
    # The brand's floor shadow (cx 64, cy 122.7, rx 40, ry 6 on its 128 grid) lies in the ground.
    ty = BOX_CY - 69.87 * BOX_SCALE
    floor = (512, ty + 122.7 * BOX_SCALE, 40 * BOX_SCALE, 6 * BOX_SCALE)
    lilac(1024, 1024, shadow=floor).save(assets / 'ground.png', icc_profile=SRGB)
    (assets / 'box.svg').write_text(box_svg(BOX_SCALE, BOX_CY, floor_shadow=False))
    layer = lambda name, ext='svg': {'image-name': f'{name}.{ext}', 'name': name, 'glass': False, 'fill': 'none'}
    groups = [
        {'name': 'box', 'layers': [layer('box')], 'shadow': {'kind': 'neutral', 'opacity': 0.5},
         'translucency': {'enabled': False, 'value': 0}},
        {'name': 'ground', 'layers': [layer('ground', 'png')], 'shadow': {'kind': 'none', 'opacity': 0},
         'translucency': {'enabled': False, 'value': 0}},
    ]
    if dev:
        svg = box_svg(BOX_SCALE, BOX_CY, extra=DEV_PILL, floor_shadow=False)
        # Only the pill: the box's own drawing is left out of this layer.
        inner = (BRAND / 'hyperbox.svg').read_text().split('>', 1)[1].rsplit('</svg>', 1)[0].replace(FLOOR_SHADOW, '')
        (assets / 'dev.svg').write_text(svg.replace(inner, ''))
        groups.insert(0, {'name': 'dev', 'layers': [layer('dev')], 'shadow': {'kind': 'neutral', 'opacity': 0.4},
                          'translucency': {'enabled': False, 'value': 0}})
    base = ','.join(f'{v / 255:.4f}' for v in oklch(*LILAC_BASE))
    doc = {'groups': groups, 'fill': {'solid': f'srgb:{base},1.0'},
           'supported-platforms': {'squares': ['macOS']}}
    (out / 'icon.json').write_text(json.dumps(doc, indent=2) + '\n')


def compile_icon(document, car, icns):
    """actool: the Assets.car that macOS 26 and later read (CFBundleIconName "Hyperbox") and the .icns
    for older macOS."""
    with tempfile.TemporaryDirectory() as scratch:
        # actool names the icon after the document: both variants compile as "Hyperbox".
        source = pathlib.Path(scratch) / 'src' / 'Hyperbox.icon'
        shutil.copytree(document, source)
        subprocess.run(['xcrun', 'actool', str(source), '--compile', scratch, '--platform', 'macosx',
                        '--minimum-deployment-target', '13.0', '--app-icon', 'Hyperbox',
                        '--output-partial-info-plist', f'{scratch}/partial.plist'],
                       check=True, stdout=subprocess.DEVNULL)
        shutil.copyfile(f'{scratch}/Assets.car', car)
        shutil.copyfile(f'{scratch}/Hyperbox.icns', icns)


# The volume icon, drawn at 4x and reduced: continuous corners (superellipse quarters).
N, K = 1024, 4
M = N * K


def squircle(box, r, top=True, bottom=True, n=4.0):
    x0, y0, x1, y1 = [v * K for v in box]
    r *= K
    t = np.linspace(0, np.pi / 2, 64)
    qx, qy = np.cos(t) ** (2 / n), np.sin(t) ** (2 / n)
    corner = lambda cx, cy, sx, sy, rr: list(zip(cx + sx * rr * qx, cy + sy * rr * qy))
    rt, rb = (r if top else 0), (r if bottom else 0)
    points = []
    points += corner(x1 - rt, y0 + rt, 1, -1, rt)[::-1] if rt else [(x1, y0)]
    points += corner(x1 - rb, y1 - rb, 1, 1, rb) if rb else [(x1, y1)]
    points += corner(x0 + rb, y1 - rb, -1, 1, rb)[::-1] if rb else [(x0, y1)]
    points += corner(x0 + rt, y0 + rt, -1, -1, rt) if rt else [(x0, y0)]
    mask = Image.new('L', (M, M), 0)
    ImageDraw.Draw(mask).polygon(points, fill=255)
    return mask


def vertical(top, bottom, box):
    x0, y0, x1, y1 = [v * K for v in box]
    g = np.linspace(0, 1, y1 - y0)[:, None]
    col = np.array(top, float) * (1 - g) + np.array(bottom, float) * g
    image = Image.new('RGBA', (M, M), (0, 0, 0, 0))
    image.paste(Image.fromarray(np.repeat(col[:, None, :], x1 - x0, 1).astype(np.uint8)).convert('RGBA'), (x0, y0))
    return image


def masked(image, mask):
    image = image.copy()
    image.putalpha(ImageChops.multiply(image.getchannel('A'), mask))
    return image


def svg_png(svg_text, px):
    with tempfile.TemporaryDirectory() as scratch:
        (pathlib.Path(scratch) / 'in.svg').write_text(svg_text)
        subprocess.run(['rsvg-convert', '-w', str(px), '-h', str(px), f'{scratch}/in.svg', '-o', f'{scratch}/out.png'],
                       check=True)
        return Image.open(f'{scratch}/out.png').convert('RGBA')


def volume():
    """Apple's drive form at the size of a system disk: a body with continuous corners that turn
    over about 50 px (a superellipse of radius 120), a 106 px neutral bay with an LED, the face in the
    icon's ground with a 6 px edge, a side shade and a top light, and the brand box 460 px wide on the
    face."""
    x0, x1, y0, yb, y1, r = 152, 872, 74, 842, 948, 120
    canvas = Image.new('RGBA', (M, M), (0, 0, 0, 0))
    shadow = Image.new('RGBA', (M, M), (0, 0, 0, 0))
    shadow.paste((0, 0, 0, 80), (0, 10 * K), squircle((x0, y0, x1, y1), r))
    canvas = Image.alpha_composite(canvas, shadow.filter(ImageFilter.GaussianBlur(12 * K)))
    bay = squircle((x0, yb - 30, x1, y1), r, top=False)  # under the face: only its bottom corners round
    canvas = Image.alpha_composite(canvas, masked(vertical(oklch(0.905, 0.004, 285), oklch(0.777, 0.006, 285),
                                                           (x0, yb - 30, x1, y1)), bay))
    draw = ImageDraw.Draw(canvas)
    cy = (yb + y1) // 2 + 2
    draw.ellipse(((790 - 13) * K, (cy - 9) * K, (790 + 13) * K, (cy + 9) * K),
                 fill=oklch(0.985, 0.001, 285) + (255,), outline=oklch(0.55, 0.004, 285) + (170,), width=2 * K)
    fw, fh = x1 - x0, yb - y0
    face = Image.new('RGBA', (M, M), (0, 0, 0, 0))
    lit = lilac(fw, fh)  # the icon's ground
    face.paste(lit.resize((fw * K, fh * K), Image.BICUBIC).convert('RGBA'), (x0 * K, y0 * K))
    xs = np.linspace(-1, 1, fw * K)[None, :]
    band = 56 / fw  # 28 px at each side
    shade = (np.clip((np.abs(xs) - (1 - band)) / band, 0, 1) ** 1.6 * 60).astype(np.uint8)
    strip = Image.new('RGBA', (fw * K, fh * K), (0, 0, 0, 0))
    strip.putalpha(Image.fromarray(np.repeat(shade, fh * K, 0)))
    dark = Image.new('RGBA', (M, M), (0, 0, 0, 0))
    dark.paste(strip, (x0 * K, y0 * K))
    face = Image.alpha_composite(face, dark)
    face_mask = squircle((x0, y0, x1, yb), r, bottom=False)
    canvas = Image.alpha_composite(canvas, masked(face, face_mask))
    # The joint: the face's shadow on the bay, the bay's lit lip.
    seam = Image.new('RGBA', (M, M), (0, 0, 0, 0))
    ImageDraw.Draw(seam).rectangle((x0 * K, (yb - 1) * K, x1 * K, yb * K), fill=EDGE + (140,))
    canvas = Image.alpha_composite(canvas, seam)
    lip = Image.new('RGBA', (M, M), (0, 0, 0, 0))
    ImageDraw.Draw(lip).rectangle((x0 * K, (yb + 1) * K, x1 * K, (yb + 3) * K - 1), fill=oklch(0.99, 0, 0) + (255,))
    canvas = Image.alpha_composite(canvas, masked(lip, bay))
    # A lit edge, as Apple's drives have: a thin edge (2 px at 1024, 55 %), a light along the face's top
    # and upper corners that fades by y 300, and a bright first row on the bay.
    edge = Image.new('RGBA', (M, M), EDGE + (0,))
    # MinFilter(n) erodes (n - 1) / 2 pixels: 2 px at 1024.
    edge.putalpha(ImageChops.subtract(face_mask, face_mask.filter(ImageFilter.MinFilter(4 * K + 1))).point(lambda v: v * 55 // 100))
    canvas = Image.alpha_composite(canvas, edge)
    inner = ImageChops.subtract(face_mask.filter(ImageFilter.MinFilter(4 * K + 1)), face_mask.filter(ImageFilter.MinFilter(8 * K + 1)))
    fade = Image.fromarray((np.clip(1 - (np.arange(M)[:, None] / K - y0) / (300 - y0), 0, 1) * 178).astype(np.uint8).repeat(M, 1))
    light = Image.new('RGBA', (M, M), oklch(0.98, 0.01, 285) + (0,))
    light.putalpha(ImageChops.multiply(inner, fade))
    canvas = Image.alpha_composite(canvas, light)
    canvas = Image.alpha_composite(canvas, svg_png(box_svg(4.6 * K, (y0 + yb) / 2 * K - 6 * K, size=M), M))
    final = canvas.reduce(K)
    face_1024 = face_mask.reduce(K)

    def at(px):
        """The icon at `px`. Below 256 px the 6/1024 edge is thinner than a pixel, so the face gets its
        own whole-pixel edge (1 px, 2 px at 128)."""
        image = final.resize((px, px), Image.BOX)  # a box filter cannot ring: no black seam row
        if px >= 256:
            return image
        mask = face_1024.resize((px, px), Image.LANCZOS).point(lambda v: 255 if v >= 128 else 0)
        width = 2 if px >= 128 else 1
        ring = ImageChops.subtract(mask, mask.filter(ImageFilter.MinFilter(2 * width + 1)))
        edge = Image.new('RGBA', (px, px), EDGE + (0,))
        edge.putalpha(ring)
        return Image.alpha_composite(image, edge)

    with tempfile.TemporaryDirectory() as scratch:
        iconset = pathlib.Path(scratch) / 'volume.iconset'
        iconset.mkdir()
        for px in (16, 32, 128, 256, 512):
            at(px).save(iconset / f'icon_{px}x{px}.png')
            at(px * 2).save(iconset / f'icon_{px}x{px}@2x.png')
        subprocess.run(['iconutil', '-c', 'icns', str(iconset), '-o', str(HERE / 'hyperbox-volume.icns')], check=True)
    final.resize((512, 512), Image.LANCZOS).save(HERE / 'hyperbox-volume-512.png')


# The menu bar glyph: the brand's depth glyph (../brand/hyperbox-symbolic.svg), black for a template
# image, right face at 60 %; the paper enlarged so it stays a shape at 1x.
SIL = ('M6.61 1.60 Q8.00 0.80 9.39 1.60 L13.21 3.80 Q14.60 4.60 14.60 6.20 L14.60 9.80 Q14.60 11.40 13.21 12.20 '
       'L9.39 14.40 Q8.00 15.20 6.61 14.40 L2.79 12.20 Q1.40 11.40 1.40 9.80 L1.40 6.20 Q1.40 4.60 2.79 3.80 Z')
HOLE = ('M7.13 3.09 Q8.00 2.60 8.87 3.09 L11.73 4.71 Q12.60 5.20 11.73 5.69 L8.52 7.50 Q8.00 7.80 7.48 7.50 '
        'L4.27 5.69 Q3.40 5.20 4.27 4.71 Z')
PAPER = ('M7.40 3.45 Q8.00 3.18 8.60 3.45 L11.25 4.88 Q11.75 5.20 11.25 5.52 L8.60 6.95 Q8.00 7.22 7.40 6.95 '
         'L4.75 5.52 Q4.25 5.20 4.75 4.88 Z')
# At 1x the opening is drawn as pixels (rows: first..last column): a 10 x 5 diamond with a 1 px clear
# ring around a 8 x 3 paper diamond (rows 4 / 8 / 4 px). Columns 0-8 are the left face (alpha 255), 9-17 the right (153).
HOLE_1X = {4: (7, 10), 5: (5, 12), 6: (4, 13), 7: (5, 12), 8: (7, 10)}
PAPER_1X = {5: (7, 10), 6: (5, 12), 7: (7, 10)}


def glyph_svg(waits):
    t = f'translate(9 9) scale({16 / 14.4:.4f}) translate(-8 -8)'  # the 14.4-unit silhouette, 16 pt tall
    paper = f'<path d="{PAPER}" fill="#000"/>' if waits else ''
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" width="18" height="18">
 <clipPath id="l"><rect x="0" y="0" width="8" height="16"/></clipPath><clipPath id="r"><rect x="8" y="0" width="8" height="16"/></clipPath>
 <g transform="{t}">
  <path fill="#000" fill-rule="evenodd" clip-path="url(#l)" d="{SIL} {HOLE}"/>
  <path fill="#000" fill-opacity=".6" fill-rule="evenodd" clip-path="url(#r)" d="{SIL} {HOLE}"/>
  {paper}
 </g>
</svg>'''


def glyphs():
    for name, waits in (('waits', True), ('clear', False)):
        svg_png(glyph_svg(waits), 36).save(HERE / f'menubar-{name}@2x.png')
        image = svg_png(glyph_svg(waits), 18)
        px = image.load()
        for y in range(3, 9):
            for x in range(4, 14):
                if y == 3 and not 6 <= x <= 11:
                    continue
                lo, hi = HOLE_1X.get(y, (99, -1))
                alpha = 0 if lo <= x <= hi else (255 if x <= 8 else 153)
                if waits and y in PAPER_1X and PAPER_1X[y][0] <= x <= PAPER_1X[y][1]:
                    alpha = 140 if y == 6 and x in PAPER_1X[y] else 255  # soft side tips: a diamond
                px[x, y] = (0, 0, 0, alpha)
        image.save(HERE / f'menubar-{name}.png')


def main():
    for dev, suffix in ((False, ''), (True, '-dev')):
        document = HERE / f'Hyperbox{suffix}.icon'
        icon_document(document, dev)
        compile_icon(document, HERE / f'Assets{suffix}.car', HERE / f'hyperbox{suffix}.icns')
    volume()
    glyphs()
    print('ok')


if __name__ == '__main__':
    main()
