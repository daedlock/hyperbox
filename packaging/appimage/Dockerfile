# The AppImage build environment. x86_64: Ubuntu 22.04 (glibc 2.35), so the AppImage runs on Ubuntu
# 22.04 and later, Debian 12, Fedora and current Arch. aarch64: Ubuntu 24.04 (BASE; glibc 2.39), as
# Qt's aarch64 build of 6.12 needs glibc 2.38: that AppImage runs on Ubuntu 24.04, Debian 13,
# Fedora 40 and later. Qt comes from Qt's own builds (aqtinstall): no Ubuntu release has Qt 6.12.
# Qt 6.12.0, not 6.12.1: Qt has no 6.12.1 WebEngine build yet.
# One image for each architecture (x86_64, aarch64), built on a machine of that architecture.
# Build: docker build -t hyperbox-appimage packaging/appimage
#        (aarch64: --build-arg BASE=ubuntu:24.04)
ARG BASE=ubuntu:22.04
FROM ${BASE}
ARG QT_VERSION=6.12.0
# Docker sets it: amd64 or arm64.
ARG TARGETARCH
ENV DEBIAN_FRONTEND=noninteractive
# Build tools and headers, then the libraries that Qt's plugins and WebEngine load: linuxdeploy
# reads each one's dependencies and copies them, so they must be on this system. Ubuntu 24.04 calls
# libasound2 and libminizip1 libasound2t64 and libminizip1t64. The last line: libraries that other
# packages bring on 22.04 but not on 24.04 (the aarch64 image), which Qt's plugins need.
RUN apt-get update \
  && asound=$(apt-cache show libasound2t64 >/dev/null 2>&1 && echo libasound2t64 || echo libasound2) \
  && minizip=$(apt-cache show libminizip1t64 >/dev/null 2>&1 && echo libminizip1t64 || echo libminizip1) \
  && apt-get install -y --no-install-recommends "$asound" "$minizip" \
      build-essential pkg-config libssl-dev curl ca-certificates git file python3 python3-venv \
      libicu-dev libwayland-dev libgl1-mesa-dev libegl1-mesa-dev libxkbcommon-dev libfontconfig1-dev \
      libfreetype6-dev libdbus-1-3 libnss3 libnspr4 libxcomposite1 libxdamage1 libxrandr2 \
      libxtst6 libxkbfile1 libdrm2 libgbm1 libxshmfence1 libxkbcommon-x11-0 \
      libxcb-cursor0 libxcb-icccm4 libxcb-image0 libxcb-keysyms1 libxcb-randr0 \
      libxcb-render-util0 libxcb-shape0 libxcb-xinerama0 libxcb-xkb1 libxcb-glx0 libxcb-xfixes0 \
      libxcb-sync1 libxcb-util1 libwayland-client0 libwayland-cursor0 libwayland-egl1 \
      libvulkan1 libpulse0 libgssapi-krb5-2 squashfs-tools zstd desktop-file-utils patchelf \
      libsm6 libice6 libxfixes3 liblcms2-2 libsnappy1v5 libwebp7 libwebpdemux2 libwebpmux3 \
      libgstreamer1.0-0 libgstreamer-plugins-base1.0-0 libgstreamer-plugins-bad1.0-0 libgstreamer-gl1.0-0 \
  && rm -rf /var/lib/apt/lists/*
RUN case "$TARGETARCH" in \
      arm64) host=linux_arm64 qt_arch=linux_gcc_arm64 ;; \
      *) host=linux qt_arch=linux_gcc_64 ;; \
    esac \
  && python3 -m venv /opt/aqt && /opt/aqt/bin/pip install --no-cache-dir aqtinstall==3.3.0 \
  && /opt/aqt/bin/aqt install-qt -O /opt/qt "$host" desktop "$QT_VERSION" "$qt_arch" \
       -m qtwebengine qtpdf qtwebchannel qtpositioning qtmultimedia qtshadertools \
  && rm -rf /opt/qt/Docs /opt/qt/Examples /opt/aqt /root/.cache \
  # One path for both architectures (gcc_64, gcc_arm64).
  && ln -s /opt/qt/${QT_VERSION}/gcc_* /opt/qt/current \
  # The GPS-over-serial position plugin needs QtSerialPort; nothing in Hyperbox uses it.
  && rm /opt/qt/current/plugins/position/libqtposition_nmea.so \
  # Qt's aarch64 build ships its ICU 73 with the link names (libicuuc.so), which come first on the
  # link line: the app then linked Qt's ICU 73 against the system's ICU headers (74 on Ubuntu 24.04)
  # and missed every symbol. Qt keeps its versioned files; the app links the system's ICU, as the
  # x86_64 build does (Qt's x86_64 build ships no link names).
  && rm -f /opt/qt/current/lib/libicuuc.so /opt/qt/current/lib/libicui18n.so /opt/qt/current/lib/libicudata.so
# vpk (Velopack's packer, docs/adr/0017) makes the AppImage, the update packages and the feed.
# The same version as the velopack crate in crates/app/Cargo.toml.
ARG VPK_VERSION=1.3.39-g8d2844f
ENV DOTNET_ROOT=/usr/lib/dotnet DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1
RUN apt-get update && apt-get install -y --no-install-recommends dotnet-sdk-8.0 \
  && rm -rf /var/lib/apt/lists/* \
  && dotnet tool install --tool-path /opt/vpk vpk --version "$VPK_VERSION" \
  && rm -rf /root/.nuget /tmp/*
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
# Pinned tools. linuxdeploy-plugin-qt has no tagged release since 2025-02; its continuous build is
# the one that knows Qt 6.10+ plugin folders.
RUN mkdir -p /opt/tools && cd /opt/tools && arch=$(uname -m) \
  && curl -sSfLo linuxdeploy https://github.com/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-$arch.AppImage \
  && curl -sSfLo linuxdeploy-plugin-qt https://github.com/linuxdeploy/linuxdeploy-plugin-qt/releases/download/continuous/linuxdeploy-plugin-qt-$arch.AppImage \
  && chmod +x linuxdeploy linuxdeploy-plugin-qt
ENV QT_DIR=/opt/qt/current
ENV QMAKE=${QT_DIR}/bin/qmake \
    PATH=/opt/tools:/opt/vpk:${QT_DIR}/bin:/root/.cargo/bin:${PATH} \
    LD_LIBRARY_PATH=${QT_DIR}/lib \
    APPIMAGE_EXTRACT_AND_RUN=1
WORKDIR /src
