# The CI image (.github/workflows/ci.yml, tools/ci.py): Arch Linux, as on the dev machines, with
# Qt, the pinned Rust and the test tools installed once. CI tags it with this file's hash and
# builds it on the runner when the hash is new; every other run starts at once.
# The Rust version is pinned so a new stable release cannot turn main red with new lints.
# Build: docker build -t hyperbox-ci packaging/ci
FROM archlinux:latest
ARG RUST_VERSION=1.95.0
# Every package from one day of the Arch archive: the image does not change under us, and its Qt
# is the release's (6.12.0, packaging/appimage/Dockerfile). With Arch's newer Qt 6.12.1, 14 QML
# tests of drawing and keys failed. Move the date when the release's Qt moves.
ARG ARCH_SNAPSHOT=2026/11/22
RUN echo "Server = https://archive.archlinux.org/repos/$ARCH_SNAPSHOT/\$repo/os/\$arch" > /etc/pacman.d/mirrorlist
# qt6-multimedia: the attachment previewer plays audio and video; without it Main, AppShell and
# ComposeFlow do not load. dbus: each QML test runs on a private session bus (tools/hb.py).
# qt6-webengine: Arch ships Qt PDF (the attachment previewer) in it.
# xorg-server-xvfb and mesa: the QML tests draw with OpenGL in software; xkeyboard-config: Qt reads
# the keyboard map from it (without it, Ctrl Alt Enter was not that key). The fonts are the dev
# machines': mail pages fall back to Liberation (Arial, Times New Roman) and Noto.
# nodejs (24 or later): the tests and the build of the mailbox Worker (services/mailbox).
RUN pacman -Syyuu --noconfirm --needed base-devel git clang lld rustup sccache cargo-nextest python nodejs \
      qt6-base qt6-declarative qt6-shadertools qt6-svg qt6-multimedia qt6-wayland qt6-webengine \
      xorg-server-xvfb xorg-xauth xkeyboard-config mesa sqlite dbus \
      ttf-dejavu ttf-liberation noto-fonts \
  && pacman -Scc --noconfirm
# The runner starts the container with its own HOME: rustup's home and version must not depend on it.
ENV RUSTUP_HOME=/opt/rustup RUSTUP_TOOLCHAIN=$RUST_VERSION CARGO_HOME=/cache/cargo
RUN rustup toolchain install "$RUST_VERSION" --profile minimal -c clippy -c rustfmt
# No debug info: tests do not need it, and the C++ of Qt with it took over 15 GB at 10 jobs.
# lld: qt-build-utils links the Qt crates with the system's lld when ld is GNU bfd, as on the dev
# machines; without it, it takes gold, which needs another archive order (litehtml in
# hyperbox-render). No mold: with it the crash reporter found no module for the test binary.
ENV PATH=/cache/cargo/bin:/opt/rustup/toolchains/$RUST_VERSION-x86_64-unknown-linux-gnu/bin:$PATH \
    RUSTC_WRAPPER=sccache SCCACHE_DIR=/cache/sccache SCCACHE_CACHE_SIZE=20G \
    CARGO_TARGET_DIR=/cache/target CARGO_INCREMENTAL=0 \
    CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 \
    QMAKE=qmake6
WORKDIR /src
