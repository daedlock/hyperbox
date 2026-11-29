#!/usr/bin/env bash
# Prepares hyperbox-bin for a release in a clone of the AUR repo, and commits it there. It does not
# push: check the diff, then push it yourself (docs/release.md).
#   packaging/aur/publish.sh <version> <aur-clone>      e.g. 0.1.0 ~/aur/hyperbox-bin
set -euo pipefail
version=${1:?version, e.g. 0.1.0}
clone=${2:?path of the AUR clone}
here=$(cd "$(dirname "$0")" && pwd)
sums_url="https://github.com/daedlock/hyperbox/releases/download/v$version/SHA256SUMS"
sums=$(curl -sSfL "$sums_url")

edits=(-e "s/^pkgver=.*/pkgver=$version/" -e "s/^pkgrel=.*/pkgrel=1/")
for arch in x86_64 aarch64; do
  file="hyperbox-$version-$arch.tar.gz"
  sum=$(awk -v f="$file" '$2 == f { print $1 }' <<<"$sums")
  [ -n "$sum" ] || { echo "no checksum for $file in $sums_url" >&2; exit 1; }
  edits+=(-e "s/^sha256sums_$arch=.*/sha256sums_$arch=('$sum')/")
done
sed "${edits[@]}" "$here/PKGBUILD" > "$clone/PKGBUILD"
cd "$clone"
makepkg --printsrcinfo > .SRCINFO
git add PKGBUILD .SRCINFO
git commit -m "Update to $version"
echo "committed in $clone; check it with 'makepkg -si', then 'git push'"
