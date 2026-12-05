# 0021: The macOS platform layer

Date: 2026-12-05. Status: accepted. Extends 0005 (system theme), 0009 (launcher), 0010 (notifications), 0017 (distribution).

## Context
The owner wants Hyperbox to run on the Mac, with a branded DMG from the release workflow, and notifications, the keyring and the rest of the desktop layer to work as they do on Linux, without a change for Linux (2026-12-05). The desktop layer was Linux only: D-Bus (notifications, the portals, the application interface, the power daemon), the Secret Service keyring, the StatusNotifierItem tray, the AppImage and the AppArmor sandbox check.

## Decision
One platform choice per concern, behind the same Rust interfaces. Linux code keeps its files; a `cfg(target_os)` picks the file for each system. No Qt in `crates/desktop`; the Objective-C frameworks come through `objc2`.

| Concern | Linux | macOS |
| --- | --- | --- |
| Secrets (`hyperbox_auth::SystemSecrets`) | `SecretService` (oo7, the Secret Service) | `Keychain` (Security framework): one generic password per secret, service = the app ID, account = `<account id>/<kind>`. Keychain Access shows them under `email.hyperbox.Hyperbox`. |
| Notifications (`Notifier`) | `Freedesktop`, `Portal` | `Mac`: `UNUserNotificationCenter`. A request with the identifier of a shown notification replaces it; the delegate reports the click, a button and the dismiss (every category asks for the custom dismiss action). Banners show while the app is in front; the delivery rules decide what is shown. |
| Background and start at login | The XDG Background portal | Always allowed (a Mac app runs on with no window); `SMAppService` registers the login item, and the answer is the item's state. |
| Appearance (0005) | matugen, qt6ct, the portal, kdeglobals, gtk.css | The user defaults: `AppleInterfaceStyle`, `AppleAccentColor` (Apple's eight accents as sRGB), the window color as the neutral, `reduceMotion` of `com.apple.universalaccess`. Changes come as the distributed notifications `AppleInterfaceThemeChangedNotification` and `AppleColorPreferencesChangedNotification`. |
| Power saver | power-profiles-daemon | `NSProcessInfo.isLowPowerModeEnabled` and its change notification. |
| Metered network | The network portal | None: macOS has no portal for it; the connection never counts as metered. |
| Open a file | The OpenURI portal | `open`; "Open with" shows the file in the Finder, whose Open With menu is the chooser. |
| Tray (0009) | StatusNotifierItem | None. The Dock shows the app; the new-mail count is the Dock badge (`Tray.setBadge`, `dock.rs`). A click on the Dock icon with no visible window brings the window back (`instance.cpp`, the application-activate event). |
| Launch (0009) | D-Bus activation, the profile socket | Launch Services opens the running bundle; a `mailto:` link comes as a file-open event (the bundle's URL types) and starts a new message. The profile lock and socket stay, for a second start from a terminal; the socket is `launcher.sock` in the profile's home folder (no `/proc`). |
| Platform theme | `xdgdesktopportal` | Qt's Cocoa theme. |

- **An app bundle is required.** macOS gives notifications, the Keychain's app name, a login item and the Dock icon only to a bundle with a bundle identifier. `packaging/macos/bundle.py` makes one from a binary; `tools/hb.py run` makes the dev bundle (`Hyperbox Devel.app`, bundle ID `email.hyperbox.Hyperbox.Devel`, the dev icon) and starts the binary inside it. A bare binary logs "runs outside an app bundle" and shows no notifications.
- **The icon** is the brand tile (the box on the ink tile) on Apple's icon grid, with Apple's shadow (`crates/desktop/data/icons/build.py`, `macos/hyperbox.icns`).
- **One app ID** stays `email.hyperbox.Hyperbox` (the bundle ID, 0017).
- **No change for Linux**: the Linux files and their tests are the same; only their `cfg` gates and the moved Secret Service file (`crates/auth/src/secret_service.rs`) are new.

## Consequences
- `crates/desktop` and `crates/auth` have platform-specific dependencies (`[target.'cfg(target_os = …)'.dependencies]`); a Linux build compiles no Objective-C bindings and a macOS build no D-Bus.
- The ICU that `crates/ui` links (the relative time formatter) comes from Homebrew's `icu4c` on macOS; macdeployqt copies it into the bundle. Its bottle sets the oldest macOS the app runs on (docs/release.md).
- Windows gets the same treatment later: a `Platform`, a `Notifier`, `SystemSecrets` and the launcher glue.
