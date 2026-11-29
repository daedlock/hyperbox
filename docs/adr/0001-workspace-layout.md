# 0001: Workspace layout

Date: 2026-11-10. Status: accepted.

## Decision
One Cargo workspace:

- `crates/core` (`hyperbox-core`): the mail core. No Qt. It must build and test without Qt.
- `crates/app` (`hyperbox`): a library that holds the cxx-qt bridge objects and the QML module `Hyperbox`, plus binaries:
  - `hyperbox`: the app.
  - `hyperbox-capture`: a dev tool. It renders one QML item offscreen at scale 1 and saves a PNG. Visual tests use it.

Binaries call `hyperbox::init()` before they make a QML engine. It runs `cxx_qt::init_crate!` and `cxx_qt::init_qml_module!`, so the linker keeps the static QML module.

## Why
- The core stays testable and fast to build without Qt.
- cxx-qt makes one QML module for each crate. The UI components (Theme and the component library) will become a second QML module in their own crate when HB-016 starts, so the app and the gallery can both import it.
- The capture tool shares the real module, so a capture shows exactly what the app shows.
