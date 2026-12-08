#!/usr/bin/env bash
# The macOS release build, for the architecture of this Mac (arm64 on Apple silicon): one cargo
# build, one app bundle, and from that bundle (docs/adr/0017):
#   dist/macos/Hyperbox-<version>-macos-<arch>.dmg
#                                             the disk image people download: Hyperbox.app and a
#                                             link to Applications on the brand background
#   dist/macos/Hyperbox-*-macos-<arch>-full.nupkg, releases.macos-<arch>.json, assets.macos-<arch>.json
#                                             the app's own updates (Velopack), as on Linux
# Needs: Rust, Qt 6 (QMAKE names its qmake, else qmake6 on PATH), Homebrew's
# icu4c, vpk (dotnet tool install -g vpk --version 1.2.161) and dmgbuild (pip install dmgbuild).
# Signing: APPLE_SIGN_IDENTITY names a code signing identity in the keychain (its SHA-1 hash or
# its name): Hyperbox's self-signed certificate, or a "Developer ID Application" certificate. With
# a Developer ID, APPLE_NOTARY_PROFILE names a notarytool keychain profile, and the DMG is signed
# and notarized too (only then: see below). Without an identity
# the bundle gets an ad hoc signature (docs/release.md).
# The OAuth clients and the logo key come from the environment (see docs/release.md).
set -euo pipefail
cd "$(dirname "$0")/../.."

version=${HYPERBOX_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)}
export HYPERBOX_VERSION=$version
arch=$(uname -m)
out=${OUT:-dist/macos}
target=${CARGO_TARGET_DIR:-target}
channel="macos-$arch"
identity=${APPLE_SIGN_IDENTITY:-}
notary=${APPLE_NOTARY_PROFILE:-}
qmake=${QMAKE:-qmake6}
macdeployqt="$(dirname "$("$qmake" -query QT_HOST_BINS)/x")/macdeployqt"
[ -x "$macdeployqt" ] || macdeployqt=$(command -v macdeployqt)

# The oldest macOS the bundle runs on: Qt 6.12 and Homebrew's ICU set the floor (docs/release.md).
export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-15.0}
export CARGO_BUILD_RUSTC_WRAPPER=${CARGO_BUILD_RUSTC_WRAPPER:-}
# The line tables go to a dSYM beside the binary, for the release workflow's symbol upload
# (docs/adr/0026); the app's binary keeps none. Its UUID ties a crash's frames to it.
export CARGO_PROFILE_RELEASE_SPLIT_DEBUGINFO=packed
cargo build --release --locked -p hyperbox --bin hyperbox
# Beside the release folder, whose files all go to the release.
rm -rf dist/symbols
mkdir -p dist/symbols
cp -R "$target/release/hyperbox.dSYM" dist/symbols/

work=$(mktemp -d)
app="$work/Hyperbox.app"
python3 packaging/macos/bundle.py "$target/release/hyperbox" "$app" --version "$version"
# Qt's frameworks, the plugins and the QML modules that
# the sources import, next to the binary, with their install names fixed. It prints errors for
# plugins whose libraries are not on this Mac (the SQL drivers, the serial position plugin): they
# are not in the app, and the folders go below.
"$macdeployqt" "$app" -qmldir=crates/app/qml -qmldir=crates/ui/qml
rm -rf "$app/Contents/PlugIns/position" "$app/Contents/PlugIns/canbus" "$app/Contents/PlugIns/sqldrivers"
# Qt's macOS builds are universal (arm64 and x86_64): keep this Mac's architecture only, which
# halves the bundle.
find "$app" -type f \( -perm -u+x -o -name '*.dylib' \) | while read -r file; do
  if [ "$(lipo -archs "$file" 2>/dev/null | wc -w)" -gt 1 ]; then
    lipo -thin "$arch" "$file" -output "$file.thin" && mv -f "$file.thin" "$file"
  fi
done

mkdir -p "$out"
sign_args=()
if [ -n "$identity" ]; then
  sign_args+=(--signAppIdentity "$identity" --signEntitlements packaging/macos/hyperbox.entitlements)
  [ -z "$notary" ] || sign_args+=(--notaryProfile "$notary")
fi
# vpk adds its updater (Contents/MacOS/UpdateMac) and the version file (sq.version), signs and
# notarizes when it has an identity, and makes the portable zip of the finished app, the full
# package, a delta from the last release when that release's full package is in the folder, and
# the feed releases.macos-<arch>.json. The pack ID and the channels name the packages and the
# updater's folders: never change them.
if [ -n "${PREVIOUS_RELEASES:-}" ]; then
  vpk download github --repoUrl "$PREVIOUS_RELEASES" --channel "$channel" --outputDir "$out" \
    || echo "no earlier release in $PREVIOUS_RELEASES: no delta package"
fi
vpk pack --yes --skip-updates --packId Hyperbox --packTitle Hyperbox --packVersion "$version" \
  --channel "$channel" --packDir "$app" --mainExe hyperbox \
  --icon crates/desktop/data/icons/macos/hyperbox.icns --noInst --outputDir "$out" \
  ${sign_args[@]+"${sign_args[@]}"}

# The finished app (with the updater) comes out of the portable zip; the DMG holds it.
rm -rf "$work/dmg"
mkdir -p "$work/dmg"
ditto -x -k "$out/Hyperbox-$channel-Portable.zip" "$work/dmg"
final="$work/dmg/Hyperbox.app"
[ -d "$final" ] || { echo "vpk made no Hyperbox.app in the portable zip"; exit 1; }
if [ -z "$identity" ]; then
  # An ad hoc signature on every part: Apple silicon runs no unsigned code at all.
  codesign --force --deep --sign - "$final"
fi
rm -f "$out/Hyperbox-$channel-Portable.zip"

# The disk image: dmgbuild writes the Finder layout itself (no Finder scripting), so it works on a
# headless Mac and in CI. The background is a two-resolution TIFF for Retina displays.
tiffutil -cathidpicheck packaging/macos/dmg/background.png packaging/macos/dmg/background@2x.png \
  -out "$work/background.tiff"
# Every file people download names its version (owner, 2026-12-05).
dmg="$out/Hyperbox-$version-$channel.dmg"
rm -f "$dmg"
dmgbuild -s packaging/macos/dmg/settings.py -D app="$final" -D background="$work/background.tiff" \
  -D icon="$PWD/crates/desktop/data/icons/macos/hyperbox-volume.icns" "Hyperbox" "$dmg"
# Only a notarized image gets a signature. macOS checks a signed image when it opens, so a
# self-signed or not-yet-notarized one stops at "Not Opened" before anyone sees the app. macOS
# does not check an unsigned image, and the app inside it gets the usual Open Anyway.
if [ -n "$notary" ]; then
  codesign --force --sign "$identity" --timestamp "$dmg"
  xcrun notarytool submit "$dmg" --keychain-profile "$notary" --wait
  xcrun stapler staple "$dmg"
fi
rm -rf "$work"
echo "built $dmg"
