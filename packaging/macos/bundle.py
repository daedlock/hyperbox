#!/usr/bin/env python3
"""Makes the macOS app bundle from a built `hyperbox` binary: the Info.plist, the icon and the
binary, nothing else. The release build (build.sh) then runs macdeployqt on it; a dev build
(tools/hb.py) runs the bundle as it is, with Qt from Homebrew.

    python3 packaging/macos/bundle.py <binary> <out.app> --version X.Y.Z [--dev <profile>]

macOS gives notifications, the Keychain's app name, a login item and the Dock icon only to an app
bundle with a bundle identifier, so a bare binary cannot do what the installed app does. A dev
profile gets its own bundle identifier (email.hyperbox.Hyperbox.<profile>), name and icon, as its
desktop entry does on Linux (crates/app/src/dev_launcher.rs)."""
import argparse
import pathlib
import shutil
import subprocess

HERE = pathlib.Path(__file__).resolve().parent
ICONS = HERE.parents[1] / 'crates' / 'desktop' / 'data' / 'icons' / 'macos'
APP_ID = 'email.hyperbox.Hyperbox'


def make(binary, app, version, dev=None):
    app = pathlib.Path(app)
    if app.exists():
        shutil.rmtree(app)
    contents = app / 'Contents'
    (contents / 'MacOS').mkdir(parents=True)
    (contents / 'Resources').mkdir()
    name = 'Hyperbox' if dev is None else f'Hyperbox {dev}'
    bundle_id = APP_ID if dev is None else f'{APP_ID}.{dev}'
    scheme = 'hyperbox' if dev is None else f'hyperbox-{dev.lower()}'.replace('_', '-')
    plist = (HERE / 'Info.plist').read_text()
    for key, value in (('@NAME@', name), ('@BUNDLE_ID@', bundle_id), ('@VERSION@', version), ('@SCHEME@', scheme)):
        plist = plist.replace(key, value)
    (contents / 'Info.plist').write_text(plist)
    (contents / 'PkgInfo').write_text('APPL????')
    shutil.copy2(binary, contents / 'MacOS' / 'hyperbox')
    # The icon (crates/desktop/data/icons/macos/build.py): Assets.car for macOS 26 and later, which draw
    # it with Liquid Glass and its dark, clear and tinted looks (CFBundleIconName), and the .icns for
    # older macOS (CFBundleIconFile).
    suffix = '' if dev is None else '-dev'
    shutil.copy2(ICONS / f'Assets{suffix}.car', contents / 'Resources' / 'Assets.car')
    shutil.copy2(ICONS / f'hyperbox{suffix}.icns', contents / 'Resources' / 'hyperbox.icns')
    # An ad hoc seal: macOS gives notifications and the Keychain's app identity only to a signed
    # bundle (the release build signs again after macdeployqt and vpk).
    subprocess.run(['codesign', '--force', '--deep', '--sign', '-', str(app)], check=True)
    return app


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    parser.add_argument('binary')
    parser.add_argument('app')
    parser.add_argument('--version', required=True)
    parser.add_argument('--dev', help='the dev profile name (Devel): its own bundle id, name and icon')
    args = parser.parse_args()
    print(make(args.binary, args.app, args.version, args.dev))


if __name__ == '__main__':
    main()
