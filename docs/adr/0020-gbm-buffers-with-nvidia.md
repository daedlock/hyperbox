# 0020: Mail pages use GBM buffers with NVIDIA's driver

Date: 2026-12-02. Status: superseded by 0022 (the reader draws mail itself; no Qt WebEngine). Replaces the first version of this decision (mail pages drawn on the CPU with `--disable-gpu`), which the owner refused: no performance loss for a bug fix.

## Context
The release app (0.1.13, Qt 6.12.0) froze for good on the dev machine (NVIDIA RTX 5080, driver 620, Hyprland). The stacks of the frozen process showed a deadlock inside Qt WebEngine:

- the GUI thread waited for the render thread (`QQuickWindow::event`, the threaded loop's sync);
- the render thread held the read lock of WebEngine's compositor table (`Compositor::Observer::compositor()`) and waited in `Buffer::skImage()` for a task on Chromium's GPU thread;
- the GPU thread waited for the write lock of the same table in `Compositor::bind()`, which runs when a web view gets a new output surface (a page starts).

`skImage()` is used only on Linux, and only when Chromium has no GBM buffers. Qt WebEngine turns GBM off for NVIDIA's own driver (`RhiGpuInfo::determineGbmSupport`: older drivers drew wrong into GBM buffers), so Chromium draws with Vulkan and takes this path. With GBM (AMD, Intel, nouveau), Chromium hands each frame over as a dma-buf, and the render thread never waits for the GPU thread. Windows (a Direct3D 11 shared texture) and macOS (an IOSurface) never call `skImage()`. The code is the same in Qt WebEngine 6.14.

A stress page (four pages that animate, a page made and one destroyed every 30 ms) on the GPU in a headless Weston froze 4 times in 4 runs within 3 s with Qt's default set-up. With `QTWEBENGINE_FORCE_USE_GBM=1` it did not freeze. The reader makes and removes pages all the time (its page pool, pages near the screen), so it meets the race in normal use.

## Decision
- When NVIDIA's driver draws the window, Hyperbox sets `QTWEBENGINE_FORCE_USE_GBM=1` before Qt WebEngine starts (`webengine::configure_chromium`). Chromium draws on the GPU into GBM buffers, as on AMD and Intel, and Qt takes each frame as a dma-buf texture, with no copy and no wait.
- "NVIDIA's driver draws the window": the first DRM render node's driver is `nvidia`, or the user offloads to the NVIDIA GPU (`__NV_PRIME_RENDER_OFFLOAD=1`, `__GLX_VENDOR_LIBRARY_NAME=nvidia`). A laptop that draws on its Intel or AMD GPU already has GBM.
- A user who sets `QTWEBENGINE_FORCE_USE_GBM` (to 0 or 1) keeps their choice.
- Not `--disable-gpu`: Chromium then paints pages on the CPU and Qt uploads them, a cost on each page load and change.
- Qt prints "QTWEBENGINE_FORCE_USE_GBM environment variable is set and it is for debugging purposes only" at start. That is expected.

## Consequences
- Pages stay on the GPU. The reader bench (`open-html`, `scroll-html`, `expand-message`, 240 Hz headless Weston) gives the same frame times on Vulkan, GBM and the CPU path.
- NVIDIA's GBM is newer than Mesa's. If a driver draws a page wrong (a black or striped page), the user can set `QTWEBENGINE_FORCE_USE_GBM=0` to get Qt's default back, with the deadlock risk. Such a report is a reason to look at this decision again.
- The capture binary asks for GBM only on a real compositor (`HYPERBOX_CAPTURE_PLATFORM=wayland`); offscreen captures have no GPU for Chromium.
- When Qt fixes the lock order in `compositor.cpp`, this decision can go. Check it at each Qt upgrade.
- The hang watch (0018) writes a report if a window freezes again for another reason.
