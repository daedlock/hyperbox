#!/usr/bin/env bash
# A smoke check of the DMG on the Mac that built it: the bundle's signature holds, every library
# it loads is inside the bundle (nothing from Homebrew or the Qt install), the updater is in
# place, and the app starts and stays up (the demo).
#   packaging/macos/smoke.sh dist/macos/Hyperbox-0.1.20-macos-arm64.dmg
set -euo pipefail
dmg=$1

# The image as a download sees it: Gatekeeper checks a signed image when the Finder opens it, and
# refuses one that is not notarized ("Not Opened", the 0.1.30 release). An unsigned image is not
# checked; a signed one must carry its notarization ticket. The check reads the ticket, not
# spctl: GitHub's macOS runners turn Gatekeeper off, and spctl there accepts everything.
if codesign -d "$dmg" >/dev/null 2>&1; then
  xcrun stapler validate "$dmg" >/dev/null 2>&1 ||
    { echo "the disk image is signed but not notarized: macOS will not open it"; exit 1; }
  echo "disk image: signed and notarized"
else
  echo "disk image: unsigned (Gatekeeper does not check it)"
fi

mount=$(mktemp -d)
hdiutil attach -nobrowse -readonly -quiet -mountpoint "$mount" "$dmg"
trap 'hdiutil detach -quiet "$mount" || true' EXIT
app="$mount/Hyperbox.app"
[ -d "$app" ] || { echo "no Hyperbox.app in $dmg"; exit 1; }

codesign --verify --deep --strict "$app"
# A self-signed certificate is not trusted, so codesign prints no Authority line for it: the
# designated requirement names the certificate (ad hoc: a cdhash).
requirement=$(codesign -d -r- "$app" 2>&1 | sed -n 's/^designated => //p')
echo "signature: $requirement"
if [ -n "${APPLE_SIGN_IDENTITY:-}" ] && [[ "$requirement" != *certificate* ]]; then
  echo "signed ad hoc, not with $APPLE_SIGN_IDENTITY"
  exit 1
fi

# The Velopack install context: without it the app never updates (docs/adr/0017).
for f in UpdateMac sq.version; do
  [ -f "$app/Contents/MacOS/$f" ] || { echo "missing Contents/MacOS/$f: not packed by vpk"; exit 1; }
done
echo "updater: present"

outside=$(find "$app" -type f \( -perm -u+x -o -name '*.dylib' \) -exec otool -L {} + 2>/dev/null |
  grep -E '^\s+(/opt/homebrew|/usr/local|/Users|/home)' | sort -u || true)
if [ -n "$outside" ]; then echo "libraries outside the bundle:"; echo "$outside"; exit 1; fi
echo "libraries: all inside the bundle"

# The app on a copy (the image is read-only), on the real platform (the bundle has no offscreen
# plugin; a Mac runner has a window server): it must stay up for 8 s.
work=$(mktemp -d)
ditto "$app" "$work/Hyperbox.app"
export HYPERBOX_HOME="$work/home" TMPDIR="$work"
"$work/Hyperbox.app/Contents/MacOS/hyperbox" --demo >"$work/log" 2>&1 &
pid=$!
sleep 8
if ! kill -0 "$pid" 2>/dev/null; then
  echo "the app ended early:"
  tail -n 40 "$work/log"
  exit 1
fi
kill "$pid"
wait "$pid" 2>/dev/null || true
echo "start: the demo ran for 8 s"
rm -rf "$work"
