# The CI image for the Qt jobs (.github/workflows/ci.yml): Arch Linux, which has the Qt version the
# app needs, with the tools installed once. CI tags it with this file's hash and pulls it; a change
# here builds and pushes a new image once. The Rust version is pinned so a new stable release cannot
# turn main red with new lints; the plain Rust job in ci.yml uses the same version.
# Build: docker build -t hyperbox-ci packaging/ci
FROM archlinux:latest
ARG RUST_VERSION=1.100.1
# qt6-multimedia: the attachment previewer plays audio and video (PreviewMedia.qml); without it
# Main, AppShell and ComposeFlow do not load. dbus: the QML tests run on a private session bus, and
# Chromium (WebEngine) connects to the system bus.
RUN pacman -Syu --noconfirm --needed base-devel git clang mold rustup cargo-nextest python \
      qt6-base qt6-declarative qt6-shadertools qt6-svg qt6-webengine qt6-multimedia \
      xorg-server-xvfb mesa ttf-dejavu sqlite dbus \
  && pacman -Scc --noconfirm
# GitHub runs a container job with HOME=/github/home: rustup's home and the version must not
# depend on HOME.
ENV RUSTUP_HOME=/opt/rustup RUSTUP_TOOLCHAIN=$RUST_VERSION
RUN rustup toolchain install "$RUST_VERSION" --profile minimal -c clippy -c rustfmt \
  && rustup default "$RUST_VERSION"
