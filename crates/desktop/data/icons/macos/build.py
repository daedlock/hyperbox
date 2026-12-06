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
- hyperbox-volume.icns: the mounted DMG on the desktop: a 3D drive in Apple's drive form, its face in
  the icon's ground (volume/drive.png, rendered by volume/render.py in Blender), with the box on it.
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
from PIL import Image, ImageChops, ImageCms, ImageFilter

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


def lilac_rgb(w, h, spots=LILAC_SPOTS):
    """The lilac ground at w x h as sRGB floats (0..255), not dithered."""
    y, x = np.mgrid[0:h, 0:w].astype(float)
    unit = min(w, h)
    L, C, H = (np.full((h, w), v) for v in LILAC_BASE)
    for cx, cy, r, (l, c, hue), a in spots:
        wgt = a * np.exp(-((x - cx * w) ** 2 + (y - cy * h) ** 2) / (2 * (r * unit) ** 2))
        L, C, H = L * (1 - wgt) + l * wgt, C * (1 - wgt) + c * wgt, H * (1 - wgt) + hue * wgt
    return to_srgb(L, C, H)


def lilac(w, h, shadow=None, spots=LILAC_SPOTS, seed=5):
    """The lilac ground at w x h, dithered (no banding). `shadow` (cx, cy, rx, ry px) bakes the box's
    contact shadow into it: Apple asks for crisp edges in foreground layers."""
    rgb = lilac_rgb(w, h, spots)
    if shadow:
        y, x = np.mgrid[0:h, 0:w].astype(float)
        e = np.sqrt(((x - shadow[0]) / shadow[2]) ** 2 + ((y - shadow[1]) / shadow[3]) ** 2)
        rgb = rgb * (1 - 0.42 * np.clip(1 - e, 0, 1)[..., None])  # the brand's floor shadow: black 42 % to 0
    rgb = rgb + np.random.default_rng(seed).uniform(-0.8, 0.8, (h, w, 3))
    return Image.fromarray(np.clip(rgb, 0, 255).astype(np.uint8))


def volume_albedo(w, h, bay):
    """The drive's colours (sRGB, 0..1) over the silhouette's box at w x h, as two layers that
    volume/render.py bakes into the model: the face (the lilac over the face above row `bay`, its last
    row held below it, where the face shows beside the bay's ends) and the bay (neutral aluminium, light
    at its top, from row `bay` down)."""
    face = lilac_rgb(w, bay)
    face = np.concatenate([face, np.repeat(face[-1:], h - bay, 0)])
    t = np.linspace(0, 1, h - bay)[:, None]
    shade = to_srgb(0.93 - 0.13 * t, 0.004 + 0.002 * t, np.full_like(t, 285.0))
    shade = np.repeat(np.concatenate([np.repeat(shade[:1], bay, 0), shade]), w, 1)
    return np.stack([face, shade]) / 255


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


def svg_png(svg_text, px):
    with tempfile.TemporaryDirectory() as scratch:
        (pathlib.Path(scratch) / 'in.svg').write_text(svg_text)
        subprocess.run(['rsvg-convert', '-w', str(px), '-h', str(px), f'{scratch}/in.svg', '-o', f'{scratch}/out.png'],
                       check=True)
        return Image.open(f'{scratch}/out.png').convert('RGBA')


# The volume icon: volume/render.py renders the drive in 3D (Blender); here the box goes on its face.
VOLUME_TOP, VOLUME_JOINT = 74, 842  # the drive's top and the top of its bay
# The whole-pixel edge of the small sizes: the face's mid indigo, a neutral grey on the bay.
BAY_EDGE = oklch(0.62, 0.006, 285)


def volume(drive=HERE / 'volume' / 'drive.png', out=HERE):
    """The rendered drive with the brand box 460 px wide on its face (centred, 6 px above the middle
    for its floor shadow), as hyperbox-volume.icns and hyperbox-volume-512.png."""
    image = Image.open(drive).convert('RGBA')
    size = image.width * 4
    box = svg_png(box_svg(4.6 * 4, ((VOLUME_TOP + VOLUME_JOINT) / 2 - 6) * 4, size=size), size)
    final = Image.alpha_composite(image, box.reduce(4))
    body = image.getchannel('A').point(lambda v: 255 if v > 200 else 0)  # not the contact shadow

    def at(px):
        """The icon at `px`. Below 256 px the drive's lit edge is thinner than a pixel, so it gets a
        whole-pixel edge (1 px, 2 px at 128) that keeps it sharp on a light and on a dark desktop."""
        icon = final.resize((px, px), Image.BOX)  # a box filter cannot ring: no dark seam row
        if px >= 256:
            return icon
        mask = body.resize((px, px), Image.LANCZOS).point(lambda v: 255 if v >= 128 else 0)
        width = 2 if px >= 128 else 1
        ring = ImageChops.subtract(mask, mask.filter(ImageFilter.MinFilter(2 * width + 1)))
        edge = Image.new('RGBA', (px, px), EDGE + (0,))
        joint = round(VOLUME_JOINT * px / image.height)
        edge.paste(BAY_EDGE + (0,), (0, joint, px, px))
        edge.putalpha(ring)
        return Image.alpha_composite(icon, edge)

    with tempfile.TemporaryDirectory() as scratch:
        iconset = pathlib.Path(scratch) / 'volume.iconset'
        iconset.mkdir()
        for px in (16, 32, 128, 256, 512):
            at(px).save(iconset / f'icon_{px}x{px}.png')
            at(px * 2).save(iconset / f'icon_{px}x{px}@2x.png')
        subprocess.run(['iconutil', '-c', 'icns', str(iconset), '-o', str(out / 'hyperbox-volume.icns')], check=True)
    final.resize((512, 512), Image.BOX).save(out / 'hyperbox-volume-512.png')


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
