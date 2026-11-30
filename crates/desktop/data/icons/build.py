#!/usr/bin/env python3
"""Every app icon file, from the brand SVGs in brand/: verbatim copies of `project/hyperbox-brand/` in the
Hyperbox Brand artifact (page "Hyperbox brand (current)", hand-off 2026-11-28; its rules are in brackets).

- hicolor/scalable/apps/email.hyperbox.Hyperbox.svg and hicolor/<px>x<px>/apps/email.hyperbox.Hyperbox.png:
  the installed app icon, the indigo box [one icon for light and dark desktops].
- hicolor/symbolic/apps/email.hyperbox.Hyperbox[-clear]-symbolic.svg: the one-colour glyph that the desktop
  recolours, for the tray [top bars, trays and panels]: mail waits, or inbox clear.
- crates/ui/images/hyperbox-icon.png and @2x: the app icon in the app (first run, 48 px) and the notification.
- crates/ui/images/hyperbox-empty.png and @2x: the empty box [“Inbox clear” states], 128 px.
- crates/ui/images/tray/email.hyperbox.Hyperbox-tray-{waits,clear}-<px>.png: the white glyph, for a tray that
  takes pixmaps only (the app makes the black one); below 20 px the flat glyph, from 20 px the depth glyph
  [16 px flat; 24 and 32 px depth].
- dev/: the icon of a dev profile (a debug build): the app icon with a "DEV" pill, so the launcher and the
  taskbar tell it from the release app. The app installs it under the profile's app ID (dev_launcher.rs).
  It is not a brand file: the letters are strokes, so the icon needs no font.
The PNGs are rsvg-convert renders, as the brand's own hyperbox-<px>.png are.
Run after the brand files change: python3 crates/desktop/data/icons/build.py"""
import pathlib
import shutil
import subprocess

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


def render(svg, px, out):
    out.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(['rsvg-convert', '-w', str(px), '-h', str(px), str(BRAND / svg), '-o', str(out)], check=True)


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
        depth = '-depth' if px >= 20 else ''
        render(f'mono-hyperbox{depth}-white.svg', px, IMAGES / 'tray' / f'{APP_ID}-tray-waits-{px}.png')
        render(f'mono-hyperbox{depth}-clear-white.svg', px, IMAGES / 'tray' / f'{APP_ID}-tray-clear-{px}.png')
    dev = HERE / 'dev' / 'scalable.svg'
    dev.parent.mkdir(parents=True, exist_ok=True)
    dev.write_text((BRAND / 'hyperbox.svg').read_text().replace('</svg>', ' ' + DEV_PILL + '</svg>'))
    for px in DEV:
        subprocess.run(['rsvg-convert', '-w', str(px), '-h', str(px), str(dev), '-o', str(HERE / 'dev' / f'{px}.png')],
                       check=True)
    print('ok')


if __name__ == '__main__':
    main()
