#!/usr/bin/env bash
# Builds the AppImage on a developer machine, in the same container as the release workflow.
# The cargo cache and the build folder live in Docker volumes, so a second run is fast and
# nothing in the checkout is owned by root but dist/.
set -euo pipefail
cd "$(dirname "$0")/../.."
docker build -t hyperbox-appimage packaging/appimage
docker run --rm \
  -v "$PWD:/src" \
  -v hyperbox-appimage-cargo:/root/.cargo/registry \
  -v hyperbox-appimage-target:/build \
  -e CARGO_TARGET_DIR=/build -e CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}" \
  -e HYPERBOX_GOOGLE_CLIENT_ID -e HYPERBOX_GOOGLE_CLIENT_SECRET -e HYPERBOX_MICROSOFT_CLIENT_ID \
  -e HYPERBOX_LOGO_DEV_TOKEN -e HYPERBOX_VERSION \
  hyperbox-appimage bash -c "packaging/appimage/build.sh && chown -R $(id -u):$(id -g) dist"
