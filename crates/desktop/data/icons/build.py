#!/usr/bin/env python3
"""Every app icon file, from the brand SVGs in brand/: verbatim copies of `project/hyperbox-brand/` in the
Hyperbox Brand artifact (page "Hyperbox brand (current)", hand-off 2026-11-28; its rules are in brackets).

- hicolor/scalable/apps/email.hyperbox.Hyperbox.svg and hicolor/<px>x<px>/apps/email.hyperbox.Hyperbox.png:
  the installed app icon, the indigo box [one icon for light and dark desktops].
- hicolor/symbolic/apps/email.hyperbox.Hyperbox[-clear]-symbolic.svg: the one-colour depth glyph (right face at
  60 %) that the desktop recolours, for the tray [top bars, trays and panels]: mail waits, or inbox clear.
- crates/ui/images/hyperbox-icon.png and @2x: the app icon in the app (first run, 48 px) and the notification.
- crates/ui/images/hyperbox-empty.png and @2x: the empty box [“Inbox clear” states], 128 px.
- crates/ui/images/tray/email.hyperbox.Hyperbox-tray-{waits,clear}-<px>.png: the white glyph, for a tray that
  takes pixmaps only (the app makes the black one); the depth glyph at every size
  [16, 24 and 32 px: the depth glyph].
- dev/: the icon of a dev profile (a debug build): the app icon with a "DEV" pill, so the launcher and the
  taskbar tell it from the release app. The app installs it under the profile's app ID (dev_launcher.rs).
  It is not a brand file: the letters are strokes, so the icon needs no font.
- macos/hyperbox.icns and macos/hyperbox-dev.icns: the macOS app icon, from the brand tile (the box on the
  ink tile) on Apple's icon grid: the tile fills the 824 px square of the 1024 px canvas, with Apple's
  shadow, so it sits in the Dock like every other icon. The ICNS holds the PNG of each size Apple reads.
- macos/hyperbox-volume.icns: the DMG's volume icon, as macOS draws a disk image: the light drive with
  the box on its face (owner, 2026-12-05: the box alone, no tile).
The PNGs are rsvg-convert renders, as the brand's own hyperbox-<px>.png are.
Run after the brand files change: python3 crates/desktop/data/icons/build.py"""
import pathlib
import shutil
import struct
import subprocess
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
BRAND = HERE / 'brand'
IMAGES = HERE.parents[2] / 'ui' / 'images'
APP_ID = 'email.hyperbox.Hyperbox'
HICOLOR = (16, 22, 24, 32, 48, 64, 96, 128, 256, 512)
TRAY = (16, 20, 22, 24, 32, 40, 44, 48, 64)
DEV = (16, 24, 32, 48, 64, 128, 256)
# An amber pill over the lower half of the box, and D, E and V as dark strokes, 26 px high and 20 px wide.
DEV_PILL = '''<g>
  <rect x="9" y="75" width="110" height="48" rx="14" fill="#ffb020" stroke="#1b1206" stroke-opacity=".35" stroke-width="2"/>
  <path d="M27 86 V112 H35 Q47 112 47 99 Q47 86 35 86 Z M74 86 H54 V112 H74 M54 99 H70 M81 86 L91 112 L101 86"
        fill="none" stroke="#1b1206" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"/>
 </g>
'''


# Apple's icon grid: the 824 px tile centred on the 1024 px canvas, and its shadow (black at 30 %, 10 px
# down, 10 px blur). The ICNS types that macOS reads, by pixel size (a size at @2x shares the PNG).
MAC_GRID = (824, 1024)
MAC_SHADOW = 'dy="10" stdDeviation="10" flood-color="#000" flood-opacity=".3"'
ICNS_TYPES = {16: ['icp4'], 32: ['icp5', 'ic11'], 64: ['icp6', 'ic12'], 128: ['ic07'], 256: ['ic08', 'ic13'],
              512: ['ic09', 'ic14'], 1024: ['ic10']}


def render(svg, px, out):
    out.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(['rsvg-convert', '-w', str(px), '-h', str(px), str(BRAND / svg), '-o', str(out)], check=True)


def mac_icon_svg(dev):
    """The tile on Apple's grid; the dev icon carries the DEV pill inside the tile's box."""
    tile = (BRAND / 'hyperbox-tile.svg').read_text()
    if dev:
        tile = tile.replace('</g>\n</svg>', DEV_PILL + '</g>\n</svg>')
    inner = tile.split('>', 1)[1].rsplit('</svg>', 1)[0]
    size, canvas = MAC_GRID
    scale = size / 120  # the tile's rounded rect spans 4..124 of its 128 grid
    offset = (canvas - size) / 2 - 4 * scale
    return f"""<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 {canvas} {canvas}" width="{canvas}" height="{canvas}">
 <defs><filter id="macshadow" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" {MAC_SHADOW}/></filter></defs>
 <g filter="url(#macshadow)" transform="translate({offset:.3f} {offset:.3f}) scale({scale:.5f})">{inner}</g>
</svg>
"""


