# 0009: Background process, tray icon and D-Bus activation

Date: 2026-11-12. Status: accepted. Task: HB-136 (CTO). Extends 0004 (frame budget).

## Context
The owner wants Hyperbox to open "instantly" (< 150 ms). A cold start cannot do that: an empty Qt Quick window needs about 210 ms to its first frame on the dev machine, and Hyperbox about 490 ms (HB-137). A running process can show its window much faster. But a second start of the app binary loads 266 shared libraries (Qt, WebEngine) in about 75 ms before `main()` runs, even when it only hands the launch to the running process.

A first version used a second binary with no Qt (`hyperbox-open`) as the launcher. The owner rejected two binaries (2026-11-12). The Linux standard does the same job with one binary: D-Bus activation.

## Decision
- **One binary, `hyperbox`.** Its app ID `email.hyperbox.Hyperbox` is the desktop entry's name, the D-Bus name and the Wayland app ID (`QGuiApplication::setDesktopFileName`, set before the QGuiApplication exists, so Qt registers it with the portal at start).
- **D-Bus activation.** The desktop entry says `DBusActivatable=true`. The running Hyperbox owns `email.hyperbox.Hyperbox` on the session bus and serves `org.freedesktop.Application` at `/email/hyperbox/Hyperbox` (`hyperbox_desktop::application`, zbus). `Activate` shows the window; `ActivateAction("compose")` also starts a new message. `Open` with a `mailto:` link (the entry has `MimeType=x-scheme-handler/mailto`, added 2026-12-02) starts a new message from the link, which `hyperbox_desktop::mailto` reads (RFC 6068); other links only show the window. Without D-Bus, the link comes as an argument (`Exec=hyperbox %u`), and a second start hands it to the running Hyperbox through the profile's launcher socket. The activation token comes from `platform-data` (`activation-token`, else `desktop-startup-id`). When no Hyperbox runs, the bus starts it from `email.hyperbox.Hyperbox.service` (`hyperbox --background`) and then delivers the call.
- **Launchers without D-Bus activation** run `Exec=hyperbox` (or `hyperbox --compose`). The profile lock and socket (`instance.rs`) hand that launch to the running process, after the 75 ms library load. A second Hyperbox profile (`HYPERBOX_DATA_DIR`) uses the same lock and socket; the D-Bus name goes to whichever process takes it first.
- **Hyperbox keeps running after its window closes** while a tray icon shows (`Tray.available`) or the desktop's background permission allows it. The window hides; the scene stays loaded; a hidden window draws no frames. Quit (tray menu, Ctrl+Q, app menu) ends the process (`ComposeFlow.quit()` calls `Qt.quit()`, because closing a hidden window does not end the app).
- **Tray icon**: a StatusNotifierItem with a dbusmenu menu (`hyperbox_desktop::tray`, the `ksni` crate). Click: show the window, or hide it when it shows and has focus. Menu: Open Hyperbox, Compose, Quit Hyperbox. The platform trait (`crates/app/src/platform.rs`) says where a tray exists; macOS and Windows come later.
- **Start at login** runs `hyperbox --background` (the portal's autostart command).

## Results (release, real-mail copy, offline)
- `Activate` on a running, hidden Hyperbox: the call reaches our handler 0.0–0.2 ms after it passes the bus; the window's first frame comes 6–8 ms after the call (one sample 24 ms: a slow compositor frame).
- Bus-started cold start (`ActivateAction("compose")`, test bus): the call returns after about 340 ms; the window opens with a new message.
- First open after `--background`: about 88 ms (the GPU context starts on the first show).
- A launcher that runs `Exec=hyperbox`: about 76 ms (library load, then the socket hand-off).

## Consequences
- Packages install the desktop entry, the D-Bus service file (with the binary's absolute path), the icons and an AppStream file. Flatpak exports the desktop entry and the service file because their names are the app ID.
- The portal accepts the app ID only when the desktop entry is installed; without it Qt prints "App info not found".
- The tray icon is the brand's one-color glyph (Hyperbox Brand hand-off, 2026-11-28), never the full-color app icon. It names the installed symbolic icon, which the bar gives its own text color, and carries white or black pixmaps (after the desktop's dark or light) for a bar that takes pixmaps only. When the symbolic icons are not installed it names no icon, because a bar with a name it cannot find shows nothing. The glyph is the status: paper in the box while new mail waits, an empty box when the inbox is clear.
