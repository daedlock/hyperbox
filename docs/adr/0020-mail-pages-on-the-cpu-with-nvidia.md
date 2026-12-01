# 0020: Mail pages draw on the CPU with NVIDIA's driver

Date: 2026-12-02. Status: accepted.

## Context
The release app (0.1.13, Qt 6.12.0) froze for good on the dev machine (NVIDIA RTX 5080, driver 620, Hyprland). The stacks of the frozen process showed a deadlock inside Qt WebEngine:

- the GUI thread waited for the render thread (`QQuickWindow::event`, the threaded loop's sync);
- the render thread held the read lock of WebEngine's compositor table (`Compositor::Observer::compositor()`) and waited in `Buffer::skImage()` for a task on Chromium's GPU thread;
- the GPU thread waited for the write lock of the same table in `Compositor::bind()`, which runs when a web view gets a new output surface (a page starts).

Qt WebEngine turns GBM off for NVIDIA's own driver (`RhiGpuInfo::determineGbmSupport`), so Chromium draws with Vulkan and hands pages over through `skImage()`. With GBM (AMD, Intel, nouveau) the hand-over is a dma-buf and the render thread never waits for the GPU thread. The code is the same in Qt WebEngine 6.14 (`src/core/compositor/compositor.cpp`, `native_skia_output_device.cpp`).

A stress page (four pages that animate, a page made and one destroyed every 30 ms) on the GPU in a headless Weston froze 4 times in 4 runs within 3 s with Qt's default set-up. With `--disable-gpu` it did not freeze in 6 runs, and neither with `QTWEBENGINE_FORCE_USE_GBM=1`. The reader makes and removes pages all the time (its page pool, pages near the screen), so it meets the race in normal use.

## Decision
- When NVIDIA's driver draws the window, Hyperbox adds `--disable-gpu` to `QTWEBENGINE_CHROMIUM_FLAGS` before Qt WebEngine starts (`webengine::configure_chromium`). Chromium then draws the pages with Skia on the CPU, and Qt WebEngine's software output hands the frame over as an image, with no wait for another thread.
- "NVIDIA's driver draws the window": the first DRM render node's driver is `nvidia`, or the user offloads to the NVIDIA GPU (`__NV_PRIME_RENDER_OFFLOAD=1`, `__GLX_VENDOR_LIBRARY_NAME=nvidia`). A laptop that draws on its Intel or AMD GPU keeps the GPU path.
- A user who sets `QTWEBENGINE_FORCE_USE_GBM` keeps Qt's choice: that path has no deadlock.
- We do not force GBM on NVIDIA. Qt says rendering to NVIDIA's GBM buffers "will malfunction" when KMS is on and calls the variable a debugging aid; it drew correctly on the dev machine, but we cannot test other drivers.

## Consequences
- The reader's pages are as tall as their content and the reader moves them as items (0007), so Chromium does not draw again while the reader scrolls. The CPU cost is one draw and one texture upload when a page loads or changes (a hover, an image that loads).
- The capture and bench binaries make the same choice, so they show and measure what the app does.
- When Qt fixes the lock order, this decision can go. Check `compositor.cpp` at each Qt upgrade.
- The hang watch (0018) writes a report if a window freezes again for another reason.
