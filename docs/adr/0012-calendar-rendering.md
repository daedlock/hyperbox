# 0012: Calendar rendering at the display refresh

Date: 2026-11-13. Status: accepted (owner, 2026-11-13). Extends 0002, 0003, 0004, 0008.

## Context
A time grid has many small parts: 168 hour cells a week, grid lines, the now line, and up to hundreds of Events that overlap. Built as plain QML items, it makes thousands of objects and runs layout on every drag frame. The target is 4.17 ms per frame (240 Hz).

## Decision
- **Layout in Rust, off the GUI thread.** For a visible range, Rust expands Occurrences, packs overlapping Events into columns, fills the all-day lane, and computes the month "+N more". QML gets a flat model of positioned Events (day index, start minute, length, column, column count). Fractions, not pixels: QML maps them to its size, so a resize does no Rust work.
- **Grid lines are one scene-graph node**, a custom `QQuickItem` with one `QSGGeometryNode` (hour and half-hour lines, day separators, the working-hours band). This is a case of hand geometry that ADR 0003 allows; the rest of the screen uses layouts.
- **Events are reused delegates** (`reuseItems: true`), `Text.NativeRendering`, no per-Event effects. A shadow is drawn only on the dragged Event.
- **An endless strip of days.** The week and day views scroll sideways through a model window that moves with the scroll position, through `WheelScroller`. Time scrolls vertically in the same scroller.
- **Drag and resize** move the delegate only (a transform). They snap to 15 minutes. The model changes once on release.
- **Motion runs on the render thread** (the motion table M1–M18 in the spec):
  - Only opacity and transforms animate, through QML Animators (`OpacityAnimator`, `XAnimator`, `YAnimator`, `ScaleAnimator` never on text). Animators run in the threaded render loop and keep their frame rate while the GUI thread is busy.
  - No animation changes `width`, `height`, implicit sizes or layout properties. A layout runs at most once per transition, at its start or end.
  - Week changes (M1) scroll the day strip, which is one transform on one container node. The delegates do not move one by one, and nothing is created during the motion.
  - No `layer.enabled` and no `ShaderEffectSource` snapshots for transitions (texture memory and uploads). The dragged block's shadow is the only effect, and only while dragging.
  - Interruption retargets from the value on screen. No animation waits in a queue. A key that auto-repeats sets values with no animation.
  - The Rust layout for the next and previous ranges is computed ahead, while the user is idle, so M1 and M3 never wait for layout.
- **Bench:** a week with 300 Events (busy-day fixture) for scroll, drag, resize, view switch and each motion M1–M18, under 4.17 ms per frame with no dropped frame, in `bench.py`.

## Consequences
- One custom C++/Rust-backed QQuickItem to own and test.
- The React artboards show the result; they do not set the QML structure.
