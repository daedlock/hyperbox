#!/usr/bin/env bash
# Prepares hyperbox-bin for a release in a clone of the AUR repo, and commits it there. It does not
# push. The release workflow runs it and pushes (docs/release.md); by hand, check the diff, then
# push it yourself.
#   packaging/aur/publish.sh <version> <aur-clone> [SHA256SUMS]   e.g. 0.1.0 ~/aur/hyperbox-bin
# Without a SHA256SUMS file it reads the release's. An architecture without a tarball in it is
# left out of the package. Runs as a user that is not root (makepkg).
set -euo pipefail
version=${1:?version, e.g. 0.1.0}
clone=${2:?path of the AUR clone}
here=$(cd "$(dirname "$0")" && pwd)
if [ -n "${3:-}" ]; then
  sums=$(cat "$3")
else
  sums=$(curl -sSfL "https://github.com/daedlock/hyperbox/releases/download/v$version/SHA256SUMS")
fi

edits=(-e "s/^pkgver=.*/pkgver=$version/" -e "s/^pkgrel=.*/pkgrel=1/")
archs=()
for arch in x86_64 aarch64; do
  sum=$(awk -v f="hyperbox-$version-$arch.tar.gz" '$2 == f { print $1 }' <<<"$sums")
  if [ -n "$sum" ]; then
    archs+=("'$arch'")
    edits+=(-e "s/^sha256sums_$arch=.*/sha256sums_$arch=('$sum')/")
  else
    edits+=(-e "/^source_$arch=/d" -e "/^sha256sums_$arch=/d")
  fi
done
[ ${#archs[@]} -gt 0 ] || { echo "no hyperbox-$version tarball in SHA256SUMS" >&2; exit 1; }
edits+=(-e "s/^arch=.*/arch=(${archs[*]})/")
sed "${edits[@]}" "$here/PKGBUILD" > "$clone/PKGBUILD"
cd "$clone"
makepkg --printsrcinfo > .SRCINFO
git add PKGBUILD .SRCINFO
git commit -m "Update to $version"
echo "committed in $clone; check it with 'makepkg -si', then push"
