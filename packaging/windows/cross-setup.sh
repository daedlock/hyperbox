#!/usr/bin/env bash
# Sets up the Windows build on Linux (x86_64): Rust's MSVC target, clang-cl and the Windows SDK
# through cargo-xwin, and Qt for Windows (MSVC) beside the Linux Qt of the same version. The
# build tools (moc, rcc, qmlcachegen) run from the Linux Qt; the headers, libraries, plugins
# and QML modules come from the Windows Qt. A `qmake-cross` script answers cxx-qt's queries
# with that split.
#
# Usage: [HYPERBOX_WIN_ARCH=arm64] cross-setup.sh <Linux Qt, e.g. ~/Qt/6.12.0/gcc_64> [<prefix>]
#        The architecture is x86_64 (the default, prefix ~/qt-win) or arm64 (~/qt-win-arm64); each
#        has its own prefix.
# Then:  source <prefix>/env.sh
#        cargo xwin build --target "$HYPERBOX_WIN_TARGET" -p hyperbox --bin hyperbox
#        packaging/windows/deploy.py target/$HYPERBOX_WIN_TARGET/debug/hyperbox.exe \
#            "$HYPERBOX_QT_WIN" dist/windows/Hyperbox <prefix>/vc-runtime
# Needs: clang, lld and LLVM's tools (clang-cl, lld-link, llvm-ar, llvm-lib, llvm-readobj;
# Ubuntu: `apt install clang lld llvm`), 7z, curl, rustup.
set -euo pipefail

ARCH=${HYPERBOX_WIN_ARCH:-x86_64}
case $ARCH in
    # Qt's folder, its package name, Rust's target, and the extra run-time DLLs Qt ships. Qt for
    # arm64 has no d3dcompiler_47 (Windows has it in System32) and no software OpenGL.
    x86_64) QT_ARCH=msvc2022_64 PKG=win64_msvc2022_64 TARGET=x86_64-pc-windows-msvc
            EXTRA_PARTS="d3dcompiler_47 opengl32sw" default_prefix=$HOME/qt-win ;;
    arm64) QT_ARCH=msvc2022_arm64 PKG=win64_msvc2022_arm64_cross_compiled
           TARGET=aarch64-pc-windows-msvc EXTRA_PARTS="" default_prefix=$HOME/qt-win-arm64 ;;
    *) echo "HYPERBOX_WIN_ARCH is x86_64 or arm64, not $ARCH" >&2; exit 1 ;;
