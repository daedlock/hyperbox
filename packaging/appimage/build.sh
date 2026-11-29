#!/usr/bin/env bash
# Builds dist/Hyperbox-<version>-x86_64.AppImage. Runs in the image of the Dockerfile next to this
# file (packaging/appimage/docker.sh starts it on a developer machine; the release workflow in CI).
# The OAuth clients and the logo key come from the environment (see docs/release.md).
set -euo pipefail
cd "$(dirname "$0")/../.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
out=${OUT:-dist}
appdir=$(mktemp -d)/AppDir
target=${CARGO_TARGET_DIR:-target}

# No sccache in the image. A value built in from the environment must not come from a cache.
export CARGO_BUILD_RUSTC_WRAPPER=""
cargo build --release --locked -p hyperbox --bin hyperbox

data=crates/desktop/data
install -Dm755 "$target/release/hyperbox" "$appdir/usr/bin/hyperbox"
install -Dm644 "$data/email.hyperbox.Hyperbox.desktop" "$appdir/usr/share/applications/email.hyperbox.Hyperbox.desktop"
mkdir -p "$appdir/usr/share/icons"
cp -r "$data/icons/hicolor" "$appdir/usr/share/icons/"
install -Dm644 LICENSE "$appdir/usr/share/licenses/hyperbox/LICENSE"

# The QML is compiled into the binary; the plugin reads the sources to find the Qt modules they
# import. Wayland: the platform plugin, and the client plugins it loads.
export QML_SOURCES_PATHS="$PWD/crates/app/qml:$PWD/crates/ui/qml"
export EXTRA_PLATFORM_PLUGINS="libqwayland.so"
export EXTRA_QT_MODULES="waylandclient"
# NSS (Qt WebEngine's TLS keys and certificates) loads its modules at run time from the folder of
# libnss3 (Debian's build also from its nss/ subfolder), so linuxdeploy cannot find them itself.
nss=/usr/lib/x86_64-linux-gnu/nss
nss_modules=()
for lib in "$nss"/*.so; do nss_modules+=(--library "$lib"); done
linuxdeploy --appdir "$appdir" \
  --executable "$appdir/usr/bin/hyperbox" \
  "${nss_modules[@]}" \
  --desktop-file "$appdir/usr/share/applications/email.hyperbox.Hyperbox.desktop" \
  --plugin qt

cp "$nss"/*.chk "$appdir/usr/lib/"
# Qt's Wayland platform loads these plugin folders by name; linuxdeploy-plugin-qt does not deploy
# them, and without wayland-egl a Wayland session has no OpenGL (the app aborts).
for dir in wayland-graphics-integration-client wayland-shell-integration wayland-decoration-client; do
  cp -r "$QT_DIR/plugins/$dir" "$appdir/usr/plugins/"
done
linuxdeploy --appdir "$appdir" --deploy-deps-only "$appdir/usr/plugins/wayland-graphics-integration-client" \
  --deploy-deps-only "$appdir/usr/plugins/wayland-shell-integration" \
  --deploy-deps-only "$appdir/usr/plugins/wayland-decoration-client"
ln -s . "$appdir/usr/lib/nss"

mkdir -p "$out"
file="$out/Hyperbox-$version-x86_64.AppImage"
ARCH=x86_64 appimagetool --no-appstream "$appdir" "$file"
echo "built $file"