def volume_icon_svg():
    """The disk image on the desktop: a light drive (the system's disk icon shape, a tall rounded
    slab with a darker base) with the box itself on its face (no tile: the drive is the ground),
    on Apple's grid with Apple's shadow."""
    box = (BRAND / 'hyperbox.svg').read_text()
    inner = box.split('>', 1)[1].rsplit('</svg>', 1)[0]
    canvas = 1024
    # The drive: 700 wide, 820 tall, centred; its base is a 46 px darker band.
    w, h, r = 700, 820, 56
    x, y = (canvas - w) / 2, (canvas - h) / 2 - 10
    # The box fills the face: its silhouette spans x 14..114 and y 14..125.74 of the 128 grid
    # (make-icons.py: TOP, HW, RH, SIDE), drawn 560 wide, with the silhouette's centre on the
    # face's centre, 6 px up for the soft shadow under it.
    scale = 560 / 100
    face_cx, face_cy = canvas / 2, y + (h - 46) / 2
    tx, ty = face_cx - 64 * scale, face_cy - (14 + 125.74) / 2 * scale - 6
    return f"""<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 {canvas} {canvas}" width="{canvas}" height="{canvas}">
 <defs>
  <filter id="volshadow" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" {MAC_SHADOW}/></filter>
  <linearGradient id="volface" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#f4f4f6"/><stop offset="1" stop-color="#dcdce1"/></linearGradient>
  <linearGradient id="volbase" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#b9b9c1"/><stop offset="1" stop-color="#a3a3ad"/></linearGradient>
  <clipPath id="volclip"><rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}"/></clipPath>
 </defs>
 <g filter="url(#volshadow)">
  <rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" fill="url(#volbase)"/>
  <g clip-path="url(#volclip)">
   <rect x="{x}" y="{y}" width="{w}" height="{h - 46}" rx="{r}" fill="url(#volface)"/>
   <rect x="{x}" y="{y + h - 46 - r}" width="{w}" height="{r}" fill="url(#volface)"/>
   <rect x="{x + 1}" y="{y + 1}" width="{w - 2}" height="{h - 48}" rx="{r - 1}" fill="none" stroke="#ffffff" stroke-opacity=".7"/>
  </g>
  <rect x="{x + .5}" y="{y + .5}" width="{w - 1}" height="{h - 1}" rx="{r}" fill="none" stroke="#000" stroke-opacity=".12"/>
 </g>
 <g transform="translate({tx:.3f} {ty:.3f}) scale({scale:.5f})">{inner}</g>
</svg>
"""


def write_icns(svg_text, out):
    out.parent.mkdir(parents=True, exist_ok=True)
    entries = b''
    with tempfile.TemporaryDirectory() as scratch:
        svg = pathlib.Path(scratch) / 'icon.svg'
        svg.write_text(svg_text)
        for px, types in ICNS_TYPES.items():
            png = pathlib.Path(scratch) / f'{px}.png'
            subprocess.run(['rsvg-convert', '-w', str(px), '-h', str(px), str(svg), '-o', str(png)], check=True)
            data = png.read_bytes()
            for kind in types:
                entries += kind.encode() + struct.pack('>I', 8 + len(data)) + data
    out.write_bytes(b'icns' + struct.pack('>I', 8 + len(entries)) + entries)


def copy(svg, out):
    out.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(BRAND / svg, out)


def main():
    copy('hyperbox.svg', HERE / 'hicolor' / 'scalable' / 'apps' / f'{APP_ID}.svg')
    copy('hyperbox-symbolic.svg', HERE / 'hicolor' / 'symbolic' / 'apps' / f'{APP_ID}-symbolic.svg')
    copy('hyperbox-clear-symbolic.svg', HERE / 'hicolor' / 'symbolic' / 'apps' / f'{APP_ID}-clear-symbolic.svg')
    for px in HICOLOR:
        render('hyperbox.svg', px, HERE / 'hicolor' / f'{px}x{px}' / 'apps' / f'{APP_ID}.png')
    render('hyperbox.svg', 48, IMAGES / 'hyperbox-icon.png')
    render('hyperbox.svg', 96, IMAGES / 'hyperbox-icon@2x.png')
    render('hyperbox-empty.svg', 128, IMAGES / 'hyperbox-empty.png')
    render('hyperbox-empty.svg', 256, IMAGES / 'hyperbox-empty@2x.png')
    for px in TRAY:
        render('mono-hyperbox-depth-white.svg', px, IMAGES / 'tray' / f'{APP_ID}-tray-waits-{px}.png')
        render('mono-hyperbox-depth-clear-white.svg', px, IMAGES / 'tray' / f'{APP_ID}-tray-clear-{px}.png')
    dev = HERE / 'dev' / 'scalable.svg'
    dev.parent.mkdir(parents=True, exist_ok=True)
    dev.write_text((BRAND / 'hyperbox.svg').read_text().replace('</svg>', ' ' + DEV_PILL + '</svg>'))
    for px in DEV:
        subprocess.run(['rsvg-convert', '-w', str(px), '-h', str(px), str(dev), '-o', str(HERE / 'dev' / f'{px}.png')],
                       check=True)
    write_icns(mac_icon_svg(dev=False), HERE / 'macos' / 'hyperbox.icns')
    write_icns(mac_icon_svg(dev=True), HERE / 'macos' / 'hyperbox-dev.icns')
    (HERE / 'macos' / 'hyperbox-1024.png').write_bytes(render_text(mac_icon_svg(dev=False), 1024))
    write_icns(volume_icon_svg(), HERE / 'macos' / 'hyperbox-volume.icns')
    (HERE / 'macos' / 'hyperbox-volume-512.png').write_bytes(render_text(volume_icon_svg(), 512))
    print('ok')


def render_text(svg_text, px):
    """A PNG of an SVG given as text (the DMG background shows the icon)."""
    with tempfile.TemporaryDirectory() as scratch:
        svg = pathlib.Path(scratch) / 'icon.svg'
        svg.write_text(svg_text)
        png = pathlib.Path(scratch) / 'icon.png'
        subprocess.run(['rsvg-convert', '-w', str(px), '-h', str(px), str(svg), '-o', str(png)], check=True)
        return png.read_bytes()


if __name__ == '__main__':
    main()