esac
HOST_QT=$(realpath "$1")
PREFIX=$(realpath -m "${2:-$default_prefix}")
QT_VERSION=$("$HOST_QT/bin/qmake" -query QT_VERSION)
V=${QT_VERSION//./}
WIN=$PREFIX/$QT_ARCH
REPO=https://download.qt.io/online/qtsdkrepository/windows_x86

rustup target add "$TARGET"
command -v cargo-xwin >/dev/null || cargo install cargo-xwin --locked

# Qt for Windows, from Qt's online repository (aqtinstall does not know its layout since 6.12).
# Each package folder lists its archives; take the ones of the modules the app uses.
mkdir -p "$PREFIX/download" "$WIN"
fetch() { # <package folder URL> <archive name part>
    local name
    name=$(curl -sf "$1/" | grep -o "href=\"[^\"?]*$2[^\"]*\.7z\"" | head -1 | sed 's/href="//;s/"//')
    [ -n "$name" ] || { echo "no $2 archive in $1" >&2; exit 1; }
    [ -f "$PREFIX/download/$name" ] || curl -sfL -o "$PREFIX/download/$name" "$1/$name"
    7z x -y -o"$WIN" "$PREFIX/download/$name" >/dev/null
}
BASE=$REPO/desktop/qt6_$V/qt6_${V}_${PKG#win64_}
# shellcheck disable=SC2086 # EXTRA_PARTS is a list
for part in qtbase qtdeclarative qtsvg qttools qttranslations $EXTRA_PARTS; do
    fetch "$BASE/qt.qt6.$V.$PKG" "$part"
done
for addon in qtshadertools qtmultimedia qtimageformats qtwebchannel qtpositioning; do
    fetch "$BASE/qt.qt6.$V.addons.$addon.$PKG" "$addon"
done
fetch "$REPO/extensions/qtpdf/$V/$QT_ARCH/extensions.qtpdf.$V.$PKG" qtpdf
fetch "$REPO/extensions/qtwebengine/$V/$QT_ARCH/extensions.qtwebengine.$V.$PKG" qtwebengine
# The x86_64 run-time DLLs come at the archive's top; a Qt install has them in bin.
for dll in d3dcompiler_47.dll opengl32sw.dll; do
    if [ -f "$WIN/$dll" ]; then mv "$WIN/$dll" "$WIN/bin/"; fi
done
# The Microsoft C++ runtime DLLs, for the app folder (deploy.py).
python3 "$(dirname "$0")/vc-runtime.py" "$ARCH" "$PREFIX/download" "$PREFIX/vc-runtime"

# The Linux build tools, with rcc made to compress with zlib: Qt for Windows has no zstd, and a
# zstd resource does not link (qResourceFeatureZstd).
mkdir -p "$PREFIX/host-libexec"
for tool in "$HOST_QT"/libexec/*; do ln -sf "$tool" "$PREFIX/host-libexec/"; done
rm -f "$PREFIX/host-libexec/rcc"
cat >"$PREFIX/host-libexec/rcc" <<EOF
#!/bin/sh
exec "$HOST_QT/libexec/rcc" --no-zstd "\$@"
EOF
chmod +x "$PREFIX/host-libexec/rcc"

cat >"$PREFIX/qmake-cross" <<EOF
#!/bin/sh
# qmake for the Windows build: the tools from the Linux Qt (QT_HOST_*), the rest from the
# Windows Qt (QT_INSTALL_*).
all() {
    "$HOST_QT/bin/qmake" -query | sed \\
        -e "/^QT_INSTALL_/s#$HOST_QT#$WIN#" \\
        -e "s#^QT_HOST_LIBEXECS:.*#QT_HOST_LIBEXECS:$PREFIX/host-libexec#" \\
        -e "s/^QMAKE_XSPEC:.*/QMAKE_XSPEC:win32-msvc/"
}
if [ "\$1" = "-query" ] && [ -n "\$2" ]; then
    all | grep "^\${2%/get}:" | head -1 | cut -d: -f2-
else
    all
fi
EOF
chmod +x "$PREFIX/qmake-cross"

LLVM=$(dirname "$(realpath "$(command -v llvm-readobj || command -v clang)")")
# ring compiles its arm64 Windows code with plain clang, not clang-cl (its build.rs), and gets
# cargo-xwin's clang-cl flags: clang reads `/imsvc <dir>` as a file. A clang first on PATH turns
# them into `-isystem <dir>` (the same: a system include folder); clang-cl is not touched.
shim=
if [ "$ARCH" = arm64 ]; then
    mkdir -p "$PREFIX/clang-shim"
    cat >"$PREFIX/clang-shim/clang" <<SHIM
#!/bin/sh
for arg do
    shift
    if [ "\$arg" = /imsvc ]; then set -- "\$@" -isystem; else set -- "\$@" "\$arg"; fi
done
exec $(printf '%q' "$LLVM/clang") "\$@"
SHIM
    chmod +x "$PREFIX/clang-shim/clang"
    shim="$(printf '%q' "$PREFIX/clang-shim"):"
fi
cat >"$PREFIX/env.sh" <<EOF
# The Windows cross build (packaging/windows/cross-setup.sh). sccache (.cargo/config.toml)
# caches the Rust and the clang-cl C++ as in the Linux build.
export PATH=$shim$(printf '%q' "$LLVM"):\$PATH
export QMAKE=$(printf '%q' "$PREFIX/qmake-cross") XWIN_ACCEPT_LICENSE=1
export HYPERBOX_WIN_ARCH=$ARCH HYPERBOX_WIN_TARGET=$TARGET HYPERBOX_QT_WIN=$(printf '%q' "$WIN")
EOF
echo "Ready: source $PREFIX/env.sh"
