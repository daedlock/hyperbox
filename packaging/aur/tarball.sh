#!/usr/bin/env bash
# Builds dist/hyperbox-<version>-x86_64.tar.gz for the AUR package hyperbox-bin: the binary built
# against Arch Linux's Qt 6, and the files a package installs (docs/adr/0009). Runs on Arch Linux
# with the packages in the PKGBUILD's makedepends (the release workflow uses an archlinux container).
# The OAuth clients and the logo key come from the environment (see docs/release.md).
set -euo pipefail
cd "$(dirname "$0")/../.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
out=${OUT:-dist}
target=${CARGO_TARGET_DIR:-target}
root=$(mktemp -d)/hyperbox

# A value built in from the environment must not come from a cache. No updater: pacman updates
# this package (docs/adr/0017).
export CARGO_BUILD_RUSTC_WRAPPER=""
cargo build --release --locked -p hyperbox --bin hyperbox --no-default-features

data=crates/desktop/data
install -Dm755 "$target/release/hyperbox" "$root/usr/bin/hyperbox"
strip "$root/usr/bin/hyperbox"
install -Dm644 "$data/email.hyperbox.Hyperbox.desktop" "$root/usr/share/applications/email.hyperbox.Hyperbox.desktop"
install -Dm644 "$data/email.hyperbox.Hyperbox.service" "$root/usr/share/dbus-1/services/email.hyperbox.Hyperbox.service"
mkdir -p "$root/usr/share/icons"
cp -r "$data/icons/hicolor" "$root/usr/share/icons/"
install -Dm644 LICENSE "$root/usr/share/licenses/hyperbox/LICENSE"

mkdir -p "$out"
file="$out/hyperbox-$version-x86_64.tar.gz"
tar -C "$root" --owner=0 --group=0 --numeric-owner -czf "$file" usr
echo "built $file"
