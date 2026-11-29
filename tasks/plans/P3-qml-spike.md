---
id: P3
title: QML spike
---

## Goal
Prove that Qt Quick can show the approved design at full quality and speed before the full build.

## Decisions
Stack: Rust core + cxx-qt 0.10 + QML, Cargo only. Qt from Arch system packages. Main risks: card shadows in long lists, HTML mail in the stacked reader, the System theme source on Linux.
GPU only (owner, 2026-11-10): all UI renders on the GPU through RHI with the threaded render loop, and animations run at the display refresh rate. See docs/adr/0002-gpu-rendering-and-shader-shadows.md. Shadows are a Gaussian shader (one quad per layer), so the long-list shadow risk is now a measurement for HB-021, not an open design question.
